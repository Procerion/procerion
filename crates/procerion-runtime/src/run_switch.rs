//! The controller's RUN/STOP switch (runtime v0.16.0). On a WAGO controller the program follows
//! the operating mode switch as it does under CODESYS: STOP stops it after the current scan
//! with the outputs off, RUN starts it again, and a start from Studio or a deploy does not start
//! it while the switch is at STOP.
//!
//! The position is read with WAGO's own config tool `get_run_stop_switch_value` (it prints
//! `run` or `stop`), the same one WAGO's runtime switch in the web-based management uses. No
//! WAGO code is linked; the tool is run as a separate process.
use crate::control::Controller;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// WAGO's config tool for the switch.
pub const WAGO_TOOL: &str = "/etc/config-tools/get_run_stop_switch_value";

/// How often the switch is read.
pub const INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Position {
    Run,
    Stop,
}

/// `run_switch` in `runtime.json`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunSwitchConfig {
    /// WAGO's switch when its config tool is there, otherwise none (default).
    #[default]
    Auto,
    /// WAGO's switch; the runtime does not start without its config tool.
    Wago,
    /// The program does not follow any switch.
    None,
}

/// Something that tells the switch's position.
pub trait Switch: Send {
    fn read(&mut self) -> Result<Position, String>;
}

/// WAGO's switch, through its config tool.
pub struct WagoSwitch {
    tool: PathBuf,
}

impl WagoSwitch {
    pub fn new(tool: &Path) -> Self {
        Self {
            tool: tool.to_owned(),
        }
    }
}

impl Switch for WagoSwitch {
    fn read(&mut self) -> Result<Position, String> {
        let output = std::process::Command::new(&self.tool)
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", self.tool.display()))?;
        parse(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| {
            format!(
                "{} answered {:?} (exit {})",
                self.tool.display(),
                String::from_utf8_lossy(&output.stdout).trim(),
                output.status
            )
        })
    }
}

/// The config tool's answer.
pub fn parse(text: &str) -> Option<Position> {
    match text.trim() {
        "run" => Some(Position::Run),
        "stop" => Some(Position::Stop),
        _ => None,
    }
}

/// The switch `config` asks for; `tool` is WAGO's config tool (normally [`WAGO_TOOL`]).
pub fn open(config: RunSwitchConfig, tool: &Path) -> Result<Option<Box<dyn Switch>>, String> {
    match config {
        RunSwitchConfig::None => Ok(None),
        RunSwitchConfig::Auto if !tool.exists() => Ok(None),
        RunSwitchConfig::Wago if !tool.exists() => Err(format!(
            "run_switch is \"wago\", but {} is missing",
            tool.display()
        )),
        RunSwitchConfig::Auto | RunSwitchConfig::Wago => Ok(Some(Box::new(WagoSwitch::new(tool)))),
    }
}

/// Reads the switch every `interval` in a thread of its own and hands each position to the
/// controller. A failed read is logged once and changes nothing.
pub fn watch(
    controller: Arc<Controller>,
    mut switch: Box<dyn Switch>,
    interval: Duration,
) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("run-switch".into())
        .spawn(move || {
            let mut failing = false;
            loop {
                match switch.read() {
                    Ok(position) => {
                        if failing {
                            eprintln!("run switch: readable again");
                            failing = false;
                        }
                        controller.set_switch(position);
                    }
                    Err(error) if !failing => {
                        eprintln!("run switch: cannot read it, the program keeps its state: {error}");
                        failing = true;
                    }
                    Err(_) => {}
                }
                std::thread::sleep(interval);
            }
        })
        .expect("cannot start the run switch thread")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_config_tools_answers_are_understood() {
        assert_eq!(parse("run"), Some(Position::Run));
        assert_eq!(parse("stop\n"), Some(Position::Stop));
        assert_eq!(parse(""), None);
        assert_eq!(parse("reset"), None);
    }

    #[test]
    fn auto_uses_the_switch_only_where_the_tool_is() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert!(open(RunSwitchConfig::Auto, &missing).unwrap().is_none());
        assert!(open(RunSwitchConfig::None, &missing).unwrap().is_none());
        assert!(open(RunSwitchConfig::Wago, &missing).is_err());
        let present = dir.path().join("tool");
        std::fs::write(&present, "").unwrap();
        assert!(open(RunSwitchConfig::Auto, &present).unwrap().is_some());
        assert!(open(RunSwitchConfig::None, &present).unwrap().is_none());
    }
}
