//! The project file that went with a program (v1.48): Studio puts a gzip copy of the project in
//! the package ([`FILE`]), the runtime keeps it with the program, and `runtime.project.get`
//! gives it back in pieces, so Studio can compare the project on the PLC with its own.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The copy's name in the package and in the program's folder.
pub const FILE: &str = "project.procerion.gz";
pub const GET_METHOD: &str = "runtime.project.get";
/// Largest copy (compressed), as the project file itself (`visu_project::MAX_PROJECT_BYTES`).
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Largest piece per answer, before base64: an answer stays below the frame limit of 1 MiB.
pub const MAX_CHUNK: u32 = 512 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectRequest {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: u64,
    /// 0 = [`MAX_CHUNK`] (512 KiB).
    #[serde(default)]
    pub max: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectChunk {
    /// The running program's build id (the md5 of the build).
    pub program: String,
    /// False when the program came without a copy (an older Studio, or no program).
    pub available: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub size: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sha256: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: u64,
    /// The bytes from `offset`, base64.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub data: String,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// The whole copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProjectCopy {
    pub program: String,
    /// Gzip bytes of the project file; None when the program has no copy.
    pub bytes: Option<Vec<u8>>,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Asks for the pieces with `call` until the copy is whole and checks it.
pub(crate) fn fetch(
    mut call: impl FnMut(serde_json::Value) -> Result<serde_json::Value, crate::RpcError>,
    mut progress: impl FnMut(u64, u64),
) -> Result<ProjectCopy, crate::RpcError> {
    use base64::Engine;
    let broken = |text: String| crate::RpcError::from(text);
    let mut bytes = Vec::new();
    let mut first: Option<ProjectChunk> = None;
    loop {
        let request = ProjectRequest {
            offset: bytes.len() as u64,
            max: MAX_CHUNK,
        };
        let answer = call(serde_json::to_value(&request).expect("request"))?;
        let chunk: ProjectChunk = serde_json::from_value(answer)
            .map_err(|error| broken(format!("Invalid project copy: {error}")))?;
        if !chunk.available {
            return Ok(ProjectCopy {
                program: chunk.program,
                bytes: None,
            });
        }
        if chunk.size > MAX_BYTES {
            return Err(broken(
                procerion_i18n::tr("The project copy on the PLC is too large").into(),
            ));
        }
        if let Some(head) = &first {
            if head.program != chunk.program
                || head.size != chunk.size
                || head.sha256 != chunk.sha256
            {
                return Err(broken(
                    procerion_i18n::tr(
                        "The program on the PLC changed while its project copy was read",
                    )
                    .into(),
                ));
            }
        }
        if chunk.offset != bytes.len() as u64 {
            return Err(broken(format!(
                "Invalid project copy: piece at {} instead of {}",
                chunk.offset,
                bytes.len()
            )));
        }
        let piece = base64::engine::general_purpose::STANDARD
            .decode(&chunk.data)
            .map_err(|error| broken(format!("Invalid project copy: {error}")))?;
        if piece.is_empty() && (bytes.len() as u64) < chunk.size {
            return Err(broken(
                "Invalid project copy: an empty piece before the end".into(),
            ));
        }
        bytes.extend_from_slice(&piece);
        if bytes.len() as u64 > chunk.size {
            return Err(broken(
                "Invalid project copy: more bytes than its size".into(),
            ));
        }
        progress(bytes.len() as u64, chunk.size);
        let done = bytes.len() as u64 == chunk.size;
        let head = first.get_or_insert(chunk);
        if done {
            if sha256_hex(&bytes) != head.sha256 {
                return Err(broken(
                    procerion_i18n::tr("The project copy from the PLC is damaged (SHA-256)").into(),
                ));
            }
            return Ok(ProjectCopy {
                program: head.program.clone(),
                bytes: Some(bytes),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn serve(
        copy: Vec<u8>,
        program: &str,
    ) -> impl FnMut(serde_json::Value) -> Result<serde_json::Value, crate::RpcError> {
        let program = program.to_owned();
        move |params| {
            let request: ProjectRequest = serde_json::from_value(params).unwrap();
            let start = (request.offset as usize).min(copy.len());
            let end = (start + 3).min(copy.len());
            Ok(serde_json::to_value(ProjectChunk {
                program: program.clone(),
                available: true,
                size: copy.len() as u64,
                sha256: sha256_hex(&copy),
                offset: start as u64,
                data: base64::engine::general_purpose::STANDARD.encode(&copy[start..end]),
            })
            .unwrap())
        }
    }

    #[test]
    fn the_copy_comes_whole_in_pieces_and_is_checked() {
        let copy = b"a project, gzip in real life".to_vec();
        let mut steps = 0;
        let got = fetch(serve(copy.clone(), "abc"), |_, _| steps += 1).unwrap();
        assert_eq!(
            got,
            ProjectCopy {
                program: "abc".into(),
                bytes: Some(copy.clone())
            }
        );
        assert_eq!(steps, copy.len().div_ceil(3));
        // A damaged piece is found.
        let mut inner = serve(copy, "abc");
        let damaged = move |params| {
            let mut answer = inner(params)?;
            answer["sha256"] = serde_json::json!("00");
            Ok(answer)
        };
        assert!(fetch(damaged, |_, _| {}).is_err());
        // Without a copy.
        let none = |_| Ok(serde_json::json!({"program": "old", "available": false}));
        assert_eq!(
            fetch(none, |_, _| {}).unwrap(),
            ProjectCopy {
                program: "old".into(),
                bytes: None
            }
        );
    }
}
