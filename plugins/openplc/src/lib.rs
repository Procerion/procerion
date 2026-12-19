//! Independently written API adapter. No OpenPLC source is linked or copied.
/// The OpenPLC adapter's messages in Norwegian, English, German and French, with English keys. Programs that
/// show them install it with `procerion_i18n::install`; without it they stay English.
pub const CATALOG: &str = include_str!("translations.tsv");
pub mod compiler;
mod debug_socket;
pub mod deploy;
pub mod fixture;
mod milestone;
pub mod subscribe;
pub mod variables;
use plc_runtime_client::{
    Capabilities, ConnectOptions, ErrorKind, Probe, RpcError, RunState, Snapshot,
};
use reqwest::{blocking::Client, redirect::Policy, Url};
use serde_json::{json, Value};
use std::{io::Read, time::Duration};

pub fn endpoint(value: &str, allow_loopback_http: bool) -> Result<Url, RpcError> {
    let mut url = Url::parse(value).map_err(|_| procerion_i18n::tr("Invalid runtime address"))?;
    let host = url.host_str().ok_or(procerion_i18n::tr("The runtime address has no host name"))?;
    let loopback = host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback());
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/" | "/api" | "/api/")
    {
        return Err(procerion_i18n::tr("Use a base address without user information, query or extra path").into());
    }
    if url.scheme() != "https" && !(url.scheme() == "http" && loopback && allow_loopback_http) {
        return Err(
            procerion_i18n::tr("HTTPS is required. HTTP can only be allowed explicitly for a localhost test").into(),
        );
    }
    url.set_path("/api/");
    Ok(url)
}

pub struct Session {
    client: Client,
    base: Url,
    token: Option<String>,
    version: String,
    test_server: bool,
    debug: Option<debug_socket::DebugSocket>,
    debug_ca: Option<String>,
}
fn parse_state(response: &Value) -> Result<RunState, RpcError> {
    let raw = response
        .get("status")
        .and_then(Value::as_str)
        .ok_or(procerion_i18n::tr("The runtime status is missing or has the wrong type"))?;
    let text = raw.trim();
    let state = text.strip_prefix("STATUS:").unwrap_or(text);
    match state {
        "EMPTY" => Ok(RunState::Empty),
        "INIT" => Ok(RunState::Init),
        "TRANSITIONING" => Ok(RunState::Transitioning),
        "RUNNING" => Ok(RunState::Running),
        "STOPPED" => Ok(RunState::Stopped),
        "ERROR" => Ok(RunState::Error),
        _ => Err(
            procerion_i18n::tr("The runtime reports an unknown state. No control action is available.")
                .into(),
        ),
    }
}
impl Session {
    fn transport(options: &ConnectOptions) -> Result<Self, RpcError> {
        let base = endpoint(&options.endpoint, options.allow_loopback_http)?;
        let mut builder = Client::builder()
            .timeout(Duration::from_secs(5))
            .connect_timeout(Duration::from_secs(3))
            .redirect(Policy::none())
            .http1_only()
            .no_proxy();
        // Schannel validates Windows runtime certificates using the native chain policy.
        #[cfg(windows)]
        {
            builder = builder.use_native_tls();
        }
        if let Some(ca) = options.ca_pem.as_ref().filter(|s| !s.trim().is_empty()) {
            if ca.len() > 64 * 1024 {
                return Err(procerion_i18n::tr("The CA certificate is too large").into());
            }
            let certificate = reqwest::Certificate::from_pem(ca.as_bytes())
                .map_err(|_| procerion_i18n::tr("The CA certificate is not valid PEM"))?;
            builder = builder.add_root_certificate(certificate);
        }
        let client = builder
            .build()
            .map_err(|_| procerion_i18n::tr("Could not create the TLS client"))?;
        let mut session = Self {
            client,
            base,
            token: None,
            version: String::new(),
            test_server: false,
            debug: None,
            debug_ca: options.ca_pem.clone(),
        };
        let version = session.request("version", None)?;
        let number = version
            .get("version")
            .and_then(Value::as_str)
            .ok_or(procerion_i18n::tr("The runtime has no version information"))?;
        if number.len() > 80 || number.trim_start_matches('v').split('.').next() != Some("4") {
            return Err(procerion_i18n::tr("The adapter only supports identifiable OpenPLC v4 versions").into());
        }
        session.version = number.into();
        session.test_server =
            version.get("procerionTestServer").and_then(Value::as_bool) == Some(true);
        Ok(session)
    }
    pub fn probe(options: ConnectOptions) -> Result<Probe, RpcError> {
        let mut session = Self::transport(&options)?;
        let (status, body) = session.request_with_status("get-users-info", None, true)?;
        let needs_setup =
            status == 404 && body.get("msg").and_then(Value::as_str) == Some("No users found");
        if status == 404 && !needs_setup {
            return Err(procerion_i18n::tr("The runtime does not support the expected first-time status").into());
        }
        Ok(Probe {
            version: session.version,
            test_server: session.test_server,
            needs_setup,
        })
    }
    pub fn create_first_user(options: ConnectOptions) -> Result<(Self, Snapshot), RpcError> {
        if options.username.trim().is_empty() || options.password.is_empty() {
            return Err(procerion_i18n::tr("Enter user name and password").into());
        }
        if !Self::probe(options.clone())?.needs_setup {
            return Err(procerion_i18n::tr("The runtime already has a user. Use the normal login.").into());
        }
        let mut session = Self::transport(&options)?;
        session.request(
            "create-user",
            Some(json!({"username": options.username, "password": options.password})),
        )?;
        Self::connect(options).map_err(|_| procerion_i18n::tr("The user was created, but the login failed. Check the runtime and use the normal login.").into())
    }
    pub fn connect(options: ConnectOptions) -> Result<(Self, Snapshot), RpcError> {
        if options.username.is_empty() || options.password.is_empty() {
            return Err(procerion_i18n::tr("Enter user name and password").into());
        }
        let mut session = Self::transport(&options)?;
        let login = session.request(
            "login",
            Some(json!({"username":options.username,"password":options.password})),
        )?;
        let token = login
            .get("access_token")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 16384)
            .ok_or(procerion_i18n::tr("The login did not give a valid token"))?;
        session.token = Some(token.to_owned());
        let snapshot = session.status()?;
        Ok((session, snapshot))
    }
    fn request(&mut self, path: &str, body: Option<Value>) -> Result<Value, RpcError> {
        self.request_with_status(path, body, false)
            .map(|(_, body)| body)
    }
    fn request_with_status(
        &mut self,
        path: &str,
        body: Option<Value>,
        allow_missing: bool,
    ) -> Result<(u16, Value), RpcError> {
        let url = self.base.join(path).map_err(|_| procerion_i18n::tr("Invalid API path"))?;
        let mut request = match body {
            Some(body) => self.client.post(url).json(&body),
            None => self.client.get(url),
        };
        if let Some(token) = &self.token {
            request = request.bearer_auth(token);
        }
        let response = request.send().map_err(|error| {
            use std::error::Error;
            let mut source = error.source();
            let mut details = Vec::new();
            while let Some(cause) = source {
                details.push(cause.to_string());
                source = cause.source();
                if details.len() == 6 {
                    break;
                }
            }
            RpcError::new(
                ErrorKind::Unavailable,
                procerion_i18n::format("Network or TLS error: {}. For start/stop: refresh the status before trying again", &[&(details.join(": ")).to_string()]),
            )
        })?;
        if matches!(response.status().as_u16(), 401 | 403) {
            self.token = None;
            return Err(RpcError::new(
                ErrorKind::Authentication,
                procerion_i18n::tr("The login was rejected or the session has expired. Connect again"),
            ));
        }
        if !response.status().is_success() && !(allow_missing && response.status().as_u16() == 404)
        {
            return Err(procerion_i18n::format("The runtime answered HTTP {}", &[&(response.status().as_u16()).to_string()]).into());
        }
        let code = response.status().as_u16();
        let mut bytes = Vec::new();
        response
            .take(65537)
            .read_to_end(&mut bytes)
            .map_err(|_| procerion_i18n::tr("Could not read the runtime's answer"))?;
        if bytes.len() > 65536 {
            return Err(procerion_i18n::tr("The runtime's answer is too large").into());
        }
        serde_json::from_slice(&bytes)
            .map(|body| (code, body))
            .map_err(|_| procerion_i18n::tr("The runtime did not answer with valid JSON").into())
    }
    fn require_login(&self) -> Result<(), RpcError> {
        if self.token.is_none() {
            Err(RpcError::new(
                ErrorKind::NotConnected,
                procerion_i18n::tr("No logged-in session"),
            ))
        } else {
            Ok(())
        }
    }
    pub fn status(&mut self) -> Result<Snapshot, RpcError> {
        self.require_login()?;
        let response = self.request("status", None)?;
        let state = parse_state(&response)?;
        Ok(Snapshot {
            version: self.version.clone(),
            state,
            test_server: self.test_server,
            capabilities: capabilities(!self.test_server, self.deploy_allowed()),
            // OpenPLC compiles the program on the device.
            target: None,
            services: Vec::new(),
            io: None,
            remote_io: Vec::new(),
            tasks: Vec::new(),
            drivers: Vec::new(),
            login: None,
        })
    }
    pub fn start(&mut self) -> Result<Snapshot, RpcError> {
        self.control(true)
    }
    pub fn stop(&mut self) -> Result<Snapshot, RpcError> {
        self.control(false)
    }
    fn control(&mut self, start: bool) -> Result<Snapshot, RpcError> {
        self.require_login()?;
        // The upstream API uses GET for control. Never retry or follow redirects here.
        let response = self.request(if start { "start-plc" } else { "stop-plc" }, None)?;
        if response.get("status").is_none_or(Value::is_null) {
            return Err(procerion_i18n::tr("No acknowledgement from the runtime; refresh the status").into());
        }
        let mut snapshot = self.status()?;
        for _ in 0..20 {
            if snapshot.state != RunState::Transitioning {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            snapshot = self.status()?;
        }
        let expected = if start {
            RunState::Running
        } else {
            RunState::Stopped
        };
        if snapshot.state != expected {
            return Err(RpcError::new(
                ErrorKind::Failed,
                procerion_i18n::tr("The runtime did not reach the requested state; refresh the status before the next action"),
            ));
        }
        Ok(snapshot)
    }
}

#[derive(Default)]
pub struct Adapter {
    initialized: bool,
    session: Option<Session>,
    deployments: deploy::Deployments,
    builds: compiler::Builds,
    subscriptions: subscribe::Subscriptions,
}
fn capabilities(variables: bool, deploy: bool) -> Capabilities {
    Capabilities {
        status: true,
        start_stop: true,
        deploy,
        debug: false,
        variables: if variables {
            variables::access()
        } else {
            Default::default()
        },
        compile: Default::default(),
        points: false,
        // OpenPLC drives its own I/O; no fieldbus.json and no bus scan.
        fieldbus: Vec::new(),
        scan: false,
        update: false,
        // No scope, black box or notes: OpenPLC has no recorder.
        ..Default::default()
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(ErrorKind::InvalidRequest, message)
}

fn not_connected() -> RpcError {
    RpcError::new(ErrorKind::NotConnected, procerion_i18n::tr("No runtime connected"))
}

impl Adapter {
    pub fn dispatch(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        if method == "plugin.initialize" {
            if params.pointer("/api/major").and_then(Value::as_u64)
                != Some(plc_runtime_client::API_MAJOR)
            {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    "Uforenlig plugin-API",
                ));
            }
            self.initialized = true;
            let toolchains = self.builds.toolchains();
            return Ok(json!({
                "api": {"major": plc_runtime_client::API_MAJOR, "minor": plc_runtime_client::API_MINOR},
                "roles": if toolchains.is_empty() { json!(["runtime"]) } else { json!(["runtime", "compiler"]) },
                "capabilities": Capabilities {
                    compile: plc_runtime_client::Compile { toolchains, ..Default::default() },
                    points: false,
                    ..capabilities(true, true)
                },
            }));
        }
        if !self.initialized {
            return Err(invalid(procerion_i18n::tr("The adapter is not initialized")));
        }
        if method == "runtime.probe" {
            let options =
                serde_json::from_value(params).map_err(|_| invalid("Ugyldige tilkoblingsvalg"))?;
            return serde_json::to_value(Session::probe(options)?)
                .map_err(|_| procerion_i18n::tr("Could not encode the first-time status").into());
        }
        let result = match method {
            plc_runtime_client::BUILD_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid build request: {}", &[&error.to_string()])))?;
                let operation = self.builds.start(request)?;
                return serde_json::to_value(operation)
                    .map_err(|_| procerion_i18n::tr("Could not encode the build operation").into());
            }
            plc_runtime_client::BUILD_OPERATION_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid operation request: {}", &[&error.to_string()])))?;
                let operation = self.builds.poll(request)?;
                return serde_json::to_value(operation)
                    .map_err(|_| procerion_i18n::tr("Could not encode the build operation").into());
            }
            plc_runtime_client::PREPARE_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid upload request: {}", &[&error.to_string()])))?;
                let session = self.session.as_mut().ok_or_else(not_connected)?;
                let plan = self.deployments.prepare(session, request)?;
                return serde_json::to_value(plan).map_err(|_| procerion_i18n::tr("Could not encode the plan").into());
            }
            plc_runtime_client::COMMIT_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid upload request: {}", &[&error.to_string()])))?;
                let session = self.session.as_mut().ok_or_else(not_connected)?;
                let operation = self.deployments.commit(session, request)?;
                return serde_json::to_value(operation)
                    .map_err(|_| procerion_i18n::tr("Could not encode the operation").into());
            }
            plc_runtime_client::OPERATION_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid operation request: {}", &[&error.to_string()])))?;
                let session = self.session.as_mut().ok_or_else(not_connected)?;
                let operation = self.deployments.poll(session, request)?;
                return serde_json::to_value(operation)
                    .map_err(|_| procerion_i18n::tr("Could not encode the operation").into());
            }
            plc_runtime_client::READ_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid read request: {}", &[&error.to_string()])))?;
                let session = self.session.as_mut().ok_or_else(not_connected)?;
                if session.test_server {
                    return Err(RpcError::new(
                        ErrorKind::Unsupported,
                        procerion_i18n::tr("The API test server has no debug access"),
                    ));
                }
                let reply = variables::read(&request, |program, addresses| {
                    session.read_variables(program, addresses)
                })?;
                return serde_json::to_value(reply).map_err(|_| procerion_i18n::tr("Could not encode the values").into());
            }
            plc_runtime_client::WRITE_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid write request: {}", &[&error.to_string()])))?;
                let session = self.session.as_mut().ok_or_else(not_connected)?;
                if session.test_server {
                    return Err(RpcError::new(
                        ErrorKind::Unsupported,
                        procerion_i18n::tr("The API test server has no debug access"),
                    ));
                }
                let reply = variables::write(&request, |program, address, value| {
                    session.force_variable(program, address, value)
                })?;
                return serde_json::to_value(reply).map_err(|_| procerion_i18n::tr("Could not encode the answer").into());
            }
            plc_runtime_client::SUBSCRIBE_METHOD => {
                let request = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid subscription request: {}", &[&error.to_string()])))?;
                let session = self.session.as_ref().ok_or_else(not_connected)?;
                if session.test_server {
                    return Err(RpcError::new(
                        ErrorKind::Unsupported,
                        procerion_i18n::tr("The API test server has no debug access"),
                    ));
                }
                let reply = self
                    .subscriptions
                    .subscribe(request, std::time::Instant::now())?;
                return serde_json::to_value(reply)
                    .map_err(|_| procerion_i18n::tr("Could not encode the subscription").into());
            }
            plc_runtime_client::UNSUBSCRIBE_METHOD => {
                let request: plc_runtime_client::Unsubscribe = serde_json::from_value(params)
                    .map_err(|error| invalid(procerion_i18n::format("Invalid unsubscribe: {}", &[&error.to_string()])))?;
                self.subscriptions.unsubscribe(&request.subscription);
                return serde_json::to_value(request).map_err(|_| procerion_i18n::tr("Could not encode the answer").into());
            }
            "openplc.readTest" => {
                return serde_json::to_value(
                    self.session.as_mut().ok_or_else(not_connected)?.read_test(
                        params["md5"]
                            .as_str()
                            .ok_or_else(|| invalid(procerion_i18n::tr("The program identity is missing")))?,
                    )?,
                )
                .map_err(|_| procerion_i18n::tr("Invalid values").into())
            }
            "runtime.createFirstUser" => {
                self.session = None;
                self.deployments = Default::default();
                self.subscriptions.clear();
                let options = serde_json::from_value(params)
                    .map_err(|_| invalid("Ugyldige tilkoblingsvalg"))?;
                let (session, snapshot) = Session::create_first_user(options)?;
                self.session = Some(session);
                snapshot
            }
            "runtime.connect" => {
                self.session = None;
                self.deployments = Default::default();
                self.subscriptions.clear();
                let options = serde_json::from_value(params)
                    .map_err(|_| invalid("Ugyldige tilkoblingsvalg"))?;
                let (session, snapshot) = Session::connect(options)?;
                self.session = Some(session);
                snapshot
            }
            "runtime.status" => self.session.as_mut().ok_or_else(not_connected)?.status()?,
            "runtime.start" => self.session.as_mut().ok_or_else(not_connected)?.start()?,
            "runtime.stop" => self.session.as_mut().ok_or_else(not_connected)?.stop()?,
            _ => {
                return Err(RpcError::new(
                    ErrorKind::Unsupported,
                    procerion_i18n::tr("The action is not supported by the adapter"),
                ))
            }
        };
        serde_json::to_value(result).map_err(|_| procerion_i18n::tr("Could not encode the adapter status").into())
    }

    /// When the next subscription sample is due, if any subscription is active.
    pub fn next_sample(&self) -> Option<std::time::Instant> {
        self.subscriptions.next_due()
    }

    /// Samples due subscriptions and returns the `runtime.update` params to send.
    pub fn sample(&mut self, now: std::time::Instant) -> Vec<plc_runtime_client::Update> {
        let session = &mut self.session;
        self.subscriptions.sample(now, |request| {
            let session = session.as_mut().ok_or_else(not_connected)?;
            variables::read(request, |program, addresses| {
                session.read_variables(program, addresses)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every text the crate translates has a row in its catalog, and the catalog is valid.
    #[test]
    fn every_translated_text_has_a_catalog_row() {
        procerion_i18n::validate(super::CATALOG).unwrap();
        let mut missing = Vec::new();
        for source in [include_str!("compiler.rs"), include_str!("debug_socket.rs"), include_str!("deploy.rs"), include_str!("fixture.rs"), include_str!("lib.rs"), include_str!("main.rs"), include_str!("milestone.rs"), include_str!("subscribe.rs"), include_str!("variables.rs")] {
            missing.extend(procerion_i18n::missing_rows(super::CATALOG, source));
        }
        assert!(missing.is_empty(), "texts without a catalog row: {missing:?}");
    }

    /// The build script's stages and messages (`Write-Output '…'`, `throw '…'`) have
    /// catalog rows, so the adapter can show them in the user's language.
    #[test]
    fn the_build_scripts_lines_have_catalog_rows() {
        let english: std::collections::HashSet<&str> =
            CATALOG.lines().filter_map(|row| row.split('\t').nth(1)).collect();
        let script = include_str!("../../../scripts/build-openplc-test.ps1");
        let mut missing = Vec::new();
        for marker in ["Write-Output '", "throw '"] {
            for (at, _) in script.match_indices(marker) {
                let text = &script[at + marker.len()..];
                let text = &text[..text.find('\'').unwrap()];
                let text = text.split_once("] ").map_or(text, |(_, stage)| stage);
                let text = text.strip_prefix("Compiling Structured Text with STruC++ ")
                    .map_or(text, |_| "Compiling Structured Text with STruC++ {}");
                if !english.contains(text) {
                    missing.push(text.to_owned());
                }
            }
        }
        assert!(missing.is_empty(), "build script lines without a catalog row: {missing:?}");
    }
    #[test]
    fn runtime_socket_status_and_documented_status_are_supported() {
        for (name, expected) in [
            ("EMPTY", RunState::Empty),
            ("INIT", RunState::Init),
            ("TRANSITIONING", RunState::Transitioning),
            ("RUNNING", RunState::Running),
            ("STOPPED", RunState::Stopped),
            ("ERROR", RunState::Error),
        ] {
            assert_eq!(parse_state(&json!({"status":name})).unwrap(), expected);
            assert_eq!(
                parse_state(&json!({"status":format!("STATUS:{name}\r\n")})).unwrap(),
                expected
            );
        }
        for value in [
            json!({}),
            json!({"status":null}),
            json!({"status":"No response from runtime"}),
            json!({"status":"STATUS:UNKNOWN\n"}),
        ] {
            assert!(parse_state(&value).is_err());
        }
    }
    #[test]
    fn endpoint_policy_and_unknown_methods_fail_closed() {
        for address in [
            "http://example.com",
            "https://user:pass@example.com",
            "https://host/api/start-plc",
            "https://host?token=secret",
        ] {
            assert!(endpoint(address, true).is_err());
        }
        assert!(endpoint("http://127.0.0.1:9999", false).is_err());
        assert!(endpoint("http://127.0.0.1:9999", true).is_ok());
        assert!(endpoint("https://localhost:8443", false).is_ok());
        let mut adapter = Adapter::default();
        assert!(adapter.dispatch("runtime.status", json!({})).is_err());
        adapter
            .dispatch("plugin.initialize", json!({"api":{"major":1}}))
            .unwrap();
        assert!(adapter.dispatch("runtime.deploy", json!({})).is_err());
    }
    #[test]
    fn handshake_announces_variable_reads_and_deployment() {
        let mut adapter = Adapter::default();
        let reply = adapter
            .dispatch("plugin.initialize", json!({"api":{"major":1,"minor":1}}))
            .unwrap();
        let info: plc_runtime_client::PluginInfo = serde_json::from_value(reply).unwrap();
        assert_eq!(info.api.minor, plc_runtime_client::API_MINOR);
        assert_eq!(info.roles, ["runtime"]);
        assert_eq!(info.capabilities.variables, variables::access());
        assert!(info.capabilities.deploy);
        let request = json!({"program": "a".repeat(32), "symbols": [{"path":"A","type":"BOOL","address":{"array":0,"element":0}}]});
        let error = adapter
            .dispatch(plc_runtime_client::READ_METHOD, request)
            .unwrap_err();
        assert_eq!(error, not_connected());
        for removed in [
            "openplc.readVariables",
            "openplc.uploadTest",
            "openplc.compilationStatus",
        ] {
            assert_eq!(
                adapter.dispatch(removed, json!({})).unwrap_err().kind,
                Some(ErrorKind::Unsupported)
            );
        }
        let prepare = json!({"artifact": {"path": "x.zip", "sha256": "a".repeat(64), "program": "a".repeat(32)}});
        let error = adapter
            .dispatch(plc_runtime_client::PREPARE_METHOD, prepare)
            .unwrap_err();
        assert_eq!(error, not_connected());
    }
}
