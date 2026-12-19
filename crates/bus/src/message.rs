//! Messages between processes: events that must not be lost, such as acknowledging an alarm
//! or starting a CNC job. Each request gets exactly one reply.
//!
//! This module locks the format (`docs/bus/v1/bus.schema.json`). The transport, bounded queues
//! over a local socket, comes later.
use crate::layout::valid_owner;
use serde::{Deserialize, Serialize};

/// Largest message as JSON.
pub const MAX_MESSAGE_BYTES: usize = 64 * 1024;
/// Largest message id, so ids survive JSON parsers that use doubles.
pub const MAX_ID: u64 = (1 << 53) - 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Message {
    Request(Request),
    Reply(Reply),
}

/// Asks the receiver to do something.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    /// Unique per sender.
    pub id: u64,
    pub from: String,
    pub to: String,
    /// What to do, for example `alarm.acknowledge`. Defined by the receiving process.
    pub kind: String,
    pub body: serde_json::Map<String, serde_json::Value>,
}

/// The receiver's answer to one request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub id: u64,
    pub from: String,
    pub to: String,
    /// The request's id.
    pub correlation: u64,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Accepted,
    Rejected,
}

/// A process that can send or receive messages: a group owner, the visu gateway or the
/// supervisor.
pub fn valid_endpoint(name: &str) -> bool {
    valid_owner(name) || name == "gateway" || name == "supervisor"
}

/// Lower-case words separated by dots, at most four levels and 64 characters.
pub fn valid_kind(kind: &str) -> bool {
    kind.len() <= 64
        && kind.split('.').count() <= 4
        && kind.split('.').all(|word| {
            let mut bytes = word.bytes();
            bytes.next().is_some_and(|b| b.is_ascii_lowercase())
                && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

fn endpoints(id: u64, from: &str, to: &str) -> Result<(), String> {
    if id > MAX_ID {
        return Err(format!("message id {id} is larger than {MAX_ID}"));
    }
    for endpoint in [from, to] {
        if !valid_endpoint(endpoint) {
            return Err(format!("«{endpoint}» is not a bus endpoint"));
        }
    }
    if from == to {
        return Err("a process cannot message itself".into());
    }
    Ok(())
}

impl Message {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Request(request) => {
                endpoints(request.id, &request.from, &request.to)?;
                if !valid_kind(&request.kind) {
                    return Err(format!("«{}» is not a message kind", request.kind));
                }
            }
            Self::Reply(reply) => {
                endpoints(reply.id, &reply.from, &reply.to)?;
                if reply.correlation > MAX_ID {
                    return Err("correlation is not a message id".into());
                }
                if reply
                    .reason
                    .as_ref()
                    .is_some_and(|reason| reason.len() > 1024)
                {
                    return Err("reason is longer than 1024 bytes".into());
                }
            }
        }
        Ok(())
    }

    /// Parses and validates one message, refusing anything over [`MAX_MESSAGE_BYTES`].
    pub fn parse(json: &[u8]) -> Result<Self, String> {
        if json.len() > MAX_MESSAGE_BYTES {
            return Err(format!("message is larger than {MAX_MESSAGE_BYTES} bytes"));
        }
        let message: Self = serde_json::from_slice(json).map_err(|e| e.to_string())?;
        message.validate()?;
        Ok(message)
    }

    pub fn to_json(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let json = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if json.len() > MAX_MESSAGE_BYTES {
            return Err(format!("message is larger than {MAX_MESSAGE_BYTES} bytes"));
        }
        Ok(json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_replies_round_trip() {
        let request = Message::Request(Request {
            id: 7,
            from: "gateway".into(),
            to: "runtime".into(),
            kind: "alarm.acknowledge".into(),
            body: serde_json::json!({"hmi": "sone-2"})
                .as_object()
                .unwrap()
                .clone(),
        });
        assert_eq!(
            Message::parse(&request.to_json().unwrap()).unwrap(),
            request
        );
        let reply = Message::Reply(Reply {
            id: 1,
            from: "runtime".into(),
            to: "gateway".into(),
            correlation: 7,
            status: Status::Rejected,
            reason: Some("no such alarm".into()),
        });
        assert_eq!(Message::parse(&reply.to_json().unwrap()).unwrap(), reply);
    }

    #[test]
    fn bad_endpoints_kinds_and_sizes_are_refused() {
        assert!(valid_kind("motion.job.start"));
        assert!(!valid_kind("Motion.job"));
        assert!(!valid_kind("a.b.c.d.e"));
        assert!(!valid_kind("alarm."));
        assert!(valid_endpoint("supervisor"));
        assert!(!valid_endpoint("studio"));
        let huge = format!(
            r#"{{"type":"request","id":1,"from":"gateway","to":"runtime","kind":"x","body":{{"pad":"{}"}}}}"#,
            "a".repeat(MAX_MESSAGE_BYTES)
        );
        assert!(Message::parse(huge.as_bytes()).is_err());
        let to_self =
            br#"{"type":"request","id":1,"from":"runtime","to":"runtime","kind":"x","body":{}}"#;
        assert!(Message::parse(to_self).is_err());
    }
}
