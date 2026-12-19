//! Synthetic localhost HTTP fixture. Does not contain or execute PLC code.
use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
    time::Duration,
};

pub struct Fixture {
    pub endpoint: String,
    shutdown: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    pub requests: Arc<Mutex<Vec<String>>>,
}
impl Fixture {
    pub fn spawn_unconfigured() -> std::io::Result<Self> {
        Self::from_listener_with_user(TcpListener::bind("127.0.0.1:0")?, None)
    }
    pub fn spawn() -> std::io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        Self::from_listener(listener)
    }
    pub fn from_listener(listener: TcpListener) -> std::io::Result<Self> {
        Self::from_listener_with_user(listener, Some(("test".into(), "test".into())))
    }
    fn from_listener_with_user(
        listener: TcpListener,
        mut user: Option<(String, String)>,
    ) -> std::io::Result<Self> {
        if !listener.local_addr()?.ip().is_loopback() {
            return Err(std::io::Error::other("Fixture must bind to loopback"));
        }
        let endpoint = format!("http://{}", listener.local_addr()?);
        listener.set_nonblocking(true)?;
        let shutdown = Arc::new(AtomicBool::new(false));
        let stop = shutdown.clone();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let records = requests.clone();
        let handle = thread::spawn(move || {
            let mut running = false;
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if let Err(error) = handle(stream, &mut running, &records, &mut user) {
                            eprintln!("Fixture connection failed: {error}");
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10))
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(Self {
            endpoint,
            shutdown,
            thread: Some(handle),
            requests,
        })
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
fn handle(
    mut stream: TcpStream,
    running: &mut bool,
    records: &Mutex<Vec<String>>,
    user: &mut Option<(String, String)>,
) -> std::io::Result<()> {
    // Accepted sockets may inherit nonblocking mode on Windows.
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte)?;
        header.push(byte[0]);
        if header.len() > 8192 {
            return Err(std::io::Error::other("Header too large"));
        }
    }
    let text = String::from_utf8_lossy(&header);
    let first = text.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    {
        let mut records = records.lock().unwrap();
        if records.len() >= 256 {
            records.remove(0);
        }
        records.push(format!("{method} {path}"));
    }
    let length: usize = text
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("Content-Length")
                .then(|| value.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    if length > 4096 {
        return Err(std::io::Error::other("Body too large"));
    }
    let mut bytes = vec![0; length];
    stream.read_exact(&mut bytes)?;
    let authorized = text.lines().any(|line| {
        line.split_once(':').is_some_and(|(k, v)| {
            k.eq_ignore_ascii_case("Authorization") && v.trim() == "Bearer fixture-token"
        })
    });
    let (status, body) = match (method, path) {
        ("GET", "/api/version") => (
            200,
            json!({"version":"v4.3.1-fixture","procerionTestServer":true}),
        ),
        ("GET", "/api/get-users-info") => {
            if user.is_none() {
                (404, json!({"msg":"No users found"}))
            } else {
                (200, json!({"msg":"Users found"}))
            }
        }
        ("POST", "/api/create-user") => {
            let input: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if user.is_some() {
                (401, json!({"msg":"Authentication required"}))
            } else if let (Some(username), Some(password)) =
                (input["username"].as_str(), input["password"].as_str())
            {
                if username.is_empty() || password.is_empty() {
                    (400, json!({"msg":"Missing fields"}))
                } else {
                    *user = Some((username.into(), password.into()));
                    (201, json!({"msg":"User created", "id":1}))
                }
            } else {
                (400, json!({"msg":"Missing fields"}))
            }
        }
        ("POST", "/api/login") => {
            let input: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            if user.as_ref().is_some_and(|(username, password)| {
                input["username"].as_str() == Some(username)
                    && input["password"].as_str() == Some(password)
            }) {
                (200, json!({"access_token":"fixture-token"}))
            } else {
                (401, json!({"error":"Invalid credentials"}))
            }
        }
        _ if !authorized => (401, json!({"error":"Unauthorized"})),
        ("GET", "/api/status") => (
            200,
            json!({"status":if *running { "STATUS:RUNNING\n" } else { "STATUS:STOPPED\n" }}),
        ),
        ("GET", "/api/start-plc") => {
            *running = true;
            (200, json!({"status":"PLC started successfully"}))
        }
        ("GET", "/api/stop-plc") => {
            *running = false;
            (200, json!({"status":"PLC stopped successfully"}))
        }
        _ => (404, json!({"error":"Unsupported fixture endpoint"})),
    };
    let body = body.to_string();
    write!(stream, "HTTP/1.1 {status} Response\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
    stream.flush()
}
