//! TLS for the HMI gateway (Studio 0.999.270, runtime v0.72.0): on the PLC the gateway serves
//! its pages and WebSockets over HTTPS/WSS with the control port's certificate, and takes a
//! renewed certificate for the next connection; panels connect with `wss://`.
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// The certificates in PEM text.
fn certificates(text: &[u8]) -> Result<Vec<CertificateDer<'static>>, String> {
    let chain = CertificateDer::pem_slice_iter(text)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("invalid certificate: {error}"))?;
    if chain.is_empty() {
        return Err("no certificate".into());
    }
    Ok(chain)
}

/// The certificate and key the gateway serves with, read again when the certificate file
/// changes (a renewal from Studio writes new files).
pub struct ServerTls {
    certificate: PathBuf,
    key: PathBuf,
    current: Mutex<(Option<SystemTime>, Arc<rustls::ServerConfig>)>,
}

impl std::fmt::Debug for ServerTls {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerTls")
            .field("certificate", &self.certificate)
            .finish_non_exhaustive()
    }
}

impl ServerTls {
    pub fn load(certificate: &Path, key: &Path) -> Result<Self, String> {
        let config = Self::read(certificate, key)?;
        Ok(Self {
            certificate: certificate.to_owned(),
            key: key.to_owned(),
            current: Mutex::new((modified(certificate), config)),
        })
    }

    fn read(certificate: &Path, key: &Path) -> Result<Arc<rustls::ServerConfig>, String> {
        let text =
            std::fs::read(certificate).map_err(|e| format!("{}: {e}", certificate.display()))?;
        let chain = certificates(&text).map_err(|e| format!("{}: {e}", certificate.display()))?;
        // The key is never shown in a message.
        let key_text = std::fs::read(key).map_err(|e| format!("{}: {e}", key.display()))?;
        let key = PrivateKeyDer::from_pem_slice(&key_text)
            .map_err(|_| format!("{}: no private key", key.display()))?;
        let config = rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_no_client_auth()
            .with_single_cert(chain, key)
            .map_err(|e| format!("{}: {e}", certificate.display()))?;
        Ok(Arc::new(config))
    }

    /// The setup for the next connection: read again when the certificate file changed. A
    /// renewal half written keeps the previous setup until both files fit.
    pub fn config(&self) -> Arc<rustls::ServerConfig> {
        let Ok(mut current) = self.current.lock() else {
            return Self::read(&self.certificate, &self.key)
                .expect("the certificate could be read before");
        };
        let now = modified(&self.certificate);
        if now != current.0 {
            if let Ok(config) = Self::read(&self.certificate, &self.key) {
                *current = (now, config);
            }
        }
        current.1.clone()
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// A connection to a browser or panel: plain, or TLS.
pub enum Connection {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ServerConnection, TcpStream>>),
}

impl Connection {
    /// The connection with `tls` (the handshake happens on the first read), or plain.
    pub fn accept(stream: TcpStream, tls: Option<&ServerTls>) -> std::io::Result<Self> {
        Ok(match tls {
            Some(tls) => {
                let connection =
                    rustls::ServerConnection::new(tls.config()).map_err(std::io::Error::other)?;
                Self::Tls(Box::new(rustls::StreamOwned::new(connection, stream)))
            }
            None => Self::Plain(stream),
        })
    }

    pub fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(stream) => stream,
            Self::Tls(stream) => stream.get_ref(),
        }
    }

    /// Ends the answer: everything sent, TLS closed, no more writing.
    pub fn finish(&mut self) {
        if let Self::Tls(stream) = self {
            stream.conn.send_close_notify();
        }
        let _ = self.flush();
        let _ = self.tcp().shutdown(std::net::Shutdown::Write);
    }
}

impl Read for Connection {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Tls(stream) => stream.read(buffer),
        }
    }
}

impl Write for Connection {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buffer),
            Self::Tls(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

/// A stream that first gives back bytes already read from it: the gateway reads the request
/// head itself, and the WebSocket handshake then reads it again from here.
pub struct Replay<S> {
    read: Vec<u8>,
    at: usize,
    pub inner: S,
}

impl<S> Replay<S> {
    pub fn new(read: Vec<u8>, inner: S) -> Self {
        Self { read, at: 0, inner }
    }
}

impl<S: Read> Read for Replay<S> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        if self.at < self.read.len() {
            let n = buffer.len().min(self.read.len() - self.at);
            buffer[..n].copy_from_slice(&self.read[self.at..self.at + n]);
            self.at += n;
            return Ok(n);
        }
        self.inner.read(buffer)
    }
}

impl<S: Write> Write for Replay<S> {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// Reads until the end of a request head (`\r\n\r\n`), at most `max` bytes: what was read, and
/// where the head ends. `None` when the peer closed or sent no complete head in time.
pub fn read_head(stream: &mut impl Read, max: usize) -> Option<(Vec<u8>, usize)> {
    let mut read = Vec::new();
    let mut buffer = [0u8; 1024];
    loop {
        let n = stream.read(&mut buffer).ok()?;
        if n == 0 {
            return None;
        }
        read.extend_from_slice(&buffer[..n]);
        if let Some(end) = read.windows(4).position(|window| window == b"\r\n\r\n") {
            return Some((read, end));
        }
        if read.len() >= max {
            return Some((read, max));
        }
    }
}

/// A panel's TLS setup: the CA in `ca_pem`, else the public roots.
pub fn client_config(ca_pem: Option<&str>) -> Result<Arc<rustls::ClientConfig>, String> {
    let mut roots = rustls::RootCertStore::empty();
    match ca_pem {
        Some(text) => {
            for certificate in certificates(text.as_bytes())? {
                roots
                    .add(certificate)
                    .map_err(|e| format!("invalid CA certificate: {e}"))?;
            }
        }
        None => roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned()),
    }
    let config = rustls::ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| e.to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// A panel's connection to a gateway.
pub enum ClientStream {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl ClientStream {
    /// TLS to `host` (a name or address, without port or brackets) over `stream`.
    pub fn secure(stream: TcpStream, host: &str, ca_pem: Option<&str>) -> Result<Self, String> {
        let name = ServerName::try_from(host.to_owned())
            .map_err(|_| format!("«{host}» is not a host name"))?;
        let connection = rustls::ClientConnection::new(client_config(ca_pem)?, name)
            .map_err(|e| e.to_string())?;
        Ok(Self::Tls(Box::new(rustls::StreamOwned::new(
            connection, stream,
        ))))
    }

    pub fn tcp(&self) -> &TcpStream {
        match self {
            Self::Plain(stream) => stream,
            Self::Tls(stream) => stream.get_ref(),
        }
    }
}

impl Read for ClientStream {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.read(buffer),
            Self::Tls(stream) => stream.read(buffer),
        }
    }
}

impl Write for ClientStream {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Plain(stream) => stream.write(buffer),
            Self::Tls(stream) => stream.write(buffer),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Plain(stream) => stream.flush(),
            Self::Tls(stream) => stream.flush(),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A CA and a server certificate for `localhost`/127.0.0.1 signed by it, in `dir`: the CA
    /// as PEM, and the server's certificate and key files.
    pub(crate) fn certificate_set(dir: &Path) -> (String, PathBuf, PathBuf) {
        let ca_key = rcgen::KeyPair::generate().unwrap();
        let mut ca_params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Test CA");
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let key = rcgen::KeyPair::generate().unwrap();
        let params =
            rcgen::CertificateParams::new(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
        let server = params.signed_by(&key, &ca, &ca_key).unwrap();
        let (certificate, key_file) = (dir.join("server.pem"), dir.join("server.key"));
        std::fs::write(&certificate, server.pem() + &ca.pem()).unwrap();
        std::fs::write(&key_file, key.serialize_pem()).unwrap();
        (ca.pem(), certificate, key_file)
    }

    /// An empty folder of its own under the temporary folder.
    pub(crate) fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("procerion-hmi-tls-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_renewed_certificate_is_read_for_the_next_connection() {
        let dir = scratch("renewal");
        let (_, certificate, key) = certificate_set(&dir);
        let tls = ServerTls::load(&certificate, &key).unwrap();
        let first = tls.config();
        assert!(
            Arc::ptr_eq(&first, &tls.config()),
            "unchanged files are not read again"
        );
        std::thread::sleep(std::time::Duration::from_millis(20));
        certificate_set(&dir);
        // Some file systems keep the time in seconds.
        let file = std::fs::File::options()
            .write(true)
            .open(&certificate)
            .unwrap();
        file.set_modified(SystemTime::now() + std::time::Duration::from_secs(2))
            .unwrap();
        assert!(!Arc::ptr_eq(&first, &tls.config()));
        // A broken file keeps the setup that worked.
        std::fs::write(&certificate, "broken").unwrap();
        let file = std::fs::File::options()
            .write(true)
            .open(&certificate)
            .unwrap();
        file.set_modified(SystemTime::now() + std::time::Duration::from_secs(4))
            .unwrap();
        let kept = tls.config();
        assert!(Arc::ptr_eq(&kept, &tls.config()));
        assert!(ServerTls::load(&certificate, &key).is_err());
    }

    #[test]
    fn a_replay_gives_back_what_was_read_first() {
        let mut stream = std::io::Cursor::new(b"GET / HTTP/1.1\r\nHost: x\r\n\r\nrest".to_vec());
        let (read, end) = read_head(&mut stream, 8192).unwrap();
        assert_eq!(&read[..end], b"GET / HTTP/1.1\r\nHost: x");
        let mut replay = Replay::new(read, stream);
        let mut all = String::new();
        replay.read_to_string(&mut all).unwrap();
        assert_eq!(all, "GET / HTTP/1.1\r\nHost: x\r\n\r\nrest");
        assert!(client_config(Some("no certificate")).is_err());
        assert!(client_config(None).is_ok());
    }
}
