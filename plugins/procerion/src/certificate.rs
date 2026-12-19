//! `runtime.certificate` (plugin API v1.15): the certificates a runtime presents, fetched
//! without trusting them. The handshake is completed so the server proves it holds the key of
//! the certificate it shows; nothing is sent after it, and the connection is closed.
use crate::{endpoint, invalid, unavailable};
use plc_runtime_client::certificate::{describe, CertificateChain, PresentedCertificate};
use plc_runtime_client::RpcError;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Accepts any certificate for this one handshake and keeps the chain. The handshake's
/// signatures are still checked against the presented certificate.
#[derive(Debug)]
struct Recorder {
    chain: Mutex<Vec<CertificateDer<'static>>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for Recorder {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let mut chain = self.chain.lock().unwrap_or_else(|e| e.into_inner());
        chain.clear();
        chain.push(end_entity.clone().into_owned());
        chain.extend(intermediates.iter().map(|c| c.clone().into_owned()));
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// A DER certificate as the host shows it.
pub(crate) fn presented(der: &[u8]) -> Result<PresentedCertificate, String> {
    use base64::Engine;
    use sha2::{Digest, Sha256};
    let mut certificate = describe(der)?;
    let text = base64::engine::general_purpose::STANDARD.encode(der);
    let mut pem = String::from("-----BEGIN CERTIFICATE-----\n");
    for line in text.as_bytes().chunks(64) {
        pem.push_str(std::str::from_utf8(line).unwrap_or_default());
        pem.push('\n');
    }
    pem.push_str("-----END CERTIFICATE-----\n");
    certificate.pem = pem;
    certificate.sha256 = Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":");
    Ok(certificate)
}

/// The chain the runtime at `address` (`tls://host:port`) presents.
pub(crate) fn fetch(address: &str) -> Result<CertificateChain, RpcError> {
    let target = endpoint(address, false)?;
    if !target.tls {
        return Err(invalid(procerion_i18n::tr("Only a TLS address has a certificate")));
    }
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let recorder = Arc::new(Recorder { chain: Mutex::new(Vec::new()), provider: provider.clone() });
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|_| unavailable(procerion_i18n::tr("Could not create the TLS client")))?
        .dangerous()
        .with_custom_certificate_verifier(recorder.clone())
        .with_no_client_auth();
    let name = ServerName::try_from(target.host.clone()).map_err(|_| invalid(procerion_i18n::tr("Invalid host name for TLS")))?;
    let address = (target.host.as_str(), target.port)
        .to_socket_addrs()
        .map_err(|e| unavailable(procerion_i18n::format("Could not find {}: {}", &[&(target.host).to_string(), &e.to_string()])))?
        .next()
        .ok_or_else(|| unavailable(procerion_i18n::format("Could not find {}", &[&(target.host).to_string()])))?;
    let mut tcp = TcpStream::connect_timeout(&address, Duration::from_secs(3))
        .map_err(|e| unavailable(procerion_i18n::format("The runtime does not answer on {}:{}: {}", &[&(target.host).to_string(), &(target.port).to_string(), &e.to_string()])))?;
    tcp.set_read_timeout(Some(Duration::from_secs(5))).ok();
    tcp.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let mut connection = rustls::ClientConnection::new(Arc::new(config), name)
        .map_err(|_| unavailable(procerion_i18n::tr("Could not start TLS")))?;
    while connection.is_handshaking() {
        connection
            .complete_io(&mut tcp)
            .map_err(|e| unavailable(procerion_i18n::format("TLS error: {}", &[&e.to_string()])))?;
    }
    connection.send_close_notify();
    let _ = connection.complete_io(&mut tcp);
    let chain = recorder.chain.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let certificates = chain
        .iter()
        .take(plc_runtime_client::certificate::MAX_CERTIFICATES)
        .map(|der| presented(der))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| RpcError::from(e.as_str()))?;
    let chain = CertificateChain { certificates };
    chain.check()?;
    Ok(chain)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::pem::PemObject;
    use std::io::Read;

    /// A TLS server on loopback with the runtime's own certificate set (`certificate::issue`),
    /// sending the server certificate and its CA as the runtime does.
    fn server(dir: &std::path::Path, with_ca: bool) -> u16 {
        procerion_runtime::certificate::issue(dir, &["127.0.0.1".into()]).unwrap();
        let mut chain: Vec<CertificateDer<'static>> =
            CertificateDer::pem_file_iter(dir.join("server.pem")).unwrap().map(Result::unwrap).collect();
        if with_ca {
            chain.extend(CertificateDer::pem_file_iter(dir.join("ca.pem")).unwrap().map(Result::unwrap));
        }
        let key = rustls::pki_types::PrivateKeyDer::from_pem_file(dir.join("server.key")).unwrap();
        let config = Arc::new(
            rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(chain, key)
                .unwrap(),
        );
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut tcp, _)) = listener.accept() {
                let mut connection = rustls::ServerConnection::new(config).unwrap();
                tcp.set_read_timeout(Some(Duration::from_secs(5))).ok();
                while connection.is_handshaking() {
                    if connection.complete_io(&mut tcp).is_err() {
                        return;
                    }
                }
                // Nothing may come from the client after the handshake but its close.
                let mut stream = rustls::Stream::new(&mut connection, &mut tcp);
                let mut buffer = [0u8; 64];
                let got = stream.read(&mut buffer).unwrap_or(0);
                assert_eq!(got, 0, "the client sent data");
            }
        });
        port
    }

    #[test]
    fn the_runtimes_certificate_and_its_ca_are_shown_without_trusting_them() {
        let dir = tempfile::tempdir().unwrap();
        let port = server(dir.path(), true);
        let chain = fetch(&format!("tls://127.0.0.1:{port}")).unwrap();
        assert_eq!(chain.certificates.len(), 2);
        let leaf = &chain.certificates[0];
        assert_eq!(leaf.subject, "127.0.0.1");
        assert!(!leaf.ca);
        assert_eq!(leaf.issuer, "Procerion runtime CA 127.0.0.1");
        let ca = chain.authority().expect("the CA came along");
        assert_eq!(ca.subject, "Procerion runtime CA 127.0.0.1");
        assert!(ca.not_after > ca.not_before);
        // The CA to trust is exactly the runtime's ca.pem.
        let file = std::fs::read_to_string(dir.path().join("ca.pem")).unwrap();
        let der = |pem: &str| CertificateDer::from_pem_slice(pem.as_bytes()).unwrap().to_vec();
        assert_eq!(der(&ca.pem), der(&file));
        assert_eq!(ca.sha256.len(), 32 * 3 - 1);
    }

    #[test]
    fn an_older_runtime_without_its_ca_shows_only_its_own_certificate() {
        let dir = tempfile::tempdir().unwrap();
        let port = server(dir.path(), false);
        let chain = fetch(&format!("tls://127.0.0.1:{port}")).unwrap();
        assert_eq!(chain.certificates.len(), 1);
        assert!(chain.authority().is_none());
        assert!(fetch("tcp://127.0.0.1:1").is_err(), "only TLS has a certificate");
    }
}
