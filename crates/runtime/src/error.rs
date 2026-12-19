//! Plugin API v1.4 errors. A JSON-RPC error may carry `data.kind` so hosts can react
//! without parsing messages. Kinds are optional: a missing or unknown kind is
//! unclassified, and hosts treat it as the most cautious case.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// JSON-RPC error code for plugin errors.
pub const PLUGIN_ERROR_CODE: i64 = -32000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The method or feature is not offered by this plugin or runtime.
    Unsupported,
    /// The params are malformed or invalid; repeating the same call fails again.
    InvalidRequest,
    /// No runtime session; the host must connect first.
    NotConnected,
    /// The runtime rejected the credentials, or the session expired.
    Authentication,
    /// The runtime could not be reached or did not answer in time.
    Unavailable,
    /// Another operation of the same kind is running.
    Busy,
    /// The runtime's state does not allow the call, for example it must be stopped.
    InvalidState,
    /// The runtime runs another program than the call refers to.
    IdentityMismatch,
    /// The artifact differs from the one that was built or planned.
    ArtifactMismatch,
    /// The operation was carried out and failed, for example the program did not compile.
    Failed,
    /// The login's role does not allow the call (v1.38). The session goes on.
    Forbidden,
    /// Set by the host when the plugin process did not answer or ended. Plugins never
    /// send it.
    Lost,
}

impl ErrorKind {
    /// The kinds a plugin may send.
    pub const WIRE: [Self; 11] = [
        Self::Unsupported,
        Self::InvalidRequest,
        Self::NotConnected,
        Self::Authentication,
        Self::Unavailable,
        Self::Busy,
        Self::InvalidState,
        Self::IdentityMismatch,
        Self::ArtifactMismatch,
        Self::Failed,
        Self::Forbidden,
    ];

    /// Whether the plugin's runtime session can be assumed gone after this error.
    /// Unclassified errors count as lost.
    pub fn ends_session(kind: Option<Self>) -> bool {
        !matches!(
            kind,
            Some(
                Self::Unsupported
                    | Self::InvalidRequest
                    | Self::Busy
                    | Self::InvalidState
                    | Self::IdentityMismatch
                    | Self::ArtifactMismatch
                    | Self::Failed
                    | Self::Forbidden
            )
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    pub kind: Option<ErrorKind>,
    pub message: String,
}

impl RpcError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind: Some(kind),
            message: message.into(),
        }
    }

    /// See [`ErrorKind::ends_session`].
    pub fn ends_session(&self) -> bool {
        ErrorKind::ends_session(self.kind)
    }

    /// The same error with another message.
    pub fn map_message(self, f: impl FnOnce(String) -> String) -> Self {
        Self {
            kind: self.kind,
            message: f(self.message),
        }
    }

    /// The `error` member of a JSON-RPC response.
    pub fn to_json(&self) -> Value {
        match self.kind.filter(|kind| *kind != ErrorKind::Lost) {
            Some(kind) => {
                json!({"code": PLUGIN_ERROR_CODE, "message": self.message, "data": {"kind": kind}})
            }
            None => json!({"code": PLUGIN_ERROR_CODE, "message": self.message}),
        }
    }

    /// Reads the `error` member of a JSON-RPC response. Unknown kinds, and `lost` sent
    /// by a plugin, become unclassified.
    pub fn from_json(error: &Value) -> Self {
        let kind = error
            .pointer("/data/kind")
            .and_then(|kind| serde_json::from_value(kind.clone()).ok())
            .filter(|kind| *kind != ErrorKind::Lost);
        Self {
            kind,
            message: error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or(procerion_i18n::tr("The adapter reported an error without a message"))
                .to_owned(),
        }
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RpcError {}

impl From<String> for RpcError {
    fn from(message: String) -> Self {
        Self {
            kind: None,
            message,
        }
    }
}

impl From<&str> for RpcError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl From<RpcError> for String {
    fn from(error: RpcError) -> Self {
        error.message
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_travel_in_data_and_unknown_or_host_only_kinds_are_unclassified() {
        let busy = RpcError::new(ErrorKind::Busy, procerion_i18n::tr("A build is already running"));
        let json = busy.to_json();
        assert_eq!(json["data"]["kind"], "busy");
        assert_eq!(RpcError::from_json(&json), busy);
        assert!(!busy.ends_session());
        for unknown in [
            json!({"code": -32000, "message": "x", "data": {"kind": "quota"}}),
            json!({"code": -32000, "message": "x", "data": {"kind": "lost"}}),
            json!({"code": -32000, "message": "x"}),
        ] {
            let error = RpcError::from_json(&unknown);
            assert_eq!(error.kind, None);
            assert!(error.ends_session(), "unclassified is treated as lost");
        }
        assert!(RpcError::new(ErrorKind::Lost, "gone")
            .to_json()
            .get("data")
            .is_none());
        assert!(RpcError::new(ErrorKind::Authentication, "x").ends_session());
        assert!(!RpcError::new(ErrorKind::Forbidden, "x").ends_session());
    }
}
