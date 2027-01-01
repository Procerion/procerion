//! The setups of extensions on a PLC (Studio 0.999.294): what an extension's service does is set
//! up in the extension's own tool, not in Studio (`plc_runtime_client::extension_setup`).
//!
//! The project keeps each setup as the tool gave it, beside a one-line summary, under the PLC
//! ([`Use`]). From the PLC's row in the project tree Studio starts the tool with a folder of its
//! own: it writes the request and the program's variables there, and takes each result the
//! tool writes into the project. When the program is built, Studio starts the tool in its build
//! mode, which turns the setup into the service's part of `services.json` or says what stops
//! the build.
//!
//! A tool may also offer a command on a variable (`[service.setup.offer]`, «Show in Home
//! Assistant»): Studio adds it to the menus of the ST editor, Watch and the symbols panel, finds
//! the variable among the program's, and gives it to the tool in `offer.json` (Studio 0.999.295).
use crate::icons::Icon;
use crate::Studio;
use eframe::egui;
use plc_catalog::{RuntimeCatalog, RuntimePackage, SetupTool, VariableOffer};
use plc_runtime_client::extension_setup::{
    self as exchange, Offer, ProgramVariables, SetupRequest, SetupResult, Variable,
};
use plc_runtime_client::extensions::ServiceUse;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

/// The extension that announces to Home Assistant.
pub const HOME_ASSISTANT: &str = "org.procerion.homeassistant";
/// How long the build mode may take.
const BUILD_TIME: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(400);
const VARIABLES_AGAIN: Duration = Duration::from_secs(2);

/// One extension's setup on a PLC, in the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Use {
    /// The extension's id.
    pub id: String,
    /// The program whose instance owns paths without a dot; empty: the first task call.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    /// The tool's one line about the setup.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
    /// The tool's setup as JSON text: Studio does not read it.
    pub setup: String,
    /// The service as the tool last built it, for what the symbol configuration must give out;
    /// never saved, the build asks the tool again.
    #[serde(skip)]
    pub service: Option<ServiceUse>,
}

impl Use {
    pub fn new(id: &str) -> Self {
        Use {
            id: id.into(),
            setup: "null".into(),
            ..Use::default()
        }
    }

    pub fn setup_value(&self) -> serde_json::Value {
        serde_json::from_str(&self.setup).unwrap_or_default()
    }

    /// The instance a path without a dot belongs to.
    pub fn instance(&self, task: &crate::task::Settings) -> String {
        let calls = task.entries();
        let wanted = self.program.trim();
        calls
            .iter()
            .find(|call| wanted.is_empty() || call.program.eq_ignore_ascii_case(wanted))
            .map(|call| call.instance.clone())
            .unwrap_or_else(|| task.instance.clone())
    }
}

/// The comment of each declared variable, by its name in capitals: `Name : TYPE …; (* text *)`
/// or `// text` on the same line.
pub fn declaration_comments(source: &str) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    for line in source.lines() {
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        if rest.starts_with('=') {
            continue;
        }
        let names: Vec<&str> = head.split(',').map(str::trim).collect();
        if names
            .iter()
            .any(|n| n.is_empty() || !n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
        {
            continue;
        }
        let Some(at) = rest.find(';') else { continue };
        let after = rest[at + 1..].trim();
        let comment = if let Some(text) = after.strip_prefix("(*") {
            text.split("*)").next().unwrap_or("")
        } else if let Some(text) = after.strip_prefix("//") {
            text
        } else {
            continue;
        };
        let comment = comment.trim();
        if comment.is_empty() {
            continue;
        }
        for name in names {
            found.insert(name.to_ascii_uppercase(), comment.to_owned());
        }
    }
    found
}

/// The variables a source declares with an elementary type or a STRING, by name and type, read
/// line by line (`Temp : REAL; (* … *)`, `Lamp AT %QX0.0 : BOOL;`); for choosing a variable before
/// the program has been built.
pub fn declared_variables(source: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in source.lines() {
        let line = line.split("(*").next().unwrap_or("");
        let line = line.split("//").next().unwrap_or("");
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        if rest.starts_with('=') {
            continue;
        }
        let Some(end) = rest.find(';') else { continue };
        let kind = rest[..end]
            .split(":=")
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        let elementary = plc_runtime_client::datasources::VALUE_TYPES.contains(&kind.as_str())
            || plc_runtime_client::datasources::is_string_type(&kind);
        if !elementary {
            continue;
        }
        // Drop a location: `Lamp AT %QX0.0`.
        let head = match head.to_ascii_uppercase().find(" AT ") {
            Some(at) => &head[..at],
            None => head,
        };
        for name in head.split(',').map(str::trim) {
            let valid = name
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
            if valid && seen.insert(name.to_ascii_uppercase()) {
                found.push((name.to_owned(), kind.clone()));
            }
        }
    }
    found.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    found
}

/// The program's variables for a tool: from the last build when it is of `source`, else the
/// declarations of `source`; a path without a dot is the instance's own.
pub fn program_variables(
    runtime: &crate::runtime::RuntimePanel,
    source: &str,
    instance: &str,
) -> ProgramVariables {
    let comments = declaration_comments(source);
    let comment = |path: &str| {
        let last = path.rsplit('.').next().unwrap_or(path).to_ascii_uppercase();
        comments.get(&last).cloned().unwrap_or_default()
    };
    let made_by_studio = |path: &str| {
        let upper = path.to_ascii_uppercase();
        upper.starts_with("DATA_") || upper.starts_with("MQTT_")
    };
    let built = runtime.built_source() == Some(source);
    let mut variables: Vec<Variable> = Vec::new();
    if built {
        if let Some((_, list)) = runtime.built_variables() {
            let prefix = format!("{}.", instance.to_ascii_uppercase());
            variables = list
                .iter()
                .filter(|v| {
                    plc_runtime_client::datasources::VALUE_TYPES.contains(&v.kind.as_str())
                        || plc_runtime_client::datasources::is_string_type(&v.kind)
                })
                .map(|v| {
                    let path = if v.path.to_ascii_uppercase().starts_with(&prefix)
                        && !v.path[prefix.len()..].contains('.')
                    {
                        v.path[prefix.len()..].to_owned()
                    } else {
                        v.path.clone()
                    };
                    Variable {
                        comment: comment(&path),
                        path,
                        kind: v.kind.clone(),
                    }
                })
                .filter(|v| !made_by_studio(&v.path))
                .take(exchange::MAX_VARIABLES)
                .collect();
        }
    }
    let built = built && !variables.is_empty();
    if !built {
        variables = declared_variables(source)
            .into_iter()
            .filter(|(path, _)| !made_by_studio(path))
            .map(|(path, kind)| Variable {
                comment: comment(&path),
                path,
                kind,
            })
            .collect();
    }
    ProgramVariables {
        format: exchange::FORMAT,
        instance: instance.to_owned(),
        built,
        variables,
    }
}

/// The package of an extension that has a setup tool.
pub fn package<'a>(catalog: &'a RuntimeCatalog, id: &str) -> Option<&'a RuntimePackage> {
    crate::plc_extensions::package(catalog, id).filter(|p| setup_tool(p).is_some())
}

fn setup_tool(package: &RuntimePackage) -> Option<&SetupTool> {
    package.service.as_ref().and_then(|s| s.setup.as_ref())
}

/// The extensions for the PLC Studio has a setup tool for, by (id, name, description).
pub fn offered(catalog: &RuntimeCatalog) -> Vec<(String, String, String)> {
    let language = crate::i18n::code();
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for package in &catalog.packages {
        if setup_tool(package).is_some() && !seen.contains(&package.id) {
            seen.push(package.id.clone());
            let description = package
                .service
                .as_ref()
                .map(|s| {
                    package
                        .i18n
                        .get(language)
                        .and_then(|text| text.description.clone())
                        .unwrap_or_else(|| s.description.clone())
                })
                .unwrap_or_default();
            out.push((
                package.id.clone(),
                package.name_in(language).to_owned(),
                description,
            ));
        }
    }
    out
}

/// A command an extension offers on a variable, as the menus show it.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuOffer {
    pub id: String,
    pub label: String,
    offer: VariableOffer,
}

/// How long the menus keep the packages' commands before they look again.
const OFFERS_AGAIN: Duration = Duration::from_secs(5);

/// Whether the menus show the commands, and the commands when the packages were last read.
type Offers = (bool, Option<(Instant, Vec<MenuOffer>)>);

thread_local! {
    /// Whether the active device runs extensions, and the commands of the packages.
    static OFFERS: RefCell<Offers> = const { RefCell::new((false, None)) };
}

/// Whether the menus offer the extensions' commands: the active device has the Procerion runtime.
pub fn set_offers_shown(shown: bool) {
    OFFERS.with(|o| o.borrow_mut().0 = shown);
}

/// The commands extensions offer on a variable of `kind` (empty: not known yet).
pub fn menu_offers(kind: &str) -> Vec<MenuOffer> {
    OFFERS.with(|o| {
        let mut o = o.borrow_mut();
        if !o.0 {
            return Vec::new();
        }
        if o.1
            .as_ref()
            .is_none_or(|(at, _)| at.elapsed() >= OFFERS_AGAIN)
        {
            o.1 = Some((Instant::now(), offers_of(&crate::packages::discover())));
        }
        o.1.as_ref()
            .map(|(_, all)| {
                all.iter()
                    .filter(|m| m.offer.takes(kind))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    })
}

#[cfg(test)]
pub fn set_menu_offers_for_test(offers: Vec<MenuOffer>) {
    OFFERS.with(|o| *o.borrow_mut() = (true, Some((Instant::now(), offers))));
}

fn offers_of(catalog: &RuntimeCatalog) -> Vec<MenuOffer> {
    let language = crate::i18n::code();
    let mut out: Vec<MenuOffer> = Vec::new();
    for package in &catalog.packages {
        let Some(offer) = setup_tool(package).and_then(|t| t.offer.as_ref()) else {
            continue;
        };
        if out.iter().all(|m| m.id != package.id) {
            out.push(MenuOffer {
                id: package.id.clone(),
                label: offer.label_in(language).to_owned(),
                offer: offer.clone(),
            });
        }
    }
    out
}

/// The extensions' commands in a variable's menu, under a separator; the one chosen.
pub fn offer_menu(ui: &mut egui::Ui, kind: &str) -> Option<String> {
    let offers = menu_offers(kind);
    if offers.is_empty() {
        return None;
    }
    ui.separator();
    let mut chosen = None;
    for offer in offers {
        if ui.button(&offer.label).clicked() {
            chosen = Some(offer.id.clone());
            procerion_ui::menu::close(ui);
        }
    }
    chosen
}

/// A variable the user chose in a menu, before Studio has found it among the program's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    /// The extension.
    pub id: String,
    /// The name or path as the menu had it.
    pub name: String,
    /// The program, function block or list the name was in; empty when the name is a path.
    pub owner: String,
    /// The type when the menu knew it.
    pub kind: String,
}

/// Finds a chosen name among the program's variables. `owner_instance` is the instance of
/// the program the name was declared in, when that is not the setup's instance.
pub fn resolve(
    name: &str,
    owner_instance: Option<&str>,
    variables: &ProgramVariables,
) -> Option<Variable> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let find = |path: &str| {
        variables
            .variables
            .iter()
            .find(|v| v.path.eq_ignore_ascii_case(path))
            .cloned()
    };
    if let Some(instance) = owner_instance.filter(|i| !i.eq_ignore_ascii_case(&variables.instance))
    {
        return find(&format!("{instance}.{name}"));
    }
    if let Some(found) = find(name) {
        return Some(found);
    }
    let own = format!("{}.", variables.instance);
    if name.len() > own.len() && name[..own.len()].eq_ignore_ascii_case(&own) {
        if let Some(found) = find(&name[own.len()..]) {
            return Some(found);
        }
    }
    if name.contains('.') {
        return None;
    }
    // A global variable, named without its list.
    let mut globals = variables.variables.iter().filter(|v| {
        v.path.matches('.').count() == 1
            && v.path
                .rsplit('.')
                .next()
                .is_some_and(|last| last.eq_ignore_ascii_case(name))
    });
    let first = globals.next()?;
    globals.next().is_none().then(|| first.clone())
}

fn new_folder(device: u64, id: &str) -> Result<PathBuf, String> {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir()
        .join("procerion-extension-setup")
        .join(format!(
            "{}-{device}-{n}-{}",
            std::process::id(),
            id.replace('.', "_")
        ));
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(folder)
}

fn command(executable: &Path, arguments: Vec<String>) -> Command {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .env(procerion_ui::THEME_VARIABLE, crate::theme::palette().to_text())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window beside a tool that has its own.
        command.creation_flags(0x0800_0000);
    }
    command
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

/// The tool's build mode: the result for `setup` with `variables`, or why it could not run.
pub fn build(
    package: &RuntimePackage,
    device: &str,
    setup: &serde_json::Value,
    variables: &ProgramVariables,
) -> Result<SetupResult, String> {
    let tool = setup_tool(package)
        .ok_or_else(|| crate::i18n::tr("The extension has no setup tool").to_owned())?;
    let executable = package
        .setup_executable()
        .map_err(|e| crate::i18n::tr(&e).to_owned())?;
    let folder = new_folder(0, &package.id)?;
    let outcome = (|| {
        exchange::write(
            &folder.join(exchange::REQUEST_FILE),
            &SetupRequest {
                format: exchange::FORMAT,
                extension: package.id.clone(),
                device: device.to_owned(),
                language: crate::i18n::code().to_owned(),
                setup: setup.clone(),
            },
        )?;
        exchange::write(&folder.join(exchange::VARIABLES_FILE), variables)?;
        let arguments = SetupTool::filled(
            &tool.build_arguments,
            &folder.display().to_string(),
            crate::i18n::code(),
            device,
        );
        let mut child = command(&executable, arguments).spawn().map_err(|e| {
            crate::i18n::format(
                "Could not start {}: {}",
                &[&executable.display().to_string(), &e.to_string()],
            )
        })?;
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                break status;
            }
            if started.elapsed() > BUILD_TIME {
                let _ = child.kill();
                return Err(crate::i18n::format(
                    "The setup tool of {} did not finish within 30 s.",
                    &[&package.id],
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if !status.success() {
            let mut error = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                use std::io::Read;
                let _ = stderr.read_to_string(&mut error);
            }
            return Err(crate::i18n::format(
                "The setup tool of {} failed: {}",
                &[&package.id, error.trim()],
            ));
        }
        let result: SetupResult = exchange::read(&folder.join(exchange::RESULT_FILE))?;
        result.check(&package.id)?;
        Ok(result)
    })();
    let _ = std::fs::remove_dir_all(&folder);
    outcome
}

/// The services of a PLC's extensions for `services.json`, each built by its tool.
pub fn services(
    runtime: &crate::runtime::RuntimePanel,
    device: &str,
    source: &str,
) -> Result<Vec<ServiceUse>, String> {
    if runtime.extensions.is_empty() {
        return Ok(Vec::new());
    }
    let catalog = crate::packages::discover();
    let mut services = Vec::new();
    for item in &runtime.extensions {
        let Some(package) = package(&catalog, &item.id) else {
            return Err(crate::i18n::format(
                "Studio has no package for the extension {}, which the program uses (Extensions).",
                &[&item.id],
            ));
        };
        let instance = item.instance(&runtime.task);
        let variables = program_variables(runtime, source, &instance);
        let result = build(package, device, &item.setup_value(), &variables)?;
        if let Some(problem) = result.problems.first() {
            return Err(problem.clone());
        }
        services.extend(result.service);
    }
    Ok(services)
}

/// A tool Studio started and listens to.
pub struct Running {
    device: u64,
    id: String,
    folder: PathBuf,
    child: Child,
    seen: Option<SystemTime>,
    looked: Instant,
    variables: Option<(Instant, ProgramVariables)>,
    /// The last offer written to the tool.
    offer_seq: u64,
}

/// Studio's state for the setup tools.
#[derive(Default)]
pub struct Tools {
    running: Vec<Running>,
    /// (device, id) to remove after asking.
    remove: Option<(u64, String)>,
    /// The PLC the «Extension on the PLC …» window is for.
    picker: Option<u64>,
}

impl Drop for Tools {
    fn drop(&mut self) {
        // The tools close themselves when their folder is gone.
        for running in &self.running {
            let _ = std::fs::remove_dir_all(&running.folder);
        }
    }
}

impl Studio {
    /// The setup tool's window for an extension of a PLC, starting it when it is not open.
    pub(crate) fn open_extension(&mut self, device: u64, id: &str) {
        self.open_extension_with(device, id, None);
    }

    /// Opens the tool, with variables it should add or show (`offer.json`).
    fn open_extension_with(&mut self, device: u64, id: &str, offer: Option<Vec<Variable>>) {
        let tr = crate::i18n::tr;
        if let Some(running) = self
            .extension_tools
            .running
            .iter_mut()
            .find(|r| r.device == device && r.id == id)
        {
            match offer {
                Some(variables) => {
                    running.offer_seq += 1;
                    let written = exchange::write(
                        &running.folder.join(exchange::OFFER_FILE),
                        &Offer {
                            format: exchange::FORMAT,
                            seq: running.offer_seq,
                            variables,
                        },
                    );
                    allow_to_front(&running.child);
                    self.project_message = match written {
                        Ok(()) => tr("Given to the extension's window.").into(),
                        Err(error) => error,
                    };
                }
                None => {
                    allow_to_front(&running.child);
                    let _ = exchange::write(
                        &running.folder.join(exchange::OFFER_FILE),
                        &Offer {
                            format: exchange::FORMAT,
                            seq: {
                                running.offer_seq += 1;
                                running.offer_seq
                            },
                            variables: Vec::new(),
                        },
                    );
                    self.project_message =
                        tr("The extension's setup is open in its own window.").into();
                }
            }
            return;
        }
        let Some(index) = self.instances.iter().position(|d| d.id == device) else {
            return;
        };
        let catalog = crate::packages::discover();
        let Some(package) = package(&catalog, id) else {
            self.project_message = crate::i18n::format(
                "Studio has no package for the extension {}, which the program uses (Extensions).",
                &[id],
            );
            return;
        };
        let started = (|| {
            let tool = setup_tool(package)
                .ok_or_else(|| tr("The extension has no setup tool").to_owned())?;
            let executable = package.setup_executable().map_err(|e| tr(&e).to_owned())?;
            let item = self.instances[index]
                .runtime
                .extensions
                .iter()
                .find(|u| u.id == id)
                .cloned()
                .unwrap_or_else(|| Use::new(id));
            let device_name = self.instances[index].name.clone();
            let folder = new_folder(device, id)?;
            exchange::write(
                &folder.join(exchange::REQUEST_FILE),
                &SetupRequest {
                    format: exchange::FORMAT,
                    extension: id.to_owned(),
                    device: device_name.clone(),
                    language: crate::i18n::code().to_owned(),
                    setup: item.setup_value(),
                },
            )?;
            let variables = self.extension_variables(index, &item);
            exchange::write(&folder.join(exchange::VARIABLES_FILE), &variables)?;
            let offered = offer.is_some();
            if let Some(variables) = offer {
                exchange::write(
                    &folder.join(exchange::OFFER_FILE),
                    &Offer {
                        format: exchange::FORMAT,
                        seq: 1,
                        variables,
                    },
                )?;
            }
            let arguments = SetupTool::filled(
                &tool.arguments,
                &folder.display().to_string(),
                crate::i18n::code(),
                &device_name,
            );
            let mut child = command(&executable, arguments);
            child.stderr(Stdio::null());
            let child = child.spawn().map_err(|e| {
                crate::i18n::format(
                    "Could not start {}: {}",
                    &[&executable.display().to_string(), &e.to_string()],
                )
            })?;
            Ok::<_, String>(Running {
                device,
                id: id.to_owned(),
                folder,
                child,
                seen: None,
                looked: Instant::now(),
                variables: Some((Instant::now(), variables)),
                offer_seq: u64::from(offered),
            })
        })();
        match started {
            Ok(running) => {
                let runtime = &mut self.instances[index].runtime;
                if !runtime.extensions.iter().any(|u| u.id == id) {
                    runtime.extensions.push(Use::new(id));
                }
                self.extension_tools.running.push(running);
                self.project_message = crate::i18n::format(
                    "{} opened in its own window.",
                    &[package.name_in(crate::i18n::code())],
                );
            }
            Err(error) => self.project_message = error,
        }
    }

    fn extension_variables(&self, index: usize, item: &Use) -> ProgramVariables {
        let source = self.configured_build_source().unwrap_or_default();
        let runtime = &self.instances[index].runtime;
        program_variables(runtime, &source, &item.instance(&runtime.task))
    }

    /// Takes what the open tools wrote into the project, gives them the program's variables
    /// again when they changed, and lets go of the tools that ended. Called every frame.
    pub(crate) fn extension_tick(&mut self, ctx: &egui::Context) {
        if self.extension_tools.running.is_empty() {
            return;
        }
        ctx.request_repaint_after(LOOK);
        let mut running = std::mem::take(&mut self.extension_tools.running);
        running.retain_mut(|tool| {
            if tool.looked.elapsed() < LOOK {
                return true;
            }
            tool.looked = Instant::now();
            let ended = !matches!(tool.child.try_wait(), Ok(None));
            let Some(index) = self.instances.iter().position(|d| d.id == tool.device) else {
                let _ = tool.child.kill();
                let _ = std::fs::remove_dir_all(&tool.folder);
                return false;
            };
            let path = tool.folder.join(exchange::RESULT_FILE);
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            if modified.is_some() && modified != tool.seen {
                tool.seen = modified;
                match exchange::read::<SetupResult>(&path)
                    .and_then(|r| r.check(&tool.id).map(|()| r))
                {
                    Ok(result) => {
                        let extensions = &mut self.instances[index].runtime.extensions;
                        if result.setup.is_null() {
                            extensions.retain(|u| u.id != tool.id);
                            // The tool closes when its folder is gone; a new one opens next time.
                            let _ = std::fs::remove_dir_all(&tool.folder);
                            return false;
                        } else {
                            let setup =
                                serde_json::to_string_pretty(&result.setup).unwrap_or_default();
                            match extensions.iter_mut().find(|u| u.id == tool.id) {
                                Some(item) => {
                                    item.setup = setup;
                                    item.summary = result.summary.clone();
                                    item.service = result.service.clone();
                                }
                                None => extensions.push(Use {
                                    id: tool.id.clone(),
                                    summary: result.summary.clone(),
                                    setup,
                                    service: result.service.clone(),
                                    ..Use::default()
                                }),
                            }
                        }
                    }
                    Err(error) => self.project_message = error,
                }
            }
            if ended {
                let _ = std::fs::remove_dir_all(&tool.folder);
                return false;
            }
            if tool
                .variables
                .as_ref()
                .is_none_or(|(at, _)| at.elapsed() >= VARIABLES_AGAIN)
            {
                let item = self.instances[index]
                    .runtime
                    .extensions
                    .iter()
                    .find(|u| u.id == tool.id)
                    .cloned()
                    .unwrap_or_else(|| Use::new(&tool.id));
                let variables = self.extension_variables(index, &item);
                if tool
                    .variables
                    .as_ref()
                    .is_none_or(|(_, before)| *before != variables)
                {
                    let _ =
                        exchange::write(&tool.folder.join(exchange::VARIABLES_FILE), &variables);
                }
                tool.variables = Some((Instant::now(), variables));
            }
            true
        });
        self.extension_tools.running = running;
    }

    /// Gives a variable chosen in a menu to its extension's tool on the active device.
    pub(crate) fn offer_to_extension(&mut self, chosen: Chosen) {
        let tr = crate::i18n::tr;
        let Some(index) = self
            .active_device
            .and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            self.project_message =
                tr("An extension on the PLC belongs to a PLC: add a device first.").into();
            return;
        };
        if !self.instances[index].runtime.has_plc_hmi() {
            self.project_message = tr("Extensions on the PLC need the Procerion runtime.").into();
            return;
        }
        let device = self.instances[index].id;
        let item = self.instances[index]
            .runtime
            .extensions
            .iter()
            .find(|u| u.id == chosen.id)
            .cloned()
            .unwrap_or_else(|| Use::new(&chosen.id));
        let variables = self.extension_variables(index, &item);
        let runtime = &self.instances[index].runtime;
        // The program the name was declared in, when a task calls it.
        let owner_instance = (!chosen.owner.is_empty())
            .then(|| {
                runtime
                    .task
                    .entries()
                    .into_iter()
                    .find(|call| call.program.eq_ignore_ascii_case(&chosen.owner))
                    .map(|call| call.instance)
            })
            .flatten();
        let found = resolve(&chosen.name, owner_instance.as_deref(), &variables).or_else(|| {
            // Watch names the full path and knows the type: take it as it is.
            (chosen.name.contains('.') && !chosen.kind.is_empty()).then(|| {
                let own = format!("{}.", variables.instance);
                let path = if chosen.name.len() > own.len()
                    && chosen.name[..own.len()].eq_ignore_ascii_case(&own)
                    && !chosen.name[own.len()..].contains('.')
                {
                    chosen.name[own.len()..].to_owned()
                } else {
                    chosen.name.clone()
                };
                Variable {
                    path,
                    kind: chosen.kind.to_ascii_uppercase(),
                    comment: String::new(),
                }
            })
        });
        let Some(variable) = found else {
            self.project_message = crate::i18n::format(
                "{} is not a variable of the program instance {} or a global one: an extension on the PLC reads only those.",
                &[&chosen.name, &variables.instance],
            );
            return;
        };
        self.open_extension_with(device, &chosen.id, Some(vec![variable]));
    }

    /// Takes the variables chosen in the menus this frame (ST editor, symbols panel, Watch).
    pub(crate) fn extension_offer_requests(&mut self) {
        let shown = self
            .active_device
            .and_then(|id| self.instances.iter().find(|d| d.id == id))
            .is_some_and(|d| d.runtime.has_plc_hmi());
        set_offers_shown(shown);
        let mut chosen = Vec::new();
        let main_owner = crate::task::program_name(&self.source).unwrap_or_default();
        if let Some((id, name)) = self.editor.offer_request.take() {
            chosen.push(Chosen {
                id,
                name,
                owner: main_owner,
                kind: String::new(),
            });
        }
        for object in &mut self.objects {
            if let Some((id, name)) = object.editor.offer_request.take() {
                chosen.push(Chosen {
                    id,
                    name,
                    owner: object.name.clone(),
                    kind: String::new(),
                });
            }
        }
        if let Some(request) = self.symbols.offer_request.take() {
            chosen.push(request);
        }
        for device in &mut self.instances {
            chosen.extend(device.runtime.offer_request.take());
        }
        chosen.extend(self.runtime.offer_request.take());
        for request in chosen {
            self.offer_to_extension(request);
        }
    }

    /// The rows of a PLC's extensions in the project tree.
    pub(crate) fn extension_tree_rows(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let device = self.instances[index].id;
        let items: Vec<(String, String)> = self.instances[index]
            .runtime
            .extensions
            .iter()
            .map(|u| (u.id.clone(), u.summary.clone()))
            .collect();
        if items.is_empty() {
            return;
        }
        let catalog = crate::packages::discover();
        for (id, summary) in items {
            let found = package(&catalog, &id);
            let name = found
                .map(|p| p.name_in(crate::i18n::code()).to_owned())
                .unwrap_or_else(|| id.clone());
            let label = if summary.is_empty() {
                name.clone()
            } else {
                format!("{name} ({summary})")
            };
            let icon = if id == HOME_ASSISTANT {
                Icon::HomeAssistant
            } else {
                Icon::DataSource
            };
            let open = self
                .extension_tools
                .running
                .iter()
                .any(|r| r.device == device && r.id == id);
            let response = crate::icon_tree_row(ui, icon, &label, open).on_hover_text(match found {
                Some(_) => crate::i18n::format("{}: set up in its own window. Goes to the PLC with the next build and upload.", &[&name]),
                None => crate::i18n::format("Studio has no package for the extension {}, which the program uses (Extensions).", &[&id]),
            });
            if response.double_clicked() || response.clicked() {
                self.open_extension(device, &id);
            }
            procerion_ui::menu::context(&response, |ui| {
                if ui.button(tr("Open the setup…")).clicked() {
                    self.open_extension(device, &id);
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui.button(tr("Slett …")).clicked() {
                    self.extension_tools.remove = Some((device, id.clone()));
                    procerion_ui::menu::close(ui);
                }
            });
        }
    }

    /// The menu's «Extension on the PLC …»: the extensions Studio has a setup tool for.
    pub(crate) fn begin_plc_extension(&mut self, owner: Option<u64>) {
        let tr = crate::i18n::tr;
        let Some(index) = owner.and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            self.project_message =
                tr("An extension on the PLC belongs to a PLC: add a device first.").into();
            return;
        };
        if !self.instances[index].runtime.has_plc_hmi() {
            self.project_message = tr("Extensions on the PLC need the Procerion runtime.").into();
            return;
        }
        self.extension_tools.picker = owner;
    }

    /// The windows: choosing an extension, and asking before one is removed.
    pub(crate) fn extension_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        if let Some(device) = self.extension_tools.picker {
            let mut keep = true;
            let mut chosen = None;
            let used: Vec<String> = self
                .instances
                .iter()
                .find(|d| d.id == device)
                .map(|d| d.runtime.extensions.iter().map(|u| u.id.clone()).collect())
                .unwrap_or_default();
            egui::Window::new(tr("Extension on the PLC"))
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    ui.label(tr("An extension runs as its own program on the PLC beside the runtime. Studio installs it with the upload; its setup opens in a window of its own."));
                    ui.add_space(6.0);
                    let offered = offered(&crate::packages::discover());
                    if offered.is_empty() {
                        ui.weak(tr("No installed extension has a setup for the PLC. Install one under Extensions."));
                    }
                    for (id, name, description) in offered {
                        ui.horizontal(|ui| {
                            let taken = used.contains(&id);
                            let label = if taken { tr("Open") } else { tr("Add") };
                            if ui.button(label).clicked() {
                                chosen = Some(id.clone());
                            }
                            ui.vertical(|ui| {
                                ui.strong(&name);
                                ui.weak(&description);
                            });
                        });
                    }
                });
            if let Some(id) = chosen {
                self.extension_tools.picker = None;
                self.open_extension(device, &id);
            } else if !keep {
                self.extension_tools.picker = None;
            }
        }
        let Some((device, id)) = self.extension_tools.remove.clone() else {
            return;
        };
        let (mut keep, mut decided) = (true, false);
        egui::Window::new(tr("Remove the extension")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .open(&mut keep)
            .show(ctx, |ui| {
                ui.label(tr("Its setup is deleted from the project, and the PLC stops running it at the next build and upload. What it made elsewhere stays: Home Assistant, for one, keeps the entities until the device is deleted there."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Slett")).clicked() {
                        if let Some(d) = self.instances.iter_mut().find(|d| d.id == device) {
                            d.runtime.extensions.retain(|u| u.id != id);
                        }
                        for tool in self.extension_tools.running.iter_mut().filter(|r| r.device == device && r.id == id) {
                            // The tool closes when its folder is gone.
                            let _ = std::fs::remove_dir_all(&tool.folder);
                        }
                        self.extension_tools.running.retain(|r| !(r.device == device && r.id == id));
                        decided = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        decided = true;
                    }
                });
            });
        if decided || !keep {
            self.extension_tools.remove = None;
        }
    }
}

/// The topic base of an older Home Assistant setup.
fn old_base(home: &serde_json::Value) -> &str {
    home["base"].as_str().unwrap_or_default().trim()
}

/// Moves Home Assistant out of the data sources of a project made before Studio 0.999.294:
/// the broker's connection and the entities become the extension's setup, a broker that was
/// only there for Home Assistant goes, and data sources left empty go.
pub fn migrate(
    data_sources: &mut Option<crate::data_sources::Settings>,
    extensions: &mut Vec<Use>,
) -> bool {
    let Some(settings) = data_sources.as_mut() else {
        return false;
    };
    let Some(at) = settings
        .brokers
        .iter()
        .position(|b| b.home_assistant.is_some())
    else {
        return false;
    };
    let mut moved = false;
    if !extensions.iter().any(|u| u.id == HOME_ASSISTANT) {
        let broker = &settings.brokers[at];
        let Some(home) = broker.home_assistant.clone() else {
            return false;
        };
        let own = broker.status_topic.trim();
        let status_topic = if own.is_empty() {
            format!("{}/status", old_base(&home))
        } else {
            own.to_owned()
        };
        let only = broker.topics.is_empty() && broker.publish.is_empty();
        let mut connection = serde_json::json!({
            "url": broker.url.trim(),
            "keepalive_s": broker.keepalive_s,
            "timeout_ms": broker.timeout_ms,
            "max_bytes": broker.max_bytes,
            "status_topic": status_topic,
        });
        if only && !broker.client_id.trim().is_empty() {
            connection["client_id"] = broker.client_id.trim().into();
        }
        if !broker.username.trim().is_empty() {
            connection["username"] = broker.username.trim().into();
        }
        if !broker.password_secret.trim().is_empty() {
            connection["password_secret"] = broker.password_secret.trim().into();
        }
        if !broker.ca_pem.trim().is_empty() {
            connection["ca_pem"] = broker.ca_pem.trim().into();
        }
        let setup =
            serde_json::json!({ "format": 1, "broker": connection, "home_assistant": home });
        extensions.push(Use {
            id: HOME_ASSISTANT.into(),
            program: settings.program.clone(),
            summary: crate::i18n::format(
                "{} entities",
                &[&home["entities"].as_array().map_or(0, Vec::len).to_string()],
            ),
            setup: serde_json::to_string_pretty(&setup).unwrap_or_default(),
            service: None,
        });
        moved = true;
    }
    // The broker keeps what the runtime itself did with it; the status topic was the service's.
    settings.brokers.retain_mut(|broker| {
        let Some(home) = broker.home_assistant.take() else {
            return true;
        };
        let derived = format!("{}/status", old_base(&home));
        let only = broker.topics.is_empty() && broker.publish.is_empty();
        if only {
            return false;
        }
        if broker.status_topic.trim() == derived {
            broker.status_topic.clear();
        }
        true
    });
    if settings.sources.is_empty() && settings.brokers.is_empty() {
        *data_sources = None;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_and_a_declaration_are_read_line_by_line() {
        let source = "VAR\n    LivingTemp : REAL; (* Stue temperatur [°C] *)\n    Power, Spare : REAL := 0.0; // Effekt [kW]\n    Door : BOOL;\n    Lamp AT %QX0.0 : BOOL;\n    Pid : FB_PI;\nEND_VAR";
        let comments = declaration_comments(source);
        assert_eq!(comments["LIVINGTEMP"], "Stue temperatur [°C]");
        assert_eq!(comments["SPARE"], "Effekt [kW]");
        assert!(!comments.contains_key("DOOR"));
        let declared: Vec<String> = declared_variables(source)
            .into_iter()
            .map(|(p, _)| p)
            .collect();
        assert_eq!(declared, ["Door", "Lamp", "LivingTemp", "Power", "Spare"]);
    }

    #[test]
    fn a_name_from_a_menu_is_found_among_the_programs_variables() {
        let list = |paths: &[(&str, &str)], built: bool| ProgramVariables {
            format: 1,
            instance: "MainInstance".into(),
            built,
            variables: paths
                .iter()
                .map(|(p, k)| Variable {
                    path: p.to_string(),
                    kind: k.to_string(),
                    comment: String::new(),
                })
                .collect(),
        };
        let built = list(
            &[
                ("Temp", "REAL"),
                ("GVL.Door", "BOOL"),
                ("PUMPS.Running", "BOOL"),
                ("Pid.Out", "REAL"),
                ("Other.Spare", "INT"),
                ("More.Spare", "INT"),
            ],
            true,
        );
        let path = |v: Option<Variable>| v.map(|v| v.path);
        assert_eq!(path(resolve("temp", None, &built)), Some("Temp".into()));
        assert_eq!(
            path(resolve("MAININSTANCE.TEMP", None, &built)),
            Some("Temp".into())
        );
        assert_eq!(path(resolve("Door", None, &built)), Some("GVL.Door".into()));
        assert_eq!(
            path(resolve("Running", Some("PUMPS"), &built)),
            Some("PUMPS.Running".into())
        );
        assert_eq!(
            path(resolve("Pid.Out", None, &built)),
            Some("Pid.Out".into())
        );
        // Two global lists have it: Studio does not guess.
        assert_eq!(resolve("Spare", None, &built), None);
        assert_eq!(resolve("Nothing", None, &built), None);
        // The instance's own program, named as its owner.
        assert_eq!(
            path(resolve("Temp", Some("mainInstance"), &built)),
            Some("Temp".into())
        );
    }

    #[test]
    fn the_menus_show_what_the_packages_offer_for_the_type() {
        let offer: VariableOffer =
            toml::from_str("label = 'Show in Weather'\ntypes = ['REAL']").unwrap();
        set_menu_offers_for_test(vec![MenuOffer {
            id: "org.example.weather".into(),
            label: "Show in Weather".into(),
            offer,
        }]);
        assert_eq!(menu_offers("REAL").len(), 1);
        assert_eq!(menu_offers("").len(), 1);
        assert!(menu_offers("BOOL").is_empty());
        set_offers_shown(false);
        assert!(menu_offers("REAL").is_empty());
    }

    #[test]
    fn home_assistant_of_an_older_project_becomes_the_extensions_setup() {
        use crate::data_sources::{Broker, Settings};
        let home = serde_json::json!({
            "prefix": "homeassistant",
            "node_id": "hus",
            "base": "procerion/hus",
            "device": { "name": "Hus" },
            "entities": [{ "id": "temp", "name": "Stue", "component": "sensor", "path": "Temp", "type": "REAL" }],
        });
        let only = Broker {
            url: "mqtt://ha.local:1883".into(),
            username: "plc".into(),
            password_secret: "ha_password".into(),
            topics: Vec::new(),
            status_topic: String::new(),
            home_assistant: Some(home),
            ..Broker::new("HomeAssistant")
        };
        let mut sources = Some(Settings {
            program: "Main".into(),
            brokers: vec![only],
            ..Settings::default()
        });
        let mut extensions = Vec::new();
        assert!(migrate(&mut sources, &mut extensions));
        assert!(
            sources.is_none(),
            "a broker only for Home Assistant goes, and the empty data sources with it"
        );
        assert_eq!(extensions.len(), 1);
        let item = &extensions[0];
        assert_eq!(
            (item.id.as_str(), item.program.as_str()),
            (HOME_ASSISTANT, "Main")
        );
        let setup = item.setup_value();
        assert_eq!(setup["broker"]["status_topic"], "procerion/hus/status");
        assert_eq!(setup["broker"]["password_secret"], "ha_password");
        assert_eq!(setup["home_assistant"]["entities"][0]["path"], "Temp");
        // Again: nothing more to move.
        assert!(!migrate(&mut sources, &mut extensions));
    }

    /// The build asks the extension's tool; without its package the build stops and names it.
    /// With the tool built (scripts/build-homeassistant-extension.ps1) the real tool runs in its
    /// build mode and gives the service with the program's full paths.
    #[test]
    fn the_build_asks_the_extensions_setup_tool() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = RuntimeCatalog::discover(&root);
        let mut panel = crate::runtime::RuntimePanel::default();
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        let setup = serde_json::json!({
            "format": 1,
            "broker": { "url": "mqtt://ha.local:1883", "status_topic": "procerion/hus/status", "password_secret": "ha_password" },
            "home_assistant": {
                "node_id": "hus", "base": "procerion/hus", "device": { "name": "Hus" },
                "entities": [
                    { "id": "temp", "name": "Stue", "component": "sensor", "path": "Temp", "type": "REAL", "unit": "°C", "device_class": "temperature" },
                    { "id": "lys", "name": "Lys", "component": "switch", "path": "GVL.Light", "type": "BOOL" },
                ],
            },
        });
        panel.extensions.push(Use {
            id: HOME_ASSISTANT.into(),
            setup: setup.to_string(),
            ..Use::default()
        });
        let source = "PROGRAM Main
VAR
    Temp : REAL; (* Stue [°C] *)
END_VAR
END_PROGRAM";
        // Studio's own packages are beside it when it runs; a test finds none there.
        if crate::packages::discover()
            .packages
            .iter()
            .all(|p| p.id != HOME_ASSISTANT)
        {
            let error = panel.services_file_for_test(source).unwrap_err();
            assert!(error.contains(HOME_ASSISTANT), "{error}");
        }
        // The package is in the extensions repository, not in the public core.
        let Some(package) = package(&catalog, HOME_ASSISTANT) else {
            return;
        };
        if package.setup_executable().is_err() {
            return; // not built here
        }
        let variables = program_variables(&panel, source, "MainInstance");
        assert!(!variables.built);
        assert_eq!(variables.variables[0].comment, "Stue [°C]");
        let result = build(package, "Hus", &setup, &variables).unwrap();
        assert!(result.problems.is_empty(), "{:?}", result.problems);
        let service = result.service.unwrap();
        assert_eq!(service.reads, ["MainInstance.Temp"]);
        assert_eq!(service.writes, ["GVL.Light"]);
        assert_eq!(service.secrets, ["ha_password"]);
        assert_eq!(result.summary, "2 entities");
        // A setup Home Assistant would refuse: the tool says why, and the build stops.
        let mut broken = setup.clone();
        broken["home_assistant"]["entities"][0]["unit"] = "C".into();
        let refused = build(package, "Hus", &broken, &variables).unwrap();
        assert!(
            refused.service.is_none() && refused.problems[0].contains("°C"),
            "{:?}",
            refused.problems
        );
    }
}
