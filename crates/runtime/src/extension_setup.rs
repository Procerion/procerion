//! The setup of an extension's service, between Studio and the extension's own setup tool
//! (Studio 0.999.294).
//!
//! Studio knows nothing of what a service's configuration means. A service package may bring a
//! setup tool (`[service.setup]` in its `package.toml`): a program with its own window that
//! edits the setup, and that also turns the setup into the service's part of `services.json`
//! when the program is built. Studio and the tool talk through files in a folder of their own,
//! which Studio names in the placeholder `{setup}`:
//!
//! - [`REQUEST_FILE`] (`setup.json`, written by Studio): the extension, the device, the language
//!   and the setup saved in the project ([`SetupRequest`]).
//! - [`VARIABLES_FILE`] (`variables.json`, written by Studio, again when the program changes):
//!   the program instance and the variables the program has, with their types and declaration
//!   comments ([`ProgramVariables`]).
//! - [`RESULT_FILE`] (`result.json`, written by the tool, replaced whole with a rename): the setup
//!   to keep in the project, a one-line summary, the service's use for `services.json` and what
//!   stops the build ([`SetupResult`]).
//!
//! - [`OFFER_FILE`] (`offer.json`, written by Studio when the user asks for it, Studio 0.999.295):
//!   variables the user chose in Studio (`Show in Home Assistant` on a variable), for the tool
//!   to add to the setup or to show where they are ([`Offer`]). Each offer has a higher
//!   `seq` than the one before; the tool takes each once, also when it starts with one there.
//!
//! The window mode writes the result each time the setup changes; Studio takes it into the
//! project. In the build mode (`build_arguments`) the tool writes the result once without a
//! window and ends. Passwords never go through these files: the setup names the PLC's secrets.
use crate::extensions::ServiceUse;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FORMAT: u32 = 1;
pub const REQUEST_FILE: &str = "setup.json";
pub const VARIABLES_FILE: &str = "variables.json";
pub const RESULT_FILE: &str = "result.json";
pub const OFFER_FILE: &str = "offer.json";
/// The most variables one offer brings.
pub const MAX_OFFERED: usize = 64;
/// The largest setup Studio keeps in a project.
pub const MAX_SETUP_BYTES: usize = 1024 * 1024;
/// The most variables Studio lists.
pub const MAX_VARIABLES: usize = 20_000;

fn format_one() -> u32 {
    FORMAT
}

/// What Studio gives the tool.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetupRequest {
    #[serde(default = "format_one")]
    pub format: u32,
    /// The extension's id.
    pub extension: String,
    /// The PLC's name in the project.
    #[serde(default)]
    pub device: String,
    /// Studio's language (`nb`, `en` …).
    #[serde(default)]
    pub language: String,
    /// The setup the project holds; null for a new one.
    #[serde(default)]
    pub setup: serde_json::Value,
}

/// One of the program's variables.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Variable {
    /// As the setup names it: without a dot the program instance's own, else the full path.
    pub path: String,
    /// The IEC type (`REAL`, `BOOL`, `STRING[80]` …).
    #[serde(rename = "type")]
    pub kind: String,
    /// The declaration's comment, when it has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// The program's variables.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgramVariables {
    #[serde(default = "format_one")]
    pub format: u32,
    /// The program instance a path without a dot belongs to (`MainInstance` …).
    #[serde(default)]
    pub instance: String,
    /// True when the list comes from a build of the program as it is; false when Studio read
    /// the declarations before a build.
    #[serde(default)]
    pub built: bool,
    #[serde(default)]
    pub variables: Vec<Variable>,
}

impl ProgramVariables {
    /// The full path of a path as the setup names it.
    pub fn full_path(&self, path: &str) -> String {
        full_path(&self.instance, path)
    }
}

/// A path without a dot is the instance's own.
pub fn full_path(instance: &str, path: &str) -> String {
    let path = path.trim();
    if path.is_empty() || path.contains('.') || instance.trim().is_empty() {
        path.to_owned()
    } else {
        format!("{}.{path}", instance.trim())
    }
}

/// Variables the user chose in Studio for the setup.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    #[serde(default = "format_one")]
    pub format: u32,
    /// Grows with each offer to the same folder.
    pub seq: u64,
    /// As in [`ProgramVariables`]: a path without a dot is the instance's own.
    pub variables: Vec<Variable>,
}

/// What the tool gives back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetupResult {
    #[serde(default = "format_one")]
    pub format: u32,
    /// The setup to keep in the project; null: the setup is removed.
    #[serde(default)]
    pub setup: serde_json::Value,
    /// One line for the project tree (`3 entities` …).
    #[serde(default)]
    pub summary: String,
    /// The service's part of `services.json`; none while the setup has nothing to run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub service: Option<ServiceUse>,
    /// What stops the build, as sentences.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<String>,
    /// What does not stop the build but the user should know.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl SetupResult {
    pub fn check(&self, extension: &str) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "format {} (Studio reads format {FORMAT})",
                self.format
            ));
        }
        if serde_json::to_vec(&self.setup)
            .map(|b| b.len())
            .unwrap_or(usize::MAX)
            > MAX_SETUP_BYTES
        {
            return Err("the setup is larger than 1 MiB".into());
        }
        if let Some(service) = &self.service {
            if service.id != extension {
                return Err(format!(
                    "the service is {:?}, not the extension's {extension:?}",
                    service.id
                ));
            }
            service.check()?;
        }
        Ok(())
    }
}

/// Reads a JSON file of the exchange.
pub fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Result<T, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes a JSON file of the exchange whole: a reader never sees half of it.
pub fn write<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(value).map_err(|e| e.to_string())?;
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, text).map_err(|e| format!("{}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_without_a_dot_is_the_instances_own() {
        assert_eq!(full_path("MainInstance", "Temp"), "MainInstance.Temp");
        assert_eq!(full_path("MainInstance", "GVL.Temp"), "GVL.Temp");
        assert_eq!(full_path("", "Temp"), "Temp");
        assert_eq!(full_path("MainInstance", " "), "");
    }

    #[test]
    fn an_offer_names_its_variables_as_the_setup_does() {
        let offer = Offer {
            format: FORMAT,
            seq: 3,
            variables: vec![Variable {
                path: "Temp".into(),
                kind: "REAL".into(),
                comment: "Stue [°C]".into(),
            }],
        };
        let text = serde_json::to_string(&offer).unwrap();
        assert!(text.contains(r#""type":"REAL""#), "{text}");
        let back: Offer = serde_json::from_str(r#"{"seq": 3, "variables": [{"path": "Temp", "type": "REAL", "comment": "Stue [°C]"}]}"#).unwrap();
        assert_eq!(back, offer);
    }

    #[test]
    fn the_files_go_whole_and_the_result_is_checked() {
        let folder =
            std::env::temp_dir().join(format!("procerion-setup-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let result = SetupResult {
            format: FORMAT,
            setup: serde_json::json!({"a": 1}),
            summary: "1 entity".into(),
            service: Some(ServiceUse {
                id: "org.example.weather".into(),
                version: "0.1.0".into(),
                reads: vec!["Main.T".into()],
                ..ServiceUse::default()
            }),
            problems: Vec::new(),
            notes: Vec::new(),
        };
        let path = folder.join(RESULT_FILE);
        write(&path, &result).unwrap();
        let back: SetupResult = read(&path).unwrap();
        assert_eq!(back, result);
        assert!(back.check("org.example.weather").is_ok());
        assert!(back
            .check("org.example.other")
            .unwrap_err()
            .contains("org.example.weather"));
        assert!(!folder.join("result.json.tmp").exists());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
