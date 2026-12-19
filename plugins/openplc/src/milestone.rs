//! Limited lab upload, and variable reads and forces over the Socket.IO debug client.
use super::*;
use plc_runtime_client::TestValues;
use sha2::{Digest, Sha256};

impl Session {
    /// Program upload is limited to a real OpenPLC v4.3.1 on this computer for now.
    pub(crate) fn deploy_allowed(&self) -> bool {
        let host = self.base.host_str().unwrap_or("");
        !self.test_server
            && self.version == "v4.3.1"
            && (host == "localhost"
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback()))
    }
    pub(crate) fn upload(&mut self, path: &str, expected_hash: &str) -> Result<Value, RpcError> {
        self.require_login()?;
        if !self.deploy_allowed() {
            return Err(RpcError::new(ErrorKind::Unsupported, procerion_i18n::tr(DEPLOY_LIMIT)));
        }
        if !matches!(self.status()?.state, RunState::Empty | RunState::Stopped) {
            return Err(RpcError::new(
                ErrorKind::InvalidState,
                procerion_i18n::tr("The runtime must be empty or stopped before the program is uploaded"),
            ));
        }
        let bytes = read_package(path, expected_hash)?;
        let part = reqwest::blocking::multipart::Part::bytes(bytes)
            .file_name("program.zip")
            .mime_str("application/zip")
            .map_err(|_| procerion_i18n::tr("Invalid file type"))?;
        let response = self.client.post(self.base.join("upload-file").map_err(|_| procerion_i18n::tr("Invalid URL"))?).bearer_auth(self.token.as_ref().unwrap()).multipart(reqwest::blocking::multipart::Form::new().part("file", part)).send().map_err(|_| procerion_i18n::tr("The upload failed or took too long. Check the build status; do not upload again automatically."))?;
        let value = decode_http(response)?;
        if value.get("UploadFileFail").and_then(Value::as_str) != Some("") {
            return Err(RpcError::new(
                ErrorKind::Failed,
                procerion_i18n::format("The runtime rejected the program package: {}", &[&(value.get("UploadFileFail").unwrap_or(&Value::Null)).to_string()]),
            ));
        }
        Ok(value)
    }
    pub fn read_test(&mut self, md5: &str) -> Result<TestValues, RpcError> {
        parse_values(&self.read_variables(md5, &[(0, 0), (0, 1), (0, 2)])?)
    }
    pub fn read_variables(
        &mut self,
        md5: &str,
        variables: &[(u8, u16)],
    ) -> Result<Vec<u8>, RpcError> {
        self.require_login()?;
        if variables.is_empty() || variables.len() > 64 {
            return Err(RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::tr("Choose between 1 and 64 variables"),
            ));
        }
        self.debug_command(md5, |socket| socket.read_variables(md5, variables))
    }
    /// Forces a variable to `value`, or releases it when `value` is `None`.
    pub fn force_variable(
        &mut self,
        md5: &str,
        address: (u8, u16),
        value: Option<&[u8]>,
    ) -> Result<(), RpcError> {
        self.require_login()?;
        self.debug_command(md5, |socket| socket.force(md5, address, value))
    }
    /// Runs `command` on the debug socket, reconnecting once when an idle socket was
    /// dropped. Reads, forces and releases are idempotent, so the retry is safe.
    fn debug_command<T>(
        &mut self,
        md5: &str,
        mut command: impl FnMut(
            &mut super::debug_socket::DebugSocket,
        ) -> Result<T, super::debug_socket::DebugError>,
    ) -> Result<T, RpcError> {
        if md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::tr("Invalid program identity"),
            ));
        }
        for attempt in 0..2 {
            let mut socket = match self.debug.take() {
                Some(socket) if !socket.expired() => socket,
                _ => super::debug_socket::DebugSocket::connect(
                    &self.base,
                    self.token.as_deref().unwrap(),
                    self.debug_ca.as_deref(),
                )
                .map_err(|error| {
                    debug_error(error).map_message(|m| format!("Debug WebSocket connection: {m}"))
                })?,
            };
            match command(&mut socket) {
                Ok(result) => {
                    self.debug = Some(socket);
                    return Ok(result);
                }
                Err(super::debug_socket::DebugError::Transport) if attempt == 0 => continue,
                Err(error) => return Err(debug_error(error)),
            }
        }
        Err(RpcError::new(
            ErrorKind::Unavailable,
            "Debug WebSocket disconnected",
        ))
    }
}
fn debug_error(error: super::debug_socket::DebugError) -> RpcError {
    use super::debug_socket::DebugError;
    let kind = match error {
        DebugError::Transport => Some(ErrorKind::Unavailable),
        DebugError::Rejected => Some(ErrorKind::Authentication),
        DebugError::Identity => Some(ErrorKind::IdentityMismatch),
        DebugError::Refused(super::debug_socket::STATUS_OUT_OF_BOUNDS) => {
            Some(ErrorKind::InvalidRequest)
        }
        DebugError::Refused(super::debug_socket::STATUS_OUT_OF_MEMORY) => Some(ErrorKind::Busy),
        DebugError::Refused(super::debug_socket::STATUS_NOT_LOADED) => {
            Some(ErrorKind::InvalidState)
        }
        DebugError::Refused(_) => Some(ErrorKind::Failed),
        DebugError::Protocol => None,
    };
    RpcError {
        kind,
        message: error.to_string(),
    }
}
pub(crate) const DEPLOY_LIMIT: &str =
    "Uploading is limited to a real OpenPLC v4.3.1 on localhost for now";

/// Reads a bounded program package and checks that it is the build the host prepared.
pub(crate) fn read_package(path: &str, expected_hash: &str) -> Result<Vec<u8>, RpcError> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| procerion_i18n::tr("Cannot open the program package"))?
        .take(10 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| procerion_i18n::tr("Cannot read the program package"))?;
    if bytes.len() > 10 * 1024 * 1024 || !bytes.starts_with(b"PK\x03\x04") {
        return Err(procerion_i18n::tr("The program package is not a valid, bounded ZIP file").into());
    }
    if format!("{:x}", Sha256::digest(&bytes)) != expected_hash {
        return Err(RpcError::new(
            ErrorKind::ArtifactMismatch,
            procerion_i18n::tr("The program package has changed since the build; SHA-256 does not match"),
        ));
    }
    Ok(bytes)
}
fn decode_http(response: reqwest::blocking::Response) -> Result<Value, RpcError> {
    if !response.status().is_success() {
        return Err(procerion_i18n::format("The runtime answered HTTP {}", &[&(response.status().as_u16()).to_string()]).into());
    }
    let mut bytes = Vec::new();
    response
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| procerion_i18n::tr("Could not read the answer"))?;
    if bytes.len() > 65536 {
        return Err(procerion_i18n::tr("The answer is too large").into());
    }
    serde_json::from_slice(&bytes).map_err(|_| procerion_i18n::tr("Invalid JSON answer").into())
}
fn parse_values(bytes: &[u8]) -> Result<TestValues, RpcError> {
    if bytes.len() != 17 || bytes[0..2] != [0x44, 0x7e] || bytes[8..10] != [0, 7] || bytes[16] > 1 {
        return Err(procerion_i18n::tr("The debug data has the wrong status, size or data type").into());
    }
    Ok(TestValues {
        scan: u32::from_be_bytes(bytes[4..8].try_into().unwrap()),
        expected: u16::from_le_bytes(bytes[10..12].try_into().unwrap()),
        counter: u32::from_le_bytes(bytes[12..16].try_into().unwrap()),
        pulse: bytes[16] == 1,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn values_require_complete_successful_typed_response() {
        let bytes = [0x44, 0x7e, 0, 2, 0, 0, 0, 9, 0, 7, 0xd2, 4, 7, 0, 0, 0, 1];
        let values = parse_values(&bytes).unwrap();
        assert_eq!(values.expected, 1234);
        assert_eq!(values.counter, 7);
        assert_eq!(values.scan, 9);
        assert!(values.pulse);
        assert!(parse_values(&bytes[..16]).is_err());
        let mut bad = bytes;
        bad[1] = 0x83;
        assert!(parse_values(&bad).is_err());
    }
}
