//! For the program of an extension's service on the PLC (plugin API v1.44, see
//! [`crate::extensions`]): its arguments, its secrets and its connection to the runtime.
//!
//! ```no_run
//! use plc_runtime_client::service::{Arguments, Link, Plc};
//! let arguments = Arguments::from_env().unwrap();
//! let config: serde_json::Value = arguments.config().unwrap();
//! let link = Link::start(&arguments, 500).unwrap();
//! loop {
//!     link.wait_change(std::time::Duration::from_secs(1));
//!     let _ = link.value("Main.Temp");
//! }
//! ```
//!
//! The runtime starts the service with `--config FILE --symbols FILE --data DIR --endpoint URL
//! --username NAME --adapter FILE --ca FILE`, the login secret in `PROCERION_RUNTIME_PASSWORD`
//! and each secret it asked for in `PROCERION_SECRET_<NAME>`. [`Link`] logs in through the
//! runtime plugin (the adapter) as the HMI gateway and the OPC UA server do, subscribes to the
//! service's variables (or reads them each interval when there are more than one subscription
//! takes), and writes what the service writes.
use crate::opcua::{OpcuaSymbol, OpcuaSymbols};
use crate::{
    ConnectOptions, IecValue, RpcClient, RpcError, Subscription, Symbol, WriteMode, WriteTarget,
};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The problem between two attempts to connect.
const WAITING: &str = "Waiting to reconnect to the runtime";
/// How long a write waits for the runtime.
const ANSWER: Duration = Duration::from_secs(5);
/// How long after a lost connection the next attempt is made.
const RECONNECT: Duration = Duration::from_secs(5);

/// What the runtime gives a service when it starts it.
#[derive(Clone, Debug)]
pub struct Arguments {
    pub config: PathBuf,
    pub symbols: PathBuf,
    /// A folder of the service's own that stays between deploys.
    pub data: PathBuf,
    pub endpoint: String,
    pub username: String,
    pub adapter: PathBuf,
    pub ca: PathBuf,
}

const USAGE: &str = "--config FILE --symbols FILE --data DIR --endpoint URL --username NAME --adapter FILE --ca FILE";

impl Arguments {
    /// From the process's arguments.
    pub fn from_env() -> Result<Self, String> {
        Self::parse(std::env::args().skip(1))
    }

    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut args = args.into_iter();
        let (mut config, mut symbols, mut data, mut endpoint, mut username, mut adapter, mut ca) =
            (None, None, None, None, None, None, None);
        while let Some(arg) = args.next() {
            let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
            match arg.as_str() {
                "--config" => config = Some(PathBuf::from(value)),
                "--symbols" => symbols = Some(PathBuf::from(value)),
                "--data" => data = Some(PathBuf::from(value)),
                "--endpoint" => endpoint = Some(value),
                "--username" => username = Some(value),
                "--adapter" => adapter = Some(PathBuf::from(value)),
                "--ca" => ca = Some(PathBuf::from(value)),
                _ => return Err(format!("Unrecognized option {arg:?}\nusage: {USAGE}")),
            }
        }
        fn need<T>(value: Option<T>, name: &str) -> Result<T, String> {
            value.ok_or_else(|| format!("{name} is missing\nusage: {USAGE}"))
        }
        Ok(Self {
            config: need(config, "--config")?,
            symbols: need(symbols, "--symbols")?,
            data: need(data, "--data")?,
            endpoint: need(endpoint, "--endpoint")?,
            username: need(username, "--username")?,
            adapter: need(adapter, "--adapter")?,
            ca: need(ca, "--ca")?,
        })
    }

    /// The service's configuration, as the program package gave it.
    pub fn config<T: serde::de::DeserializeOwned>(&self) -> Result<T, String> {
        let text = std::fs::read_to_string(&self.config)
            .map_err(|e| format!("{}: {e}", self.config.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.config.display()))
    }

    /// The variables the service reaches, with their types.
    pub fn symbols(&self) -> Result<OpcuaSymbols, String> {
        let text = std::fs::read_to_string(&self.symbols)
            .map_err(|e| format!("{}: {e}", self.symbols.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", self.symbols.display()))
    }

    /// How to log in on the runtime (the secret from `PROCERION_RUNTIME_PASSWORD`).
    pub fn connect_options(&self) -> Result<ConnectOptions, String> {
        let password = std::env::var("PROCERION_RUNTIME_PASSWORD")
            .map_err(|_| "PROCERION_RUNTIME_PASSWORD is not set".to_owned())?;
        let ca_pem =
            std::fs::read_to_string(&self.ca).map_err(|e| format!("{}: {e}", self.ca.display()))?;
        Ok(ConnectOptions {
            endpoint: self.endpoint.clone(),
            username: self.username.clone(),
            password,
            ca_pem: Some(ca_pem),
            allow_loopback_http: false,
        })
    }
}

/// The PLC's secret `name` the runtime gave the service, if it keeps one by that name.
pub fn secret(name: &str) -> Option<String> {
    std::env::var(crate::extensions::secret_variable(name))
        .ok()
        .filter(|value| !value.is_empty())
}

/// What a service sees of the program: its values, and a way to write them.
pub trait Plc: Send + Sync {
    /// The variable's last value, `None` while it is not known.
    fn value(&self, path: &str) -> Option<IecValue>;
    /// Writes a value; only variables the service writes.
    fn write(&self, path: &str, value: IecValue) -> Result<(), String>;
    /// Why there are no values, when there are none.
    fn problem(&self) -> Option<String>;
    /// The runtime's version, for example `procerion-runtime 0.79.0`, once connected.
    fn runtime_version(&self) -> Option<String>;
    /// Waits until a value changed (or the problem did), at most `timeout`.
    fn wait_change(&self, timeout: Duration);
}

enum Request {
    Write(String, IecValue, mpsc::Sender<Result<(), String>>),
}

struct State {
    /// One per symbol, in the file's order.
    values: Vec<Option<IecValue>>,
    problem: Option<String>,
    version: Option<String>,
    revision: u64,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

/// The connection to the runtime, on a thread of its own.
pub struct Link {
    index: std::collections::HashMap<String, usize>,
    shared: Arc<Shared>,
    requests: Mutex<mpsc::Sender<Request>>,
}

impl Link {
    /// Connects with `arguments` and keeps the service's variables at most `interval_ms` old.
    pub fn start(arguments: &Arguments, interval_ms: u32) -> Result<Self, String> {
        let symbols = arguments.symbols()?;
        let options = arguments.connect_options()?;
        Ok(Self::with(
            arguments.adapter.clone(),
            options,
            symbols,
            interval_ms.max(10),
        ))
    }

    fn with(
        adapter: PathBuf,
        options: ConnectOptions,
        symbols: OpcuaSymbols,
        interval_ms: u32,
    ) -> Self {
        let index = symbols
            .symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (s.symbol.path.to_ascii_uppercase(), i))
            .collect();
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                values: vec![None; symbols.symbols.len()],
                problem: Some("Waiting for the runtime".into()),
                version: None,
                revision: 0,
            }),
            changed: Condvar::new(),
        });
        let (sender, receiver) = mpsc::channel();
        let worker = Worker {
            adapter,
            options,
            program: symbols.program,
            symbols: symbols.symbols,
            interval_ms,
            shared: shared.clone(),
            requests: receiver,
            client: None,
            retry_at: None,
            subscription: None,
            subscriptions: 0,
            carried: Vec::new(),
            next_read: Instant::now(),
            logged: None,
        };
        std::thread::Builder::new()
            .name("runtime-link".into())
            .spawn(move || worker.run())
            .expect("the runtime link starts");
        Self {
            index,
            shared,
            requests: Mutex::new(sender),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Plc for Link {
    fn value(&self, path: &str) -> Option<IecValue> {
        let &i = self.index.get(&path.to_ascii_uppercase())?;
        let state = self.state();
        if state.problem.is_some() {
            return None;
        }
        state.values[i].clone()
    }

    fn write(&self, path: &str, value: IecValue) -> Result<(), String> {
        let (reply, answer) = mpsc::channel();
        self.requests
            .lock()
            .map_err(|_| "The runtime link stopped".to_owned())?
            .send(Request::Write(path.to_owned(), value, reply))
            .map_err(|_| "The runtime link stopped".to_owned())?;
        answer
            .recv_timeout(ANSWER)
            .unwrap_or_else(|_| Err("The runtime did not answer".into()))
    }

    fn problem(&self) -> Option<String> {
        self.state().problem.clone()
    }

    fn runtime_version(&self) -> Option<String> {
        self.state().version.clone()
    }

    fn wait_change(&self, timeout: Duration) {
        let state = self.state();
        let revision = state.revision;
        let _ = self
            .shared
            .changed
            .wait_timeout_while(state, timeout, |state| state.revision == revision);
    }
}

struct Worker {
    adapter: PathBuf,
    options: ConnectOptions,
    program: String,
    symbols: Vec<OpcuaSymbol>,
    interval_ms: u32,
    shared: Arc<Shared>,
    requests: mpsc::Receiver<Request>,
    client: Option<RpcClient>,
    retry_at: Option<Instant>,
    subscription: Option<Subscription>,
    subscriptions: u32,
    /// Symbols the connected runtime can carry (STRING needs plugin API v1.13), by index.
    carried: Vec<usize>,
    next_read: Instant,
    /// The last reason the runtime could not be reached that went to the log.
    logged: Option<String>,
}

impl Worker {
    fn run(mut self) {
        let interval = Duration::from_millis(u64::from(self.interval_ms));
        loop {
            match self
                .requests
                .recv_timeout(Duration::from_millis(50).min(interval))
            {
                Ok(Request::Write(path, value, reply)) => {
                    let _ = reply.send(self.write(&path, value));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if let Err(error) = self.refresh() {
                self.lost(error);
            }
        }
    }

    fn change(&self, change: impl FnOnce(&mut State) -> bool) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        if change(&mut state) {
            state.revision += 1;
            self.shared.changed.notify_all();
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        self.change(|state| {
            let changed = state.problem != problem;
            state.problem = problem;
            changed
        });
    }

    fn lost(&mut self, error: RpcError) {
        if error.ends_session() || self.client.is_none() {
            if self.client.is_some() {
                eprintln!("lost the runtime: {}", error.message);
            } else if error.message != WAITING && self.logged.as_ref() != Some(&error.message) {
                // A connection that never comes (a certificate, a login) says why, once.
                eprintln!("cannot reach the runtime: {}", error.message);
                self.logged = Some(error.message.clone());
            }
            self.client = None;
            self.subscription = None;
        }
        self.set_problem(Some(error.message));
    }

    fn connected(&mut self) -> Result<&mut RpcClient, RpcError> {
        if self.client.is_none() {
            if self.retry_at.is_some_and(|at| Instant::now() < at) {
                return Err(WAITING.into());
            }
            self.retry_at = Some(Instant::now() + RECONNECT);
            let mut client = RpcClient::spawn(&self.adapter)?;
            let snapshot = client.connect(self.options.clone())?;
            let access = client.capabilities().variables.clone();
            if !access.read {
                return Err("The runtime plugin cannot read variables".into());
            }
            self.carried = (0..self.symbols.len())
                .filter(|&i| access.carries(&self.symbols[i].symbol.kind))
                .collect();
            let version = snapshot.version.clone();
            self.change(|state| {
                state.version = Some(version);
                true
            });
            eprintln!("connected to the runtime");
            self.logged = None;
            self.client = Some(client);
            self.subscription = None;
        }
        self.client
            .as_mut()
            .ok_or_else(|| "The runtime is not connected".into())
    }

    fn carried_symbols(&self) -> Vec<Symbol> {
        self.carried
            .iter()
            .map(|&i| self.symbols[i].symbol.clone())
            .collect()
    }

    fn store(&self, values: Vec<IecValue>) {
        self.change(|state| {
            let mut changed = state.problem.take().is_some();
            for (&i, value) in self.carried.iter().zip(values) {
                if state.values[i].as_ref() != Some(&value) {
                    state.values[i] = Some(value);
                    changed = true;
                }
            }
            changed
        });
    }

    /// New values from the subscription, or a read when it is due.
    fn refresh(&mut self) -> Result<(), RpcError> {
        let program = self.program.clone();
        let interval = self.interval_ms;
        self.connected()?;
        let symbols = self.carried_symbols();
        if symbols.is_empty() {
            self.set_problem(None);
            return Ok(());
        }
        let client = self.client.as_mut().ok_or("The runtime is not connected")?;
        let access = client.capabilities().variables.clone();
        if access.subscribe && symbols.len() <= access.max_symbols as usize {
            if self.subscription.is_none() {
                self.subscriptions += 1;
                let id = format!("service-{}", self.subscriptions);
                self.subscription =
                    Some(client.subscribe_with(&id, &program, &symbols, interval, false)?);
            }
            if let Some(state) = self.subscription.as_ref().map(Subscription::state) {
                if let Some(error) = state.ended {
                    self.subscription = None;
                    return Err(error);
                }
                if let Some(values) = state.values {
                    self.store(values);
                }
            }
            return Ok(());
        }
        // Too many for one subscription: read in parts each interval.
        if Instant::now() < self.next_read {
            return Ok(());
        }
        self.next_read = Instant::now() + Duration::from_millis(u64::from(interval));
        let part = (access.max_symbols as usize).max(1);
        let mut values = Vec::with_capacity(symbols.len());
        for chunk in symbols.chunks(part) {
            values.extend(client.read(&program, chunk)?);
        }
        self.store(values);
        Ok(())
    }

    fn write(&mut self, path: &str, value: IecValue) -> Result<(), String> {
        let symbol = self
            .symbols
            .iter()
            .find(|s| s.symbol.path.eq_ignore_ascii_case(path))
            .filter(|s| s.writable)
            .map(|s| s.symbol.clone())
            .ok_or_else(|| format!("{path} cannot be written"))?;
        let target = WriteTarget::with_value(symbol, value)?;
        let program = self.program.clone();
        let result = self
            .connected()
            .and_then(|client| client.write(&program, WriteMode::Write, vec![target]));
        result.map(|_| ()).map_err(|error| {
            let message = error.message.clone();
            if error.ends_session() {
                self.lost(error);
            }
            message
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runtimes_arguments_are_read_and_secrets_come_from_the_environment() {
        let args = [
            "--config",
            "c.json",
            "--symbols",
            "s.json",
            "--data",
            "d",
            "--endpoint",
            "tls://127.0.0.1:4000",
            "--username",
            "extension:org.example.x",
            "--adapter",
            "a",
            "--ca",
            "ca.pem",
        ]
        .map(String::from);
        let arguments = Arguments::parse(args.clone()).unwrap();
        assert_eq!(arguments.username, "extension:org.example.x");
        assert_eq!(arguments.data, PathBuf::from("d"));
        assert!(Arguments::parse(args[..12].to_vec())
            .unwrap_err()
            .contains("--ca"));
        assert!(Arguments::parse(["--other".to_owned(), "x".to_owned()]).is_err());
        assert_eq!(secret("procerion-test-no-such-secret"), None);
    }
}
