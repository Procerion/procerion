//! Project tools (Studio 0.999.321): tools of installed packages with `scope = "project"`
//! keep their own data in the project file (`[information.tools."<package>/<tool>"]`), for
//! example the CNC tool of org.procerion.cnc. Studio shows them under Tools in the project
//! tree, starts a tool with an exchange folder (`plc_runtime_client::project_tool`), keeps
//! what the tool writes, and gives it the last build. Studio never reads the data itself.

use crate::Studio;
use plc_catalog::{RuntimePackage, Tool, ToolContext};
use plc_runtime_client::project_tool::{
    self as exchange, BuildSymbols, ToolData, ToolResult, BUILD_FILE, DATA_FILE, RESULT_FILE,
};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// The most tools a project keeps data for.
pub const MAX_TOOLS: usize = 32;
/// How often Studio looks at a tool's folder.
const LOOK: Duration = Duration::from_millis(400);
/// Projects before Studio 0.999.321 kept the CNC setup in `information.motion`; it is the CNC
/// tool's data now.
const CNC_TOOL: &str = "org.procerion.cnc/cnc";

/// `<package>/<tool>`.
pub fn key(package: &RuntimePackage, tool: &Tool) -> String {
    format!("{}/{}", package.id, tool.id)
}

/// The stored data: a limited number of tools, each with a table.
pub fn validate(tools: &BTreeMap<String, toml::Value>) -> Result<(), String> {
    if tools.len() > MAX_TOOLS {
        return Err(format!("A project keeps data for at most {MAX_TOOLS} tools"));
    }
    for (key, value) in tools {
        let valid = key.split_once('/').is_some_and(|(package, tool)| {
            let name = |text: &str| {
                !text.is_empty()
                    && text.len() <= 64
                    && text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            };
            name(package) && name(tool)
        });
        if !valid || !value.is_table() {
            return Err(format!("Invalid data of the project tool {key}"));
        }
    }
    Ok(())
}

/// Moves the CNC setup of an older project to the CNC tool's data. Whether it moved.
pub(crate) fn migrate(information: &mut crate::project_info::Information) -> bool {
    let Some(motion) = information.motion.take() else {
        return false;
    };
    information.tools.entry(CNC_TOOL.to_owned()).or_insert(motion);
    true
}

fn to_json(value: &toml::Value) -> serde_json::Value {
    serde_json::to_value(value).unwrap_or(serde_json::Value::Null)
}

fn to_toml(value: &serde_json::Value) -> Result<toml::Value, String> {
    serde_json::from_value::<toml::Value>(value.clone()).map_err(|e| e.to_string())
}

/// A tool Studio started and listens to.
struct Running {
    key: String,
    folder: PathBuf,
    child: Child,
    seen: Option<SystemTime>,
    looked: Instant,
    /// The build last given to the tool.
    build: String,
}

/// Studio's state for the project tools.
#[derive(Default)]
pub struct Tools {
    running: Vec<Running>,
    /// What each tool said about its data, for the project tree (not saved).
    summaries: BTreeMap<String, String>,
}

impl Drop for Tools {
    fn drop(&mut self) {
        self.close_all();
    }
}

impl Tools {
    /// Closes the open tools: they close themselves when their folder is gone. Called when
    /// another project opens.
    pub fn close_all(&mut self) {
        for running in self.running.drain(..) {
            let _ = std::fs::remove_dir_all(&running.folder);
        }
        self.summaries.clear();
    }
}

fn new_folder(key: &str) -> Result<PathBuf, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join("procerion-project-tools").join(format!(
        "{}-{n}-{}",
        std::process::id(),
        key.replace(['.', '/'], "_")
    ));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder)
}

/// The installed project tools: (key, package, tool).
fn available(catalog: &plc_catalog::RuntimeCatalog) -> Vec<(String, &RuntimePackage, &Tool)> {
    catalog
        .packages
        .iter()
        .flat_map(|package| package.project_tools().map(move |tool| (key(package, tool), package, tool)))
        .collect()
}

impl Studio {
    fn project_tool_data(&self, key: &str) -> serde_json::Value {
        self.project_info
            .as_ref()
            .and_then(|info| info.tools.get(key))
            .map(to_json)
            .unwrap_or(serde_json::Value::Null)
    }

    /// The tool's window, starting it when it is not open.
    pub(crate) fn open_project_tool(&mut self, key: &str) {
        if let Some(running) = self.project_tools.running.iter().find(|r| r.key == key) {
            allow_to_front(&running.child);
            self.project_message = crate::i18n::tr("The tool is open in its own window.").into();
            return;
        }
        let catalog = crate::packages::discover();
        let found = available(&catalog).into_iter().find(|(k, _, _)| k == key);
        let Some((_, package, tool)) = found else {
            self.project_message = crate::i18n::format(
                "Studio has no package for the tool {}, whose data the project keeps (Extensions).",
                &[key],
            );
            return;
        };
        let started = (|| {
            let executable = package.tool_executable(tool).map_err(|e| crate::i18n::tr(&e).to_owned())?;
            let folder = new_folder(key)?;
            exchange::write(
                &folder.join(DATA_FILE),
                &ToolData {
                    format: exchange::FORMAT,
                    tool: key.to_owned(),
                    project: self.project_name(),
                    language: crate::i18n::code().to_owned(),
                    data: self.project_tool_data(key),
                },
            )?;
            let context = ToolContext {
                project: self.project_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
                language: crate::i18n::code().to_owned(),
                data: folder.display().to_string(),
                ..Default::default()
            };
            let mut command = Command::new(&executable);
            command
                .args(tool.command_arguments(&context))
                .env(procerion_ui::THEME_VARIABLE, crate::theme::palette().to_text())
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                // No console window beside a tool that has its own.
                command.creation_flags(0x0800_0000);
            }
            let child = command.spawn().map_err(|e| {
                crate::i18n::format("Could not start {}: {}", &[&executable.display().to_string(), &e.to_string()])
            })?;
            allow_to_front(&child);
            Ok::<_, String>(Running {
                key: key.to_owned(),
                folder,
                child,
                seen: None,
                looked: Instant::now() - LOOK,
                build: String::new(),
            })
        })();
        match started {
            Ok(running) => {
                self.project_tools.running.push(running);
                self.project_message = crate::i18n::format("{} opened in its own window.", &[tool.name_in(crate::i18n::code())]);
            }
            Err(error) => self.project_message = error,
        }
    }

    /// Takes what the open tools wrote into the project, gives them the last build and lets
    /// go of the tools that ended. Called every frame.
    pub(crate) fn project_tool_tick(&mut self, ctx: &egui::Context) {
        if self.project_tools.running.is_empty() {
            return;
        }
        ctx.request_repaint_after(LOOK);
        let build = self.current_runtime().built_variables().map(|(program, variables)| BuildSymbols {
            format: exchange::FORMAT,
            device: self.active_device_name(),
            program: program.to_owned(),
            variables: variables.iter().filter_map(|v| serde_json::to_value(v).ok()).collect(),
        });
        let mut running = std::mem::take(&mut self.project_tools.running);
        running.retain_mut(|tool| {
            if tool.looked.elapsed() < LOOK {
                return true;
            }
            tool.looked = Instant::now();
            let ended = !matches!(tool.child.try_wait(), Ok(None));
            let path = tool.folder.join(RESULT_FILE);
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if modified.is_some() && modified != tool.seen {
                tool.seen = modified;
                match exchange::read::<ToolResult>(&path)
                    .and_then(|result| result.check().map(|()| result))
                    .and_then(|result| to_toml(&result.data).map(|data| (result.summary, data)))
                {
                    Ok((summary, data)) => {
                        let info = self
                            .project_info
                            .get_or_insert_with(|| crate::project_info::Information::new(String::new()));
                        if info.tools.get(&tool.key) != Some(&data) {
                            info.tools.insert(tool.key.clone(), data);
                            self.project_dirty = true;
                            self.dirty_checked = None;
                        }
                        self.project_tools.summaries.insert(tool.key.clone(), summary);
                    }
                    Err(error) => self.project_message = error,
                }
            }
            if ended {
                let _ = std::fs::remove_dir_all(&tool.folder);
                return false;
            }
            let program = build.as_ref().map(|b| b.program.clone()).unwrap_or_default();
            if program != tool.build {
                let file = tool.folder.join(BUILD_FILE);
                let _ = match &build {
                    Some(build) => exchange::write(&file, build),
                    None => std::fs::remove_file(&file).map_err(|e| e.to_string()),
                };
                tool.build = program;
            }
            true
        });
        self.project_tools.running = running;
    }

    fn active_device_name(&self) -> String {
        self.active_device
            .and_then(|id| self.instances.iter().find(|d| d.id == id))
            .map(|d| d.name.clone())
            .unwrap_or_default()
    }

    /// The installed project tools, to choose from in the ribbon. Opening one and setting it up
    /// puts it in the project tree.
    pub(crate) fn project_tool_menu(&mut self, ui: &mut egui::Ui) {
        let catalog = crate::packages::discover();
        let language = crate::i18n::code();
        let tools: Vec<(String, String, String)> = available(&catalog)
            .into_iter()
            .map(|(key, package, tool)| (key, tool.name_in(language).to_owned(), package.name_in(language).to_owned()))
            .collect();
        if tools.is_empty() {
            crate::theme::note(ui, crate::i18n::tr("No installed extension has a project tool. See Extensions."));
        }
        for (key, name, package) in tools {
            if ui.button(name).on_hover_text(package).clicked() {
                self.open_project_tool(&key);
                procerion_ui::menu::close(ui);
            }
        }
    }

    /// The Tools section of the project tree: the project tools this project uses (those it has
    /// data for, and those open now). The others are in the ribbon.
    pub(crate) fn project_tool_rows(&mut self, ui: &mut egui::Ui) {
        let catalog = crate::packages::discover();
        let language = crate::i18n::code();
        let mut rows: Vec<(String, String, bool)> = available(&catalog)
            .into_iter()
            .map(|(key, _, tool)| (key, tool.name_in(language).to_owned(), true))
            .collect();
        rows.retain(|(key, _, _)| {
            self.project_info.as_ref().is_some_and(|info| info.tools.contains_key(key)) || self.project_tools.running.iter().any(|r| r.key == *key)
        });
        if let Some(info) = &self.project_info {
            for key in info.tools.keys() {
                if !rows.iter().any(|(k, _, _)| k == key) {
                    rows.push((key.clone(), key.clone(), false));
                }
            }
        }
        let extensions = crate::engineering::installed();
        self.device_settings_tree(ui, &extensions);
        if rows.is_empty() && extensions.is_empty() {
            return;
        }
        let title = crate::tree_view::Row::new(crate::icons::Icon::Program, crate::i18n::tr("Tools"));
        crate::tree_view::branch(ui, "project-tools", true, true, title, |ui| {
                for (key, name, installed) in rows {
                    let has_data = self.project_info.as_ref().is_some_and(|i| i.tools.contains_key(&key));
                    let summary = self.project_tools.summaries.get(&key).cloned().unwrap_or_default();
                    let label = match (has_data, summary.is_empty()) {
                        (false, _) => format!("{name} ({})", crate::i18n::tr("not set up")),
                        (true, true) => name.clone(),
                        (true, false) => format!("{name} ({summary})"),
                    };
                    let open = self.project_tools.running.iter().any(|r| r.key == key);
                    let response = crate::icon_tree_row(ui, crate::icons::Icon::Catalog, &label, open).on_hover_text(if installed {
                        crate::i18n::format("{}: opens in its own window. Its data is saved with the project.", &[&name])
                    } else {
                        crate::i18n::format("Studio has no package for the tool {}, whose data the project keeps (Extensions).", &[&key])
                    });
                    if response.clicked() || response.double_clicked() {
                        self.open_project_tool(&key);
                    }
                }
                self.engineering_rows(ui, &extensions);
            });
    }
}

/// Lets the tool's window come in front of Studio's: Windows lets only the process the user
/// works in move a window to the front.
fn allow_to_front(child: &Child) {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(child.id());
    }
    #[cfg(not(windows))]
    let _ = child;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cnc_setup_of_an_older_project_becomes_the_cnc_tools_data() {
        let mut info = crate::project_info::Information::new("Shop".into());
        let motion: toml::Value = toml::from_str("name = \"Lathe\"\nmachine = \"lathe\"\n").unwrap();
        info.motion = Some(motion.clone());
        assert!(migrate(&mut info));
        assert!(info.motion.is_none());
        assert_eq!(info.tools.get(CNC_TOOL), Some(&motion));
        assert!(!migrate(&mut info));
        validate(&info.tools).unwrap();
        // The data goes to the tool as JSON and back to TOML unchanged.
        assert_eq!(to_toml(&to_json(&motion)).unwrap(), motion);
    }

    #[test]
    fn only_tables_under_package_and_tool_names_are_kept() {
        let table = || toml::Value::Table(Default::default());
        let mut tools = BTreeMap::new();
        tools.insert("org.example/tool".into(), table());
        assert!(validate(&tools).is_ok());
        tools.insert("no-slash".into(), table());
        assert!(validate(&tools).is_err());
        tools.remove("no-slash");
        tools.insert("org.example/other".into(), toml::Value::Integer(1));
        assert!(validate(&tools).is_err());
    }
}
