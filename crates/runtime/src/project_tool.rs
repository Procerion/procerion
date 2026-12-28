// SPDX-License-Identifier: MIT OR Apache-2.0
//! A project tool's data (Studio 0.999.321): a tool of a package with `scope = "project"`
//! (`[[tools]]` in package.toml) keeps its own data in the project file, for example the
//! machine and the G-code program of the CNC tool. Studio and the tool exchange it through
//! files in a folder Studio makes, given to the tool as `{data}`:
//!
//! - [`DATA_FILE`] ([`ToolData`]), written by Studio before the tool starts: the stored data,
//!   `null` the first time.
//! - [`RESULT_FILE`] ([`ToolResult`]), written by the tool whenever its data changes; Studio
//!   reads it when it changes and keeps the data in the project.
//! - [`BUILD_FILE`] ([`BuildSymbols`]), written by Studio when the project has a build: the
//!   program's id and the readable variables, for tools that bind to the program.
//!
//! The tool closes when the folder is gone (Studio closed the project). The data is the
//! tool's own: Studio never reads it, and it must be a JSON object that a TOML file can hold
//! (no `null` inside it).

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use crate::extension_setup::{read, write};

pub const FORMAT: u32 = 1;
pub const DATA_FILE: &str = "data.json";
pub const RESULT_FILE: &str = "result.json";
pub const BUILD_FILE: &str = "build.json";
/// The most a tool's data may be, as JSON.
pub const MAX_DATA_BYTES: usize = 4 * 1024 * 1024;

/// What Studio gives the tool when it starts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolData {
    pub format: u32,
    /// `<package>/<tool>`.
    pub tool: String,
    /// The project's name, for the tool's title.
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub language: String,
    /// The stored data, `null` before the tool has written any.
    #[serde(default)]
    pub data: Value,
}

/// What the tool gives back.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolResult {
    pub format: u32,
    pub data: Value,
    /// One line for the project tree, for example "Lathe · 42 lines".
    #[serde(default)]
    pub summary: String,
}

impl ToolResult {
    /// Whether Studio can keep the data: an object, no `null` inside, not too big.
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!("Unknown format {} of the tool's data", self.format));
        }
        if !self.data.is_object() {
            return Err("The tool's data must be a JSON object".into());
        }
        if holds_null(&self.data) {
            return Err("The tool's data cannot hold null values".into());
        }
        let size = serde_json::to_vec(&self.data).map(|b| b.len()).unwrap_or(usize::MAX);
        if size > MAX_DATA_BYTES {
            return Err("The tool's data is larger than 4 MiB".into());
        }
        if self.summary.chars().count() > 200 || self.summary.contains(['\n', '\r']) {
            return Err("The summary must be one line of at most 200 characters".into());
        }
        Ok(())
    }
}

fn holds_null(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::Array(items) => items.iter().any(holds_null),
        Value::Object(fields) => fields.values().any(holds_null),
        _ => false,
    }
}

/// The project's last build, for tools that bind to the program's variables.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BuildSymbols {
    pub format: u32,
    /// The device the build is for.
    #[serde(default)]
    pub device: String,
    /// The program's id (the build's MD5, as the runtime reports it).
    pub program: String,
    /// The variables as the build lists them (OpenPLC debug-map entries with path and type).
    pub variables: Vec<Value>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_object_without_null_values_is_kept() {
        let result = |data: Value| ToolResult { format: FORMAT, data, summary: "Lathe".into() };
        assert!(result(serde_json::json!({"name": "Lathe", "axes": [1, 2]})).check().is_ok());
        assert!(result(serde_json::json!([1])).check().is_err());
        assert!(result(serde_json::json!({"name": null})).check().is_err());
        assert!(result(serde_json::json!({"axes": [{"travel": null}]})).check().is_err());
        let mut long = result(serde_json::json!({}));
        long.summary = "a\nb".into();
        assert!(long.check().is_err());
    }

    #[test]
    fn the_files_go_whole_through_the_folder() {
        let dir = std::env::temp_dir().join(format!("procerion-project-tool-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = ToolData { format: FORMAT, tool: "org.example/tool".into(), data: Value::Null, ..Default::default() };
        write(&dir.join(DATA_FILE), &data).unwrap();
        assert_eq!(read::<ToolData>(&dir.join(DATA_FILE)).unwrap(), data);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
