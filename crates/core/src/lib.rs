use serde::Deserialize;
use std::{fs, path::Path};

pub const API_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    Implemented,
    Planned,
    Unknown,
    Unsupported,
}

#[derive(Debug, Clone)]
pub struct Capabilities {
    pub id: &'static str,
    pub online_read: Support,
    pub deploy: Support,
    pub debug: Support,
    pub replace_runtime: Support,
}

pub fn targets() -> Vec<Capabilities> {
    use Support::*;
    vec![
        Capabilities {
            id: "simulator",
            online_read: Implemented,
            deploy: Unsupported,
            debug: Unsupported,
            replace_runtime: Unsupported,
        },
        Capabilities {
            id: "saia.pcd",
            online_read: Planned,
            deploy: Unknown,
            debug: Unknown,
            replace_runtime: Unknown,
        },
        Capabilities {
            id: "wago.pfc200",
            online_read: Planned,
            deploy: Unknown,
            debug: Unknown,
            replace_runtime: Unknown,
        },
    ]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub schema_version: u32,
    pub name: String,
    pub target: Option<String>,
    pub cycle_ms: Option<u64>,
    pub sources: Vec<String>,
}

impl Project {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
        let p: Self = toml::from_str(&text).map_err(|e| e.to_string())?;
        if !matches!(p.schema_version, 1 | 2) {
            return Err("Ukjent prosjektversjon".into());
        }
        if p.name.trim().is_empty() || p.sources.is_empty() {
            return Err("Navn og kilder er påkrevd".into());
        }
        if p.schema_version == 1 && (p.target.is_none() || p.cycle_ms.is_none()) {
            return Err("Prosjektversjon 1 krever target og cycle_ms".into());
        }
        if p.cycle_ms == Some(0) {
            return Err("Syklustid må være positiv".into());
        }
        if let Some(target) = &p.target {
            if target.is_empty()
                || !target
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            {
                return Err("Ugyldig target-ID".into());
            }
        }
        // Project loading never requires an installed runtime. Resolve packages at build/deploy.
        let root = path
            .parent()
            .unwrap_or(Path::new("."))
            .canonicalize()
            .map_err(|e| e.to_string())?;
        for source in &p.sources {
            if Path::new(source).is_absolute() {
                return Err("Kilder må ha relative stier".into());
            }
            let file = root
                .join(source)
                .canonicalize()
                .map_err(|e| e.to_string())?;
            if !file.starts_with(&root) || !file.is_file() {
                return Err("Kilden må være en fil innenfor prosjektet".into());
            }
        }
        Ok(p)
    }
}

#[derive(Debug, PartialEq)]
pub enum AdapterError {
    Unsupported,
    InvalidArtifact,
    Disconnected,
}

pub struct Identity {
    pub model: String,
    pub firmware: String,
}
pub struct Artifact {
    pub target: String,
    pub bytes: Vec<u8>,
    pub source_hash: String,
}

// These are internal Rust interfaces, never a dynamic library ABI.
pub trait DeviceDriver {
    fn identity(&mut self) -> Result<Identity, AdapterError>;
    fn read(&mut self, symbols: &[String]) -> Result<Vec<(String, f64)>, AdapterError>;
}
pub trait CompilerAdapter {
    fn compile(&self, project: &Project) -> Result<Artifact, AdapterError>;
}
pub trait RuntimeAdapter {
    fn capabilities(&self) -> Capabilities;
    fn deploy(&mut self, _artifact: &Artifact) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
    fn stop(&mut self) -> Result<(), AdapterError> {
        Err(AdapterError::Unsupported)
    }
}

#[derive(Default)]
pub struct Simulator {
    pub tick: u64,
    pub output: bool,
}
impl Simulator {
    // A deterministic fixture, not an IEC 61131-3 interpreter.
    pub fn scan(&mut self) {
        self.tick += 1;
        self.output = self.tick & 1 == 1;
    }
}
impl DeviceDriver for Simulator {
    fn identity(&mut self) -> Result<Identity, AdapterError> {
        Ok(Identity {
            model: "Fixture simulator".into(),
            firmware: "0.1".into(),
        })
    }
    fn read(&mut self, symbols: &[String]) -> Result<Vec<(String, f64)>, AdapterError> {
        symbols
            .iter()
            .map(|s| match s.as_str() {
                "tick" => Ok((s.clone(), self.tick as f64)),
                "output" => Ok((s.clone(), if self.output { 1.0 } else { 0.0 })),
                _ => Err(AdapterError::Unsupported),
            })
            .collect()
    }
}
impl RuntimeAdapter for Simulator {
    fn capabilities(&self) -> Capabilities {
        targets().remove(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simulator_is_repeatable_and_never_deploys() {
        let mut a = Simulator::default();
        for expected in [true, false, true, false] {
            a.scan();
            assert_eq!(a.output, expected);
        }
        assert_eq!(a.read(&["missing".into()]), Err(AdapterError::Unsupported));
        assert_eq!(
            a.deploy(&Artifact {
                target: "simulator".into(),
                bytes: vec![],
                source_hash: "".into()
            }),
            Err(AdapterError::Unsupported)
        );
    }
    #[test]
    fn hardware_support_is_not_claimed() {
        for c in targets().into_iter().skip(1) {
            assert_ne!(c.deploy, Support::Implemented);
            assert_ne!(c.replace_runtime, Support::Implemented);
        }
    }
}
