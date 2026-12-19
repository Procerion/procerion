//! The server's connection to the runtime, through the runtime plugin as the HMI gateway has it:
//! one thread owns the connection, subscribes to the offered variables (or reads them each
//! interval when the runtime cannot subscribe to that many), writes what clients write and
//! checks their logins.
use crate::{Login, Runtime, Value};
use plc_runtime_client::opcua::OpcuaSymbol;
use plc_runtime_client::users::{Verified, VerifyUser, USERS_VERIFY_METHOD};
use plc_runtime_client::{
    ConnectOptions, IecValue, RpcClient, RpcError, Subscription, Symbol, WriteMode, WriteTarget,
};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// How long a client's write or login waits for the runtime.
const ANSWER: Duration = Duration::from_secs(5);
/// How long after a lost connection the next attempt is made.
const RECONNECT: Duration = Duration::from_secs(5);

enum Request {
    Write(String, IecValue, mpsc::Sender<Result<(), String>>),
    Verify(String, String, mpsc::Sender<Option<Login>>),
}

struct State {
    /// One per offered symbol, in the file's order.
    values: Vec<Option<(IecValue, SystemTime)>>,
    /// Why there are no values, when there are none.
    problem: Option<String>,
}

/// The real runtime, through its plugin.
pub struct RuntimeLink {
    index: std::collections::HashMap<String, usize>,
    state: Arc<Mutex<State>>,
    requests: Mutex<mpsc::Sender<Request>>,
}

/// How the link reaches the runtime.
pub struct LinkSettings {
    pub adapter: PathBuf,
    pub options: ConnectOptions,
    pub program: String,
    pub symbols: Vec<OpcuaSymbol>,
    pub interval_ms: u32,
}

impl RuntimeLink {
    pub fn start(settings: LinkSettings) -> Self {
        let index = settings
            .symbols
            .iter()
            .enumerate()
            .map(|(i, s)| (s.symbol.path.to_ascii_uppercase(), i))
            .collect();
        let state = Arc::new(Mutex::new(State {
            values: vec![None; settings.symbols.len()],
            problem: Some("Waiting for the runtime".into()),
        }));
        let (sender, receiver) = mpsc::channel();
        let shared = state.clone();
        std::thread::Builder::new()
            .name("runtime-link".into())
            .spawn(move || Worker::new(settings, shared, receiver).run())
            .expect("the runtime link starts");
        Self {
            index,
            state,
            requests: Mutex::new(sender),
        }
    }

    fn ask<T>(&self, make: impl FnOnce(mpsc::Sender<T>) -> Request) -> Option<T> {
        let (reply, answer) = mpsc::channel();
        self.requests.lock().ok()?.send(make(reply)).ok()?;
        answer.recv_timeout(ANSWER).ok()
    }
}

impl Runtime for RuntimeLink {
    fn value(&self, path: &str) -> Value {
        let Some(&i) = self.index.get(&path.to_ascii_uppercase()) else {
            return Value::Missing;
        };
        let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match (&state.values[i], &state.problem) {
            (_, Some(problem)) => Value::Unreachable(problem.clone()),
            (Some((value, at)), None) => Value::Good(value.clone(), *at),
            (None, None) => Value::Waiting,
        }
    }

    fn write(&self, path: &str, value: IecValue) -> Result<(), String> {
        self.ask(|reply| Request::Write(path.to_owned(), value, reply))
            .unwrap_or_else(|| Err("The runtime did not answer".into()))
    }

    fn verify(&self, name: &str, password: &str) -> Option<Login> {
        self.ask(|reply| Request::Verify(name.to_owned(), password.to_owned(), reply))
            .flatten()
    }
}

struct Worker {
    settings: LinkSettings,
    state: Arc<Mutex<State>>,
    requests: mpsc::Receiver<Request>,
    client: Option<RpcClient>,
    retry_at: Option<Instant>,
    subscription: Option<Subscription>,
    subscriptions: u32,
    /// Symbols the connected runtime can carry (STRING needs plugin API v1.13), by index.
    carried: Vec<usize>,
    next_read: Instant,
}

impl Worker {
    fn new(
        settings: LinkSettings,
        state: Arc<Mutex<State>>,
        requests: mpsc::Receiver<Request>,
    ) -> Self {
        Self {
            settings,
            state,
            requests,
            client: None,
            retry_at: None,
            subscription: None,
            subscriptions: 0,
            carried: Vec::new(),
            next_read: Instant::now(),
        }
    }

    fn run(mut self) {
        let interval = Duration::from_millis(u64::from(self.settings.interval_ms));
        loop {
            match self
                .requests
                .recv_timeout(Duration::from_millis(50).min(interval))
            {
                Ok(request) => self.answer(request),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
            if let Err(error) = self.refresh() {
                self.lost(error);
            }
        }
    }

    fn set_problem(&self, problem: Option<String>) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).problem = problem;
    }

    fn lost(&mut self, error: RpcError) {
        if error.ends_session() || self.client.is_none() {
            if self.client.is_some() {
                eprintln!("procerion-opcua: lost the runtime: {}", error.message);
            }
            self.client = None;
            self.subscription = None;
        }
        self.set_problem(Some(error.message));
    }

    fn connected(&mut self) -> Result<&mut RpcClient, RpcError> {
        if self.client.is_none() {
            if self.retry_at.is_some_and(|at| Instant::now() < at) {
                return Err("Waiting to reconnect to the runtime".into());
            }
            self.retry_at = Some(Instant::now() + RECONNECT);
            let mut client = RpcClient::spawn(&self.settings.adapter)?;
            client.connect(self.settings.options.clone())?;
            let access = client.capabilities().variables.clone();
            if !access.read {
                return Err("The runtime plugin cannot read variables".into());
            }
            self.carried = (0..self.settings.symbols.len())
                .filter(|&i| access.carries(&self.settings.symbols[i].symbol.kind))
                .collect();
            eprintln!("procerion-opcua: connected to the runtime");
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
            .map(|&i| self.settings.symbols[i].symbol.clone())
            .collect()
    }

    fn store(&self, values: Vec<IecValue>) {
        let now = SystemTime::now();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for (&i, value) in self.carried.iter().zip(values) {
            state.values[i] = Some((value, now));
        }
        state.problem = None;
    }

    /// New values from the subscription, or a read when it is due.
    fn refresh(&mut self) -> Result<(), RpcError> {
        let program = self.settings.program.clone();
        let interval = self.settings.interval_ms;
        self.connected()?;
        let symbols = self.carried_symbols();
        let client = self.client.as_mut().ok_or("The runtime is not connected")?;
        if symbols.is_empty() {
            self.set_problem(None);
            return Ok(());
        }
        let access = client.capabilities().variables.clone();
        if access.subscribe && symbols.len() <= access.max_symbols as usize {
            if self.subscription.is_none() {
                self.subscriptions += 1;
                let id = format!("opcua-{}", self.subscriptions);
                let client = self.client.as_mut().ok_or("The runtime is not connected")?;
                self.subscription =
                    Some(client.subscribe_with(&id, &program, &symbols, interval, false)?);
            }
            let state = self.subscription.as_ref().map(Subscription::state);
            if let Some(state) = state {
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
            let client = self.client.as_mut().ok_or("The runtime is not connected")?;
            values.extend(client.read(&program, chunk)?);
        }
        self.store(values);
        Ok(())
    }

    fn answer(&mut self, request: Request) {
        match request {
            Request::Write(path, value, reply) => {
                let _ = reply.send(self.write(&path, value));
            }
            Request::Verify(name, password, reply) => {
                let request = VerifyUser {
                    name,
                    password,
                    pin: None,
                };
                let answer = self.connected().and_then(|client| {
                    client.call(
                        USERS_VERIFY_METHOD,
                        serde_json::to_value(&request).unwrap_or_default(),
                    )
                });
                let login = match answer {
                    Ok(value) => serde_json::from_value::<Verified>(value)
                        .ok()
                        .and_then(|v| v.login),
                    Err(error) => {
                        eprintln!(
                            "procerion-opcua: could not check a login: {}",
                            error.message
                        );
                        self.lost(error);
                        None
                    }
                };
                let _ = reply.send(login);
            }
        }
    }

    fn write(&mut self, path: &str, value: IecValue) -> Result<(), String> {
        let symbol = self
            .settings
            .symbols
            .iter()
            .find(|s| s.symbol.path.eq_ignore_ascii_case(path))
            .filter(|s| s.writable)
            .map(|s| s.symbol.clone())
            .ok_or_else(|| format!("{path} cannot be written"))?;
        let target = WriteTarget::with_value(symbol, value)?;
        let program = self.settings.program.clone();
        let result = self
            .connected()
            .and_then(|client| client.write(&program, WriteMode::Write, vec![target]));
        result.map_err(|error| {
            let message = error.message.clone();
            if error.ends_session() {
                self.lost(error);
            }
            message
        })
    }
}
