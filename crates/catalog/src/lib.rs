//! Passive package discovery and device-description import. Nothing is executed.
/// The catalog's messages in Norwegian, English, German and French, with English keys. Programs that
/// show them install it with `procerion_i18n::install`; without it they stay English.
pub const CATALOG: &str = include_str!("translations.tsv");
pub mod device_library;
pub mod local_package;
pub mod store;
use quick_xml::{events::Event, Reader};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

fn read_limited(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| procerion_i18n::format("Cannot open file: {}", &[&e.to_string()]))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err(procerion_i18n::tr("Choose a regular file").into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(procerion_i18n::tr("The file exceeds the 2 MiB limit").into());
    }
    String::from_utf8(bytes).map_err(|_| procerion_i18n::tr("The first import version requires UTF-8").into())
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum PackageStatus {
    Planned,
    MetadataOnly,
    AdapterReady,
    IntegrationReady,
    /// A service for the PLC (`kind = "service"`): a program the runtime runs beside itself.
    ServiceReady,
    /// Tools only (`kind = "tools"`, Studio 0.999.321): programs with their own window, no
    /// devices, adapter, build or service.
    ToolsReady,
}

/// Where a tool belongs: to a device of the package (the default) or to the whole project,
/// with its own data in the project file (`plc_runtime_client::project_tool`).
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ToolScope {
    #[default]
    Device,
    Project,
    /// Reads a design tool's file (`{input}`, one of `files`) and writes its PLC part as
    /// `plc_runtime_client::electrical::Design` (`{output}`), Studio 0.999.349. No window.
    Design,
    /// Works out panels for a view of the scope from its samples
    /// (`plc_runtime_client::analysis`, over stdin and stdout), Studio 0.999.357. No window.
    Analysis,
    /// Reads a measuring instrument for channels in the scope
    /// (`plc_runtime_client::instrument`, over stdin and stdout), Studio 0.999.371. No window.
    Instrument,
    /// Reads the open project and proposes changes to it, and knows the settings files in
    /// `settings` (`plc_runtime_client::engineering`, over stdin and stdout), Studio 0.999.363.
    Engineering,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ModelSupport {
    ControlAdapter,
    ApiTested,
    EngineeringIntegration,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceModel {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub category: String,
    pub version: String,
    pub description: String,
    pub support: ModelSupport,
    pub default_endpoint: String,
    #[serde(default)]
    pub default_username: String,
    #[serde(default)]
    pub allow_loopback_http: bool,
    /// Editor capabilities are separate from runtime execution capabilities.
    #[serde(default)]
    pub editor: EditorCapabilities,
    /// Texts in other languages, by language code (`[devices.i18n.nb]`). The plain fields are
    /// the package's own language, used when a language has no text.
    #[serde(default)]
    pub i18n: BTreeMap<String, LocalText>,
}

/// A package's texts in one language. Missing fields fall back to the plain ones.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LocalText {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}

fn local<'a>(
    texts: &'a BTreeMap<String, LocalText>,
    language: &str,
    field: impl Fn(&'a LocalText) -> Option<&'a String>,
) -> Option<&'a str> {
    texts.get(language).and_then(field).map(String::as_str).filter(|s| !s.trim().is_empty())
}

fn valid_texts(texts: &BTreeMap<String, LocalText>) -> bool {
    texts.len() <= 16
        && texts.iter().all(|(code, text)| {
            (2..=5).contains(&code.len())
                && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                && [&text.name, &text.category, &text.description]
                    .iter()
                    .all(|value| value.as_ref().is_none_or(|v| v.len() <= 2000))
        })
}

impl DeviceModel {
    /// The model's name in `language` (`en`, `nb`, `de`, `fr`), or its own name.
    pub fn name_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.name.as_ref()).unwrap_or(&self.name)
    }
    pub fn category_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.category.as_ref()).unwrap_or(&self.category)
    }
    pub fn description_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.description.as_ref()).unwrap_or(&self.description)
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditorCapabilities {
    #[serde(default)]
    pub languages: Vec<String>,
    #[serde(default)]
    pub objects: Vec<String>,
    #[serde(default)]
    pub fbd_blocks: Vec<String>,
    /// None preserves legacy LD block gating through fbd_blocks; Some(empty) denies all.
    #[serde(default)]
    pub ld_blocks: Option<Vec<String>>,
    /// Explicit opt-in to runtime-defined wired TIME PT; never inferred from timer support.
    #[serde(default)]
    pub fbd_dynamic_timer_pt: Vec<String>,
    #[serde(default)]
    pub development_only: bool,
}
impl EditorCapabilities {
    pub fn dynamic_timer_pt(&self, kind: &str) -> bool {
        ["ton","tof","tp"].contains(&kind) && self.fbd_blocks.iter().any(|v|v==kind) && self.fbd_dynamic_timer_pt.iter().any(|v|v==kind)
    }
    pub fn ld_block(&self, kind: &str) -> bool {
        self.ld_blocks.as_ref().unwrap_or(&self.fbd_blocks).iter().any(|value|value==kind)
    }
    pub fn language(&self, language: &str) -> bool {
        self.languages.iter().any(|s| s == language)
    }
    pub fn object(&self, object: &str) -> bool {
        self.objects.iter().any(|s| s == object)
    }
}

#[derive(Clone, Debug)]
pub struct AvailableModel {
    pub package: RuntimePackage,
    pub model: DeviceModel,
}
impl AvailableModel {
    pub fn key(&self) -> String {
        format!(
            "{}/{}@{}",
            self.package.id, self.model.id, self.model.version
        )
    }
    pub fn matches(&self, search: &str, vendor: Option<&str>) -> bool {
        if vendor.is_some_and(|v| v != self.model.vendor) {
            return false;
        }
        let text = format!(
            "{} {} {} {} {} {}",
            self.model.name,
            self.model.id,
            self.model.vendor,
            self.model.category,
            self.model.version,
            self.model.description
        )
        .to_lowercase();
        search
            .split_whitespace()
            .all(|word| text.contains(&word.to_lowercase()))
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimePackage {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub status: PackageStatus,
    #[serde(default)]
    pub libraries: Vec<String>,
    #[serde(default)]
    pub executables: BTreeMap<String, String>,
    #[serde(default)]
    pub devices: Vec<DeviceModel>,
    /// How the host builds programs for this runtime; absent means it cannot build.
    #[serde(default)]
    pub build: Option<BuildSupport>,
    /// Stand-alone programs with their own window that the host can start for a device.
    #[serde(default)]
    pub tools: Vec<Tool>,
    /// The package name in other languages (`[i18n.nb]`).
    #[serde(default)]
    pub i18n: BTreeMap<String, LocalText>,
    /// A service the runtime runs on the PLC (`kind = "service"`, plugin API v1.44).
    #[serde(default)]
    pub service: Option<ServicePackage>,
    #[serde(skip)]
    pub directory: PathBuf,
}

/// The service of an extension for the PLC: its program, built for each platform in
/// `bin/service/<platform>/` (`linux-arm`, `windows-x86_64` …) with the files it needs. The
/// package's id and version are the extension's on the PLC.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ServicePackage {
    /// The program's file name without `.exe`.
    pub program: String,
    #[serde(default)]
    pub description: String,
    /// The extension's own setup tool (`[service.setup]`, Studio 0.999.294).
    #[serde(default)]
    pub setup: Option<SetupTool>,
}

/// The setup tool of a service: a program with its own window that edits the service's setup,
/// and that turns the setup into the service's part of `services.json` when the program is built
/// (see `plc_runtime_client::extension_setup`). Its arguments may name `{setup}` (the folder
/// Studio and the tool share), `{language}` and `{device}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SetupTool {
    /// The program per operating system (`windows`, `linux`, `macos`), relative to the package.
    pub executables: BTreeMap<String, String>,
    /// The window mode.
    pub arguments: Vec<String>,
    /// The build mode: writes the result without a window and ends.
    pub build_arguments: Vec<String>,
    /// A command Studio adds to the menu of a variable (`[service.setup.offer]`, Studio
    /// 0.999.295): it opens the tool with the variable in `offer.json`.
    #[serde(default)]
    pub offer: Option<VariableOffer>,
}

/// The menu command of a setup tool on a program's variable («Show in Home Assistant»).
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct VariableOffer {
    /// The command in the package's own language.
    pub label: String,
    /// The command in other languages, by language code.
    #[serde(default)]
    pub i18n: BTreeMap<String, String>,
    /// The IEC types it is offered for; empty: the elementary types and STRING.
    #[serde(default)]
    pub types: Vec<String>,
}

impl VariableOffer {
    /// The command in `language`, or the package's own.
    pub fn label_in(&self, language: &str) -> &str {
        self.i18n
            .get(language)
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.label)
    }

    /// Whether the command is offered for a variable of `kind`; an unknown type (before a
    /// build) is offered, and the tool says what it cannot take.
    pub fn takes(&self, kind: &str) -> bool {
        let kind = kind.trim();
        if self.types.is_empty() || kind.is_empty() {
            return true;
        }
        let upper = kind.to_ascii_uppercase();
        let base = upper.split(['[', '(']).next().unwrap_or(&upper).trim();
        self.types.iter().any(|t| t.eq_ignore_ascii_case(&upper) || t.eq_ignore_ascii_case(base))
    }

    fn valid(&self) -> bool {
        !self.label.trim().is_empty()
            && self.label.len() <= 80
            && self.i18n.len() <= 16
            && self.i18n.iter().all(|(code, text)| {
                (2..=5).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                    && text.len() <= 80
            })
            && self.types.len() <= 64
            && self.types.iter().all(|t| !t.trim().is_empty() && t.len() <= 32)
    }
}

/// The values a setup tool's arguments may name.
pub const SETUP_PLACEHOLDERS: [&str; 3] = ["{setup}", "{language}", "{device}"];

impl SetupTool {
    /// The arguments with the placeholders filled in.
    pub fn filled(arguments: &[String], setup: &str, language: &str, device: &str) -> Vec<String> {
        arguments
            .iter()
            .map(|a| a.replace("{setup}", setup).replace("{language}", language).replace("{device}", device))
            .collect()
    }
    fn valid(&self) -> bool {
        let known = |argument: &str| {
            let mut rest = argument;
            while let Some(start) = rest.find('{') {
                let Some(end) = rest[start..].find('}') else { return false };
                if !SETUP_PLACEHOLDERS.contains(&&rest[start..start + end + 1]) {
                    return false;
                }
                rest = &rest[start + end + 1..];
            }
            !rest.contains('}')
        };
        !self.executables.is_empty()
            && self.executables.keys().all(|os| ["windows", "linux", "macos"].contains(&os.as_str()))
            && self.arguments.len() <= 32
            && self.build_arguments.len() <= 32
            && self.arguments.iter().chain(&self.build_arguments).all(|a| a.len() <= 256 && known(a))
            && self.arguments.iter().any(|a| a.contains("{setup}"))
            && self.build_arguments.iter().any(|a| a.contains("{setup}"))
            && self.offer.as_ref().is_none_or(VariableOffer::valid)
    }
}

/// Where a service package keeps its programs.
pub const SERVICE_FOLDER: &str = "bin/service";

/// Names the toolchain the package's plugin builds with. The host only builds for names
/// it knows (it checks sources first) and that the plugin announces.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BuildSupport {
    pub toolchain: String,
    /// Runtime I/O protocols the toolchain can configure in the built program.
    #[serde(default)]
    pub runtime_io: Vec<String>,
}

/// A stand-alone program with its own window (see docs/INTEGRASJONER.md). The host only
/// starts it on an explicit user action, directly and without a shell, and only passes the
/// values named by the placeholders in `arguments`. Secrets are never passed.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Device model IDs of this package the tool applies to; empty means all of them.
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub arguments: Vec<String>,
    /// Executable per operating system (`windows`, `linux`, `macos`), relative to the package.
    #[serde(default)]
    pub executables: BTreeMap<String, String>,
    /// Name and description in other languages (`[tools.i18n.nb]`).
    #[serde(default)]
    pub i18n: BTreeMap<String, LocalText>,
    /// A device tool (the default) or a project tool with its own data (`{data}`).
    #[serde(default)]
    pub scope: ToolScope,
    /// The file extensions a design tool reads, without the dot (`["oec"]`).
    #[serde(default)]
    pub files: Vec<String>,
    /// Those of `files` whose design is the whole folder the file stands in (`["oecproj"]`):
    /// Studio follows every file there to see that the design was saved (Studio 0.999.351).
    #[serde(default)]
    pub folders: Vec<String>,
    /// The settings files an engineering extension reads and writes (`[[tools.settings]]`).
    #[serde(default)]
    pub settings: Vec<SettingsFile>,
}

/// A kind of settings file an engineering extension knows, such as a protection relay's.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SettingsFile {
    pub id: String,
    /// What the menu calls it, for example the maker and the series.
    pub name: String,
    /// The file extensions, without the dot; the first is used for a new file.
    pub files: Vec<String>,
    #[serde(default)]
    pub i18n: BTreeMap<String, LocalText>,
}

impl SettingsFile {
    pub fn name_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.name.as_ref()).unwrap_or(&self.name)
    }
    fn valid(&self) -> bool {
        identifier(&self.id)
            && !self.name.trim().is_empty()
            && (1..=16).contains(&self.files.len())
            && self.files.iter().all(|f| identifier(f))
            && valid_texts(&self.i18n)
    }
}

/// The values a tool argument may name. `{data}` is the exchange folder of a project tool,
/// `{input}` and `{output}` the files of a design tool.
pub const TOOL_PLACEHOLDERS: [&str; 7] =
    ["{endpoint}", "{device}", "{project}", "{language}", "{data}", "{input}", "{output}"];

/// The values the host fills in for a tool's placeholders.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolContext {
    pub endpoint: String,
    pub device: String,
    pub project: String,
    pub language: String,
    /// The exchange folder of a project tool.
    pub data: String,
    /// The file a design tool reads and the one it writes.
    pub input: String,
    pub output: String,
}

impl Tool {
    pub fn name_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.name.as_ref()).unwrap_or(&self.name)
    }
    pub fn description_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.description.as_ref()).unwrap_or(&self.description)
    }
    pub fn applies_to(&self, model: &str) -> bool {
        self.models.is_empty() || self.models.iter().any(|m| m == model)
    }
    /// The arguments with the placeholders filled in.
    pub fn command_arguments(&self, context: &ToolContext) -> Vec<String> {
        self.arguments
            .iter()
            .map(|argument| {
                argument
                    .replace("{endpoint}", &context.endpoint)
                    .replace("{device}", &context.device)
                    .replace("{project}", &context.project)
                    .replace("{language}", &context.language)
                    .replace("{data}", &context.data)
                    .replace("{input}", &context.input)
                    .replace("{output}", &context.output)
            })
            .collect()
    }
    fn validate(&self, models: &[DeviceModel]) -> Result<(), String> {
        let placeholders_known = |argument: &str| {
            let mut rest = argument;
            while let Some(start) = rest.find('{') {
                let Some(end) = rest[start..].find('}') else { return false };
                if !TOOL_PLACEHOLDERS.contains(&&rest[start..start + end + 1]) {
                    return false;
                }
                rest = &rest[start + end + 1..];
            }
            !rest.contains('}')
        };
        if !identifier(&self.id)
            || self.name.trim().is_empty()
            || self.arguments.len() > 32
            || self.arguments.iter().any(|a| a.len() > 256 || !placeholders_known(a))
            || self.models.iter().any(|m| !models.iter().any(|d| &d.id == m))
            || self.executables.keys().any(|os| !["windows", "linux", "macos"].contains(&os.as_str()))
            // A project tool belongs to no device and gets its data folder; a device tool none.
            || (self.scope == ToolScope::Project
                && (!self.models.is_empty() || !self.arguments.iter().any(|a| a.contains("{data}"))))
            || (self.scope != ToolScope::Project && self.arguments.iter().any(|a| a.contains("{data}")))
            // A design tool belongs to no device either, and gets the file to read and to write.
            || (self.scope == ToolScope::Design
                && (!self.models.is_empty()
                    || self.files.is_empty()
                    || self.files.len() > 16
                    || !self.files.iter().all(|f| identifier(f))
                    || !self.folders.iter().all(|f| self.files.contains(f))
                    || !["{input}", "{output}"].iter().all(|p| self.arguments.iter().any(|a| a.contains(p)))))
            || (self.scope != ToolScope::Design
                && (!self.files.is_empty()
                    || !self.folders.is_empty()
                    || self.arguments.iter().any(|a| a.contains("{input}") || a.contains("{output}"))))
            || (matches!(self.scope, ToolScope::Analysis | ToolScope::Instrument | ToolScope::Engineering) && !self.models.is_empty())
            || (self.scope != ToolScope::Engineering && !self.settings.is_empty())
            || self.settings.len() > 32
            || !self.settings.iter().all(SettingsFile::valid)
            || (1..self.settings.len()).any(|i| self.settings[..i].iter().any(|s| s.id == self.settings[i].id))
        {
            return Err(procerion_i18n::format("Invalid tool in the package: {}", &[&(self.id).to_string()]));
        }
        Ok(())
    }
}

fn identifier(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 64
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
}
impl RuntimePackage {
    pub fn executable(&self) -> Result<PathBuf, String> {
        // An integration package may carry a device adapter (plugin API v1.12) that reads
        // the device's own points; it still cannot build or deploy programs.
        if self.status != PackageStatus::AdapterReady
            && (self.status != PackageStatus::IntegrationReady || self.executables.is_empty())
        {
            return Err(procerion_i18n::tr("The package has no executable adapter").into());
        }
        let relative = self
            .executables
            .get(std::env::consts::OS)
            .ok_or(procerion_i18n::tr("The adapter is not available for this operating system"))?;
        self.resolve(relative).or_else(|error| {
            // The package may have been updated while Studio is open: its manifest names the
            // program that is there now.
            self.renewed().ok_or(error)
        })
    }
    /// The program the manifest on disk names, when it is another than the one read at start.
    fn renewed(&self) -> Option<PathBuf> {
        let text = std::fs::read_to_string(self.directory.join("package.toml")).ok()?;
        let now = Self::parse(&text).ok().filter(|now| now.id == self.id)?;
        let relative = now.executables.get(std::env::consts::OS)?;
        (self.executables.get(std::env::consts::OS) != Some(relative))
            .then(|| self.resolve(relative).ok())?
    }
    /// The tool's executable for this operating system, inside the package.
    pub fn tool_executable(&self, tool: &Tool) -> Result<PathBuf, String> {
        let relative = tool
            .executables
            .get(std::env::consts::OS)
            .ok_or(procerion_i18n::tr("The tool is not available for this operating system"))?;
        self.resolve(relative)
    }
    /// The tools that apply to a device model of this package.
    pub fn tools_for<'a>(&'a self, model: &'a str) -> impl Iterator<Item = &'a Tool> + 'a {
        self.tools.iter().filter(move |tool| tool.scope == ToolScope::Device && tool.applies_to(model))
    }
    /// The package name in `language`, or its own name.
    pub fn name_in(&self, language: &str) -> &str {
        local(&self.i18n, language, |t| t.name.as_ref()).unwrap_or(&self.name)
    }
    /// The project tools of this package (`scope = "project"`).
    pub fn project_tools(&self) -> impl Iterator<Item = &Tool> + '_ {
        self.tools.iter().filter(|tool| tool.scope == ToolScope::Project)
    }
    /// The tools of this package that read an electrical design (`scope = "design"`).
    pub fn design_tools(&self) -> impl Iterator<Item = &Tool> + '_ {
        self.tools.iter().filter(|tool| tool.scope == ToolScope::Design)
    }
    /// The analyses for the scope of this package (`scope = "analysis"`).
    pub fn analysis_tools(&self) -> impl Iterator<Item = &Tool> + '_ {
        self.tools.iter().filter(|tool| tool.scope == ToolScope::Analysis)
    }
    /// The instruments for the scope of this package (`scope = "instrument"`).
    pub fn instrument_tools(&self) -> impl Iterator<Item = &Tool> + '_ {
        self.tools.iter().filter(|tool| tool.scope == ToolScope::Instrument)
    }
    /// The extensions of this package that work on the project (`scope = "engineering"`).
    pub fn engineering_tools(&self) -> impl Iterator<Item = &Tool> + '_ {
        self.tools.iter().filter(|tool| tool.scope == ToolScope::Engineering)
    }
    /// Whether devices of this package can have programs (an integration package cannot).
    pub fn programmable(&self) -> bool {
        self.kind != "integration"
    }
    /// The service's setup tool for this operating system.
    pub fn setup_executable(&self) -> Result<PathBuf, String> {
        let setup = self
            .service
            .as_ref()
            .and_then(|s| s.setup.as_ref())
            .ok_or(procerion_i18n::tr("The extension has no setup tool"))?;
        let relative = setup
            .executables
            .get(std::env::consts::OS)
            .ok_or(procerion_i18n::tr("The tool is not available for this operating system"))?;
        self.resolve(relative)
    }
    /// The service's folder and program file for `platform` (`linux-arm` …), when the package
    /// is a service built for it.
    pub fn service_files(&self, platform: &str) -> Result<(PathBuf, String), String> {
        let service = self
            .service
            .as_ref()
            .ok_or_else(|| procerion_i18n::tr("The package has no service for the PLC").to_owned())?;
        let folder = self.directory.join(SERVICE_FOLDER).join(platform);
        let program = if platform.starts_with("windows") {
            format!("{}.exe", service.program)
        } else {
            service.program.clone()
        };
        if !folder.join(&program).is_file() {
            return Err(procerion_i18n::format(
                "The service {} is not built for {}",
                &[&self.id, platform],
            ));
        }
        Ok((folder, program))
    }
    fn resolve(&self, relative: &str) -> Result<PathBuf, String> {
        let relative = Path::new(relative);
        if relative.as_os_str().is_empty()
            || !relative
                .components()
                .all(|p| matches!(p, Component::Normal(_)))
        {
            return Err(procerion_i18n::tr("The program path must be relative and inside the package").into());
        }
        let root = self
            .directory
            .canonicalize()
            .map_err(|_| procerion_i18n::tr("The package folder does not exist"))?;
        let binary = root
            .join(relative)
            .canonicalize()
            .map_err(|_| {
                procerion_i18n::format(
                    "The program {} is missing in {}. Install the package again, or build it.",
                    &[&relative.display().to_string(), &self.directory.display().to_string()],
                )
            })?;
        if !binary.starts_with(&root) || !binary.is_file() {
            return Err(procerion_i18n::tr("Invalid program path").into());
        }
        Ok(binary)
    }
    /// The toolchain name, when the package declares one.
    pub fn toolchain(&self) -> Option<&str> {
        self.build.as_ref().map(|build| build.toolchain.as_str())
    }
    pub fn runtime_io(&self, protocol: &str) -> bool {
        self.build
            .as_ref()
            .is_some_and(|build| build.runtime_io.iter().any(|p| p == protocol))
    }
    pub fn parse(text: &str) -> Result<Self, String> {
        let package: Self = toml::from_str(text).map_err(|e| e.to_string())?;
        if package.schema_version != 1 || !["runtime", "integration", "service", "tools"].contains(&package.kind.as_str()) {
            return Err(procerion_i18n::tr("Unknown package schema or package type").into());
        }
        if let Some(build) = &package.build {
            if package.kind != "runtime"
                || !identifier(&build.toolchain)
                || build.runtime_io.len() > 16
                || !build.runtime_io.iter().all(|p| identifier(p))
            {
                return Err(procerion_i18n::tr("[build] requires a runtime package, a valid toolchain and valid runtime_io names").into());
            }
        }
        if (package.kind == "integration") != (package.status == PackageStatus::IntegrationReady)
            || (package.kind == "integration" && (package.build.is_some()
                || package.devices.iter().any(|d| d.support != ModelSupport::EngineeringIntegration
                    || !d.editor.languages.is_empty() || !d.editor.objects.is_empty() || !d.editor.fbd_blocks.is_empty()))) {
            return Err("Engineering integrations must declare integration-ready status and no program capabilities".into());
        }
        if (package.kind == "service")
            != (package.status == PackageStatus::ServiceReady && package.service.is_some())
            || (package.kind == "service"
                && (package.build.is_some()
                    || !package.devices.is_empty()
                    || !package.executables.is_empty()
                    || package.service.as_ref().is_some_and(|s| {
                        s.program.is_empty()
                            || s.setup.as_ref().is_some_and(|t| !t.valid())
                            || !s.program.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
                    })))
        {
            return Err(procerion_i18n::tr("A service package needs service-ready status and [service] with its program, and has no devices, adapter or build").into());
        }
        if (package.kind == "tools") != (package.status == PackageStatus::ToolsReady)
            || (package.kind == "tools"
                && (package.build.is_some()
                    || !package.devices.is_empty()
                    || !package.executables.is_empty()
                    || package.service.is_some()
                    || package.tools.is_empty()
                    || package.tools.iter().any(|t| t.scope == ToolScope::Device)))
        {
            return Err(procerion_i18n::tr("A tools package needs tools-ready status and project tools, and has no devices, adapter, build or service").into());
        }
        if !valid_texts(&package.i18n)
            || package.devices.iter().any(|d| !valid_texts(&d.i18n))
            || package.tools.iter().any(|t| !valid_texts(&t.i18n))
        {
            return Err(procerion_i18n::tr("Invalid language texts in the package (i18n)").into());
        }
        let mut tool_ids = std::collections::HashSet::new();
        for tool in &package.tools {
            tool.validate(&package.devices)?;
            if !tool_ids.insert(&tool.id) {
                return Err(procerion_i18n::format("Duplicate tool in the package: {}", &[&(tool.id).to_string()]));
            }
        }
        if package.id.is_empty()
            || !package
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            || package.name.trim().is_empty()
            || package.version.trim().is_empty()
        {
            return Err(procerion_i18n::tr("The package has no valid ID, name or version").into());
        }
        let mut ids = std::collections::HashSet::new();
        for model in &package.devices {
            if model.id.is_empty()
                || model.name.trim().is_empty()
                || model.vendor.trim().is_empty()
                || model.category.trim().is_empty()
                || model.version.trim().is_empty()
                || !ids.insert((&model.id, &model.version))
            {
                return Err(procerion_i18n::tr("Incomplete or duplicate device model in the package").into());
            }
        }
        Ok(package)
    }
}

/// The user's own package folder: `PROCERION_PACKAGES`, else Documents/Procerion/Packages in
/// the home folder. Studio installs packages there, beside the ones that come with it.
pub fn user_packages_folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("PROCERION_PACKAGES").filter(|f| !f.is_empty()) {
        return Some(folder.into());
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Documents").join("Procerion").join("Packages"))
}

#[derive(Default)]
pub struct RuntimeCatalog {
    pub packages: Vec<RuntimePackage>,
    pub warnings: Vec<String>,
}
impl RuntimeCatalog {
    pub fn models(&self) -> Vec<AvailableModel> {
        self.packages
            .iter()
            .filter(|p| p.status == PackageStatus::AdapterReady || p.status == PackageStatus::IntegrationReady)
            .flat_map(|p| {
                p.devices.iter().map(move |model| AvailableModel {
                    package: p.clone(),
                    model: model.clone(),
                })
            })
            .collect()
    }
    /// Reads several package folders in order, for example the packages that come with Studio
    /// and then the user's own. A package whose ID an earlier folder already has is left out
    /// with a warning, so a package cannot replace one that came before it.
    pub fn discover_all(roots: &[PathBuf]) -> Self {
        let mut catalog = Self::default();
        for root in roots {
            let found = Self::discover(root);
            catalog.warnings.extend(found.warnings);
            for package in found.packages {
                match catalog.packages.iter().find(|p| p.id == package.id) {
                    Some(first) => catalog.warnings.push(procerion_i18n::format(
                        "{} in {} is left out: the same package ID is in {}",
                        &[
                            &package.id,
                            &package.directory.display().to_string(),
                            &first.directory.display().to_string(),
                        ],
                    )),
                    None => catalog.packages.push(package),
                }
            }
        }
        catalog
    }
    pub fn discover(root: &Path) -> Self {
        let mut catalog = Self::default();
        if !root.exists() {
            return catalog;
        }
        let dirs = match fs::read_dir(root) {
            Ok(dirs) => dirs,
            Err(e) => {
                catalog.warnings.push(e.to_string());
                return catalog;
            }
        };
        let mut files = Vec::new();
        for entry in dirs {
            match entry {
                Ok(e)
                    if !e.file_name().to_string_lossy().starts_with('.')
                        && e.path().join("package.toml").is_file() =>
                {
                    files.push(e.path().join("package.toml"))
                }
                Ok(_) => {}
                Err(e) => catalog.warnings.push(e.to_string()),
            }
        }
        files.sort();
        for file in files {
            match read_limited(&file).and_then(|text| RuntimePackage::parse(&text)) {
                Ok(mut package) => {
                    package.directory = file.parent().unwrap().to_owned();
                    if catalog.packages.iter().any(|p| p.id == package.id) {
                        catalog
                            .warnings
                            .push(procerion_i18n::format("Duplicate package ID: {}", &[&(package.id).to_string()]));
                    } else {
                        catalog.packages.push(package);
                    }
                }
                Err(e) => catalog.warnings.push(format!("{}: {e}", file.display())),
            }
        }
        catalog
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceIdentity {
    pub device_type: String,
    pub id: String,
    pub version: String,
    pub name: String,
    pub vendor: String,
}
#[derive(Clone, Debug)]
pub struct ImportReport {
    pub format: String,
    pub devices: Vec<DeviceIdentity>,
    pub warnings: Vec<String>,
    // Keep the untouched source for a future persistent, content-addressed repository.
    pub original: String,
}
impl ImportReport {
    // Imported metadata must never confer compiler, driver or deployment capabilities.
    pub fn allows_deploy(&self) -> bool {
        false
    }
}

pub trait DeviceImporter: Send + Sync {
    fn id(&self) -> &str;
    fn inspect(&self, text: &str) -> Result<ImportReport, String>;
}
#[derive(Default)]
pub struct ImporterRegistry {
    importers: Vec<Box<dyn DeviceImporter>>,
}
impl ImporterRegistry {
    pub fn register(&mut self, importer: Box<dyn DeviceImporter>) -> Result<(), String> {
        if self.importers.iter().any(|p| p.id() == importer.id()) {
            return Err(procerion_i18n::tr("The importer is already registered").into());
        }
        self.importers.push(importer);
        Ok(())
    }
    pub fn inspect_file(&self, importer_id: &str, path: &Path) -> Result<ImportReport, String> {
        let importer = self
            .importers
            .iter()
            .find(|p| p.id() == importer_id)
            .ok_or(procerion_i18n::tr("Unknown importer"))?;
        importer.inspect(&read_limited(path)?)
    }
}

pub struct CodesysMetadataImporter;
impl DeviceImporter for CodesysMetadataImporter {
    fn id(&self) -> &str {
        "codesys-devdesc-metadata-v1"
    }
    fn inspect(&self, text: &str) -> Result<ImportReport, String> {
        if text.len() as u64 > MAX_FILE_BYTES {
            return Err(procerion_i18n::tr("The file exceeds the 2 MiB limit").into());
        }
        let mut reader = Reader::from_str(text);
        let mut stack: Vec<String> = Vec::new();
        let mut field = String::new();
        let mut current: Option<DeviceIdentity> = None;
        let mut devices = Vec::new();
        let mut root_seen = false;
        let mut has_references = false;
        loop {
            match reader
                .read_event()
                .map_err(|e| procerion_i18n::format("Invalid XML: {}", &[&e.to_string()]))?
            {
                Event::Start(e) => {
                    let name = String::from_utf8(e.local_name().as_ref().to_vec())
                        .map_err(|e| e.to_string())?;
                    if stack.is_empty() {
                        if root_seen || name != "DeviceDescription" {
                            return Err(procerion_i18n::tr("Expects one CODESYS DeviceDescription root").into());
                        }
                        root_seen = true;
                    }
                    stack.push(name);
                    if stack.len() > 64 {
                        return Err(procerion_i18n::tr("The XML is nested too deeply").into());
                    }
                    if stack == ["DeviceDescription", "Device"] {
                        current = Some(DeviceIdentity {
                            device_type: String::new(),
                            id: String::new(),
                            version: String::new(),
                            name: String::new(),
                            vendor: String::new(),
                        });
                    }
                    if stack.len() == 2 && stack[1] == "Files" {
                        has_references = true;
                    }
                    field.clear();
                }
                Event::Text(e) => {
                    let value = e.decode().map_err(|e| e.to_string())?;
                    if stack.is_empty() && !value.trim().is_empty() {
                        return Err(procerion_i18n::tr("Text outside the XML root").into());
                    }
                    field.push_str(&value);
                }
                Event::CData(e) => {
                    if stack.is_empty() {
                        return Err(procerion_i18n::tr("CDATA outside the XML root").into());
                    }
                    field.push_str(&e.decode().map_err(|e| e.to_string())?);
                }
                Event::GeneralRef(e) => {
                    if stack.is_empty() {
                        return Err(procerion_i18n::tr("Entity outside the XML root").into());
                    }
                    let entity = format!("&{};", e.decode().map_err(|e| e.to_string())?);
                    field.push_str(
                        &quick_xml::escape::unescape(&entity)
                            .map_err(|e| procerion_i18n::format("Unknown XML entity: {}", &[&e.to_string()]))?,
                    );
                }
                Event::End(_) => {
                    if let Some(device) = current.as_mut() {
                        let path = stack.iter().map(String::as_str).collect::<Vec<_>>();
                        let slot = match path.as_slice() {
                            ["DeviceDescription", "Device", "DeviceIdentification", "Type"] => {
                                Some(&mut device.device_type)
                            }
                            ["DeviceDescription", "Device", "DeviceIdentification", "Id"] => {
                                Some(&mut device.id)
                            }
                            ["DeviceDescription", "Device", "DeviceIdentification", "Version"] => {
                                Some(&mut device.version)
                            }
                            ["DeviceDescription", "Device", "DeviceInfo", "Name"] => {
                                Some(&mut device.name)
                            }
                            ["DeviceDescription", "Device", "DeviceInfo", "Vendor"] => {
                                Some(&mut device.vendor)
                            }
                            _ => None,
                        };
                        if let Some(slot) = slot {
                            if !slot.is_empty() {
                                return Err(procerion_i18n::tr("Duplicate metadata field in the device description").into());
                            }
                            *slot = field.trim().into();
                        }
                    }
                    if stack == ["DeviceDescription", "Device"] {
                        let device = current.take().unwrap();
                        if device.device_type.is_empty()
                            || device.id.is_empty()
                            || device.version.is_empty()
                        {
                            return Err(procerion_i18n::tr("DeviceIdentification requires Type, Id and Version").into());
                        }
                        if devices.iter().any(|d: &DeviceIdentity| {
                            d.device_type == device.device_type
                                && d.id == device.id
                                && d.version == device.version
                        }) {
                            return Err(procerion_i18n::tr("Duplicate device identity in the file").into());
                        }
                        devices.push(device);
                    }
                    if stack.pop().is_none() {
                        return Err(procerion_i18n::tr("Unexpected end of XML").into());
                    }
                    field.clear();
                }
                Event::Empty(e) => {
                    if stack.is_empty() {
                        return Err(procerion_i18n::tr("An empty or extra XML root is not supported").into());
                    }
                    if e.local_name().as_ref() == b"Files" {
                        has_references = true;
                    }
                }
                Event::DocType(_) => return Err(procerion_i18n::tr("DTDs and external entities are not supported").into()),
                Event::Eof => break,
                _ => {}
            }
        }
        if !root_seen || !stack.is_empty() || devices.is_empty() {
            return Err(procerion_i18n::tr("No complete device description").into());
        }
        let mut warnings = vec![procerion_i18n::tr("Metadata only: no XSD validation, I/O mapping, driver, compiler or runtime is installed.").into(),
            procerion_i18n::tr("Text references/localization and vendor extensions are not interpreted.").into()];
        if has_references {
            warnings.push(
                procerion_i18n::tr("The Files section exists. Referenced files are not opened or imported.").into(),
            );
        }
        Ok(ImportReport {
            format: "CODESYS devdesc · metadata".into(),
            devices,
            warnings,
            original: text.into(),
        })
    }
}

#[derive(Default)]
pub struct DeviceCatalog {
    pub reports: Vec<ImportReport>,
}
impl DeviceCatalog {
    pub fn add(&mut self, report: ImportReport) -> Result<(), String> {
        for device in &report.devices {
            for old in &self.reports {
                if old.devices.iter().any(|d| {
                    d.device_type == device.device_type
                        && d.id == device.id
                        && d.version == device.version
                }) {
                    return Err(
                        procerion_i18n::tr("The identity already exists in the session's catalog; nothing was overwritten")
                            .into(),
                    );
                }
            }
        }
        self.reports.push(report);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    /// Every text the crate translates has a row in its catalog, and the catalog is valid.
    #[test]
    fn every_translated_text_has_a_catalog_row() {
        procerion_i18n::validate(super::CATALOG).unwrap();
        let mut missing = Vec::new();
        for source in [include_str!("lib.rs"), include_str!("local_package.rs"), include_str!("device_library.rs")] {
            missing.extend(procerion_i18n::missing_rows(super::CATALOG, source));
        }
        assert!(missing.is_empty(), "texts without a catalog row: {missing:?}");
    }
    #[test]
    fn tools_are_validated_and_fill_in_only_known_placeholders() {
        let base = "schema_version = 1
id = \"org.example.tool\"
name = \"Tool\"
version = \"0.1.0\"
kind = \"integration\"
status = \"integration-ready\"
[[devices]]
id = \"box\"
name = \"Box\"
vendor = \"V\"
category = \"C\"
version = \"1\"
description = \"\"
support = \"engineering-integration\"
default_endpoint = \"10.0.0.1\"
";
        let tool = |body: &str| format!("{base}[[tools]]
id = \"admin\"
name = \"Admin\"
{body}");
        let package = super::RuntimePackage::parse(&tool("models = [\"box\"]
arguments = [\"--endpoint\", \"{endpoint}\", \"--name={device}\", \"--language\", \"{language}\"]
[tools.executables]
windows = \"bin/admin.exe\"
")).unwrap();
        assert!(!package.programmable());
        let found: Vec<_> = package.tools_for("box").collect();
        assert_eq!(found.len(), 1);
        assert_eq!(package.tools_for("other").count(), 0);
        let context = super::ToolContext { endpoint: "10.0.0.9".into(), device: "Box_1".into(), project: String::new(), language: "nb".into(), ..Default::default() };
        assert_eq!(found[0].command_arguments(&context), ["--endpoint", "10.0.0.9", "--name=Box_1", "--language", "nb"]);
        assert!(package.tool_executable(found[0]).is_err());
        for bad in ["arguments = [\"{password}\"]
", "arguments = [\"{endpoint\"]
", "models = [\"other\"]
", "[tools.executables]
plan9 = \"x\"
"] {
            assert!(super::RuntimePackage::parse(&tool(bad)).is_err(), "{bad}");
        }
        assert!(super::RuntimePackage::parse(&format!("{}[[tools]]
id = \"admin\"
name = \"Again\"
", tool(""))).is_err());
    }
    #[test]
    fn a_design_tool_reads_a_file_and_writes_another() {
        let package = |tool: &str| format!("schema_version = 1\nid = \"org.example.ecad\"\nname = \"ECAD\"\nversion = \"0.1.0\"\nkind = \"tools\"\nstatus = \"tools-ready\"\n[[tools]]\nid = \"read\"\nname = \"ECAD\"\n{tool}");
        let good = "scope = \"design\"\nfiles = [\"oec\"]\narguments = [\"--input\", \"{input}\", \"--output\", \"{output}\"]\n";
        let parsed = super::RuntimePackage::parse(&package(good)).unwrap();
        assert_eq!(parsed.design_tools().count(), 1);
        assert_eq!(parsed.project_tools().count(), 0);
        let context = super::ToolContext { input: "a b.oec".into(), output: "d.json".into(), ..Default::default() };
        assert_eq!(parsed.tools[0].command_arguments(&context), ["--input", "a b.oec", "--output", "d.json"]);
        for bad in [
            "scope = \"design\"\narguments = [\"{input}\", \"{output}\"]\n",
            "scope = \"design\"\nfiles = [\"oec\"]\narguments = [\"{input}\"]\n",
            "scope = \"design\"\nfiles = [\"*.oec\"]\narguments = [\"{input}\", \"{output}\"]\n",
            "scope = \"design\"\nfiles = [\"oec\"]\nfolders = [\"other\"]\narguments = [\"{input}\", \"{output}\"]\n",
            "scope = \"project\"\nfiles = [\"oec\"]\narguments = [\"{data}\"]\n",
            "scope = \"project\"\narguments = [\"{data}\", \"{input}\"]\n",
        ] {
            assert!(super::RuntimePackage::parse(&package(bad)).is_err(), "{bad}");
        }
    }
    #[test]
    fn an_analysis_tool_belongs_to_the_scope_and_no_device() {
        let package = |tool: &str| format!("schema_version = 1\nid = \"org.example.power\"\nname = \"Power\"\nversion = \"0.1.0\"\nkind = \"tools\"\nstatus = \"tools-ready\"\n[[tools]]\nid = \"power\"\nname = \"Power\"\nscope = \"analysis\"\n{tool}");
        let parsed = super::RuntimePackage::parse(&package("")).unwrap();
        assert_eq!(parsed.analysis_tools().count(), 1);
        assert_eq!(parsed.instrument_tools().count(), 0);
        let instrument = super::RuntimePackage::parse(&package("").replace("\"analysis\"", "\"instrument\"")).unwrap();
        assert_eq!((instrument.instrument_tools().count(), instrument.analysis_tools().count()), (1, 0));
        assert!(super::RuntimePackage::parse(&package("models = [\"box\"]\n").replace("\"analysis\"", "\"instrument\"")).is_err());
        assert_eq!(parsed.tools_for("box").count() + parsed.project_tools().count() + parsed.design_tools().count(), 0);
        for bad in ["models = [\"box\"]\n", "files = [\"csv\"]\n", "arguments = [\"{data}\"]\n", "arguments = [\"{input}\"]\n"] {
            assert!(super::RuntimePackage::parse(&package(bad)).is_err(), "{bad}");
        }
    }
    #[test]
    fn a_tools_package_has_project_tools_with_their_data_folder() {
        let package = |kind: &str, status: &str, tool: &str| format!("schema_version = 1
id = \"org.example.cnc\"
name = \"CNC\"
version = \"0.1.0\"
kind = \"{kind}\"
status = \"{status}\"
[[tools]]
id = \"cnc\"
name = \"CNC\"
{tool}");
        let good = "scope = \"project\"
arguments = [\"--data\", \"{data}\"]
";
        let parsed = super::RuntimePackage::parse(&package("tools", "tools-ready", good)).unwrap();
        assert_eq!(parsed.project_tools().count(), 1);
        let context = super::ToolContext { data: "C:/tmp/x".into(), ..Default::default() };
        assert_eq!(parsed.tools[0].command_arguments(&context), ["--data", "C:/tmp/x"]);
        // A project tool must get its folder, a device tool cannot, and a tools package has
        // nothing but project tools.
        for (kind, status, tool) in [
            ("tools", "tools-ready", "scope = \"project\"
"),
            ("tools", "tools-ready", "arguments = [\"{data}\"]
"),
            ("tools", "integration-ready", good),
            ("integration", "tools-ready", good),
        ] {
            assert!(super::RuntimePackage::parse(&package(kind, status, tool)).is_err(), "{kind} {tool}");
        }
    }
    #[test]
    fn the_shipped_packages_describe_every_model_in_all_studio_languages() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = super::RuntimeCatalog::discover(&root);
        assert!(catalog.warnings.is_empty(), "{:?}", catalog.warnings);
        assert!(catalog.packages.len() >= 2);
        for package in &catalog.packages {
            for language in ["nb", "de", "fr"] {
                for model in &package.devices {
                    let text = model.i18n.get(language).unwrap_or_else(|| panic!("{} {language}", model.id));
                    assert!(text.description.is_some(), "{} {language}", model.id);
                }
                for tool in &package.tools {
                    assert!(tool.i18n.contains_key(language), "{} {language}", tool.id);
                }
            }
        }
    }
    #[test]
    fn texts_in_other_languages_fall_back_to_the_packages_own() {
        let text = "schema_version = 1\nid = \"org.example.texts\"\nname = \"Example\"\nversion = \"1\"\nkind = \"runtime\"\nstatus = \"planned\"\n[i18n.nb]\nname = \"Eksempel\"\n[[devices]]\nid = \"box\"\nname = \"Box\"\nvendor = \"V\"\ncategory = \"Test environment\"\nversion = \"1\"\ndescription = \"For testing.\"\nsupport = \"control-adapter\"\ndefault_endpoint = \"x\"\n[devices.i18n.nb]\ncategory = \"Testmiljø\"\ndescription = \"For testing.\"\n[devices.i18n.de]\ncategory = \"Testumgebung\"\n";
        let package = super::RuntimePackage::parse(text).unwrap();
        let model = &package.devices[0];
        assert_eq!(package.name_in("nb"), "Eksempel");
        assert_eq!(package.name_in("fr"), "Example");
        assert_eq!(model.category_in("nb"), "Testmiljø");
        assert_eq!(model.category_in("de"), "Testumgebung");
        assert_eq!(model.description_in("de"), "For testing.");
        assert_eq!(model.name_in("nb"), "Box");
        assert!(super::RuntimePackage::parse(&text.replace("[devices.i18n.de]", "[devices.i18n.DE]")).is_err());
    }
    #[test]
    fn a_later_package_folder_cannot_replace_a_package_of_an_earlier_one() {
        let base = std::env::temp_dir().join(format!("procerion-package-roots-{}", std::process::id()));
        let text = include_str!("../../../examples/packages/integration-example/package.toml");
        let (built_in, user) = (base.join("built-in"), base.join("user"));
        for (root, folder) in [(&built_in, "a"), (&user, "b")] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
            std::fs::write(root.join(folder).join("package.toml"), text).unwrap();
        }
        let other = text.replace("org.example.integration", "org.example.other");
        std::fs::create_dir_all(user.join("c")).unwrap();
        std::fs::write(user.join("c/package.toml"), other).unwrap();
        let catalog = super::RuntimeCatalog::discover_all(&[built_in.clone(), user.clone(), base.join("missing")]);
        let ids: Vec<_> = catalog.packages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["org.example.integration", "org.example.other"]);
        assert!(catalog.packages[0].directory.starts_with(&built_in));
        assert_eq!(catalog.warnings.len(), 1, "{:?}", catalog.warnings);
        std::fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn an_integration_package_exposes_no_program_or_executable_capability() {
        let text=include_str!("../../../examples/packages/integration-example/package.toml");
        let package=super::RuntimePackage::parse(text).unwrap();
        assert!(package.toolchain().is_none());
        assert!(package.devices[0].editor.languages.is_empty());
        assert!(super::RuntimePackage::parse(&format!("{text}\n[devices.editor]\nlanguages = [\"st\"]\n")).is_err());
        let catalog=super::RuntimeCatalog {packages:vec![package],warnings:vec![]};
        assert_eq!(catalog.models()[0].model.id,"example-controller");
    }
    use super::*;
    const XML: &str = include_str!("../../../examples/devices/demo.devdesc.xml");
    #[test]
    fn metadata_import_is_passive_and_preserves_original() {
        let report = CodesysMetadataImporter.inspect(XML).unwrap();
        assert_eq!(report.devices[0].name, "Demo & controller");
        assert_eq!(report.devices[0].version, "1.0.0.0");
        assert_eq!(report.original, XML);
        assert!(!report.allows_deploy());
        assert!(report
            .warnings
            .iter()
            .any(|w| w.contains("Referenced files")));
    }
    #[test]
    fn invalid_and_hostile_descriptions_are_rejected() {
        for bad in [
            "<DeviceDescription>",
            "<other/>",
            "<!DOCTYPE DeviceDescription [<!ENTITY x SYSTEM 'file:///test'>]><DeviceDescription/>",
        ] {
            assert!(CodesysMetadataImporter.inspect(bad).is_err());
        }
        assert!(CodesysMetadataImporter
            .inspect(&XML.replace("</Id>", "</Wrong>"))
            .is_err());
        assert!(CodesysMetadataImporter
            .inspect(&format!("{XML}<other/>"))
            .is_err());
        assert!(CodesysMetadataImporter
            .inspect(&XML.replace("<Id>0000 0001</Id>", ""))
            .is_err());
    }
    #[test]
    fn catalog_never_overwrites_an_existing_identity() {
        let mut catalog = DeviceCatalog::default();
        catalog
            .add(CodesysMetadataImporter.inspect(XML).unwrap())
            .unwrap();
        assert!(catalog
            .add(CodesysMetadataImporter.inspect(XML).unwrap())
            .is_err());
        assert_eq!(catalog.reports.len(), 1);
    }
    #[test]
    fn runtime_packages_are_data_not_executables() {
        let text = "schema_version = 1\nid = \"org.example.planned\"\nname = \"Planned\"\nversion = \"0.1.0\"\nkind = \"runtime\"\nstatus = \"planned\"\nlibraries = []\n";
        assert_eq!(
            RuntimePackage::parse(text).unwrap().status,
            PackageStatus::Planned
        );
        let runtime = RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.runtime/package.toml"
        ))
        .unwrap();
        assert_eq!(runtime.status, PackageStatus::AdapterReady);
        assert_eq!(runtime.toolchain(), Some("procerion-strucpp"));
        assert!(!runtime.runtime_io("modbus"), "no runtime I/O in the build yet");
        assert!(runtime.devices.iter().all(|d| d.support == ModelSupport::ControlAdapter));
        assert!(RuntimePackage::parse(&format!("{text}\nexecutable='do-not-run'")).is_err());
        assert!(
            RuntimeCatalog::discover(Path::new("/nonexistent-procerion-package-directory"))
                .packages
                .is_empty()
        );
    }
    #[test]
    fn importer_registration_and_size_limits_are_enforced() {
        let mut registry = ImporterRegistry::default();
        registry
            .register(Box::new(CodesysMetadataImporter))
            .unwrap();
        assert!(registry
            .register(Box::new(CodesysMetadataImporter))
            .is_err());
        assert!(registry
            .inspect_file("missing-importer", Path::new("not-read"))
            .is_err());
        assert!(CodesysMetadataImporter
            .inspect(&" ".repeat(MAX_FILE_BYTES as usize + 1))
            .is_err());
    }

    #[test]
    fn packages_are_discovered_from_files_without_runtime_code() {
        let root = std::env::temp_dir().join(format!("procerion-catalog-{}", std::process::id()));
        let dir = root.join("external");
        fs::create_dir_all(&dir).unwrap();
        let manifest = dir.join("package.toml");
        fs::write(&manifest, "schema_version=1\nid='thirdparty.softplc'\nname='External runtime'\nversion='2.0'\nkind='runtime'\nstatus='metadata-only'\n").unwrap();
        let catalog = RuntimeCatalog::discover(&root);
        assert!(catalog.warnings.is_empty());
        assert_eq!(catalog.packages[0].id, "thirdparty.softplc");
        fs::remove_file(manifest).unwrap();
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(&root).unwrap();
        assert!(RuntimeCatalog::discover(&root).packages.is_empty());
    }

    /// The package was updated while the program that read it is open.
    #[test]
    fn the_adapter_of_an_updated_package_is_found_without_a_restart() {
        let root = std::env::temp_dir().join(format!("procerion-renewed-{}", std::process::id()));
        fs::create_dir_all(root.join("bin")).unwrap();
        let manifest = include_str!("../../../packages/org.procerion.openplc/package.toml");
        let mut package = RuntimePackage::parse(manifest).unwrap();
        package.directory = root.clone();
        let now = package.executables[std::env::consts::OS].clone();
        package.executables.insert(std::env::consts::OS.into(), "bin/older.exe".into());
        fs::write(root.join("package.toml"), manifest).unwrap();
        assert!(package.executable().unwrap_err().contains("older.exe"));
        fs::write(root.join(&now), "x").unwrap();
        assert!(package.executable().unwrap().ends_with(&now));
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn adapter_executables_cannot_escape_the_package_root() {
        let mut package = RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        package
            .executables
            .insert(std::env::consts::OS.into(), "../outside.exe".into());
        assert!(package.executable().unwrap_err().contains("relativ"));
    }
    #[test]
    fn device_models_come_from_packages_and_filter_by_vendor_and_words() {
        let package = RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        let catalog = RuntimeCatalog {
            packages: vec![package],
            warnings: vec![],
        };
        let models = catalog.models();
        assert_eq!(models.len(), 2);
        assert_eq!(
            models
                .iter()
                .filter(|m| m.matches("openplc", Some("OpenPLC")))
                .count(),
            1
        );
        assert_eq!(
            models
                .iter()
                .filter(|m| m.matches("API TESTSERVER", None))
                .count(),
            1
        );
        assert!(!models[0].matches("not-present", None));
        assert!(models.iter().all(|m| !m.matches("", Some("WAGO"))));
    }
    #[test]
    fn build_support_is_declared_by_the_package_not_its_id() {
        let package = RuntimePackage::parse(include_str!(
            "../../../packages/org.procerion.openplc/package.toml"
        ))
        .unwrap();
        assert_eq!(package.toolchain(), Some("openplc-v4"));
        assert!(package.runtime_io("modbus"));
        assert!(!package.runtime_io("profinet"));
        let base = "schema_version=1\nid='x.rt'\nname='X'\nversion='1'\n\
                    kind='runtime'\nstatus='metadata-only'\n";
        let other =
            RuntimePackage::parse(&format!("{base}[build]\ntoolchain='openplc-v4'\n")).unwrap();
        assert_eq!(other.toolchain(), Some("openplc-v4"));
        assert!(!other.runtime_io("modbus"));
        assert_eq!(RuntimePackage::parse(base).unwrap().toolchain(), None);
        for bad in [
            "toolchain=''",
            "toolchain='Open PLC'",
            "toolchain='a'\nruntime_io=['Mod bus']",
            "toolchain='a'\nscript='x.ps1'",
        ] {
            let text = format!("{base}[build]\n{bad}\n");
            assert!(RuntimePackage::parse(&text).is_err(), "{bad}");
        }
        let integration = "schema_version=1\nid='x.int'\nname='X'\nversion='1'\n\
                           kind='integration'\nstatus='integration-ready'\n[build]\ntoolchain='a'\n";
        assert!(RuntimePackage::parse(integration).is_err());
    }
    #[test]
    fn a_setup_tool_may_offer_a_command_on_a_variable() {
        let base = "schema_version=1\nid='org.example.weather'\nname='Weather'\nversion='0.1.0'\n\
                    kind='service'\nstatus='service-ready'\n[service]\nprogram='weather'\n\
                    [service.setup]\nexecutables={windows='bin/setup/w.exe'}\n\
                    arguments=['--setup','{setup}']\nbuild_arguments=['--build','{setup}']\n";
        let plain = RuntimePackage::parse(base).unwrap();
        assert!(plain.service.unwrap().setup.unwrap().offer.is_none());
        let text = format!(
            "{base}[service.setup.offer]\nlabel='Show in Weather'\ntypes=['REAL','BOOL','STRING']\n\
             [service.setup.offer.i18n]\nnb='Vis i Weather'\n"
        );
        let package = RuntimePackage::parse(&text).unwrap();
        let offer = package.service.unwrap().setup.unwrap().offer.unwrap();
        assert_eq!(offer.label_in("nb"), "Vis i Weather");
        assert_eq!(offer.label_in("de"), "Show in Weather");
        assert!(offer.takes("real") && offer.takes("STRING[80]") && offer.takes(""));
        assert!(!offer.takes("FB_PI") && !offer.takes("DINT"));
        let empty = format!("{base}[service.setup.offer]\nlabel=' '\n");
        assert!(RuntimePackage::parse(&empty).is_err());
    }
    #[test]
    fn an_engineering_extension_names_the_settings_files_it_reads() {
        let text = include_str!("../../../examples/packages/device-settings-example/package.toml");
        let package = RuntimePackage::parse(text).unwrap();
        let tool = package.engineering_tools().next().unwrap();
        assert_eq!((tool.settings[0].name_in("nb"), tool.settings[0].files[0].as_str()), ("Eksempelvern (EX-50)", "relay"));
        assert_eq!(package.project_tools().count() + package.analysis_tools().count(), 0);
        // Only such an extension is asked to read them.
        assert!(RuntimePackage::parse(&text.replace("scope = \"engineering\"", "scope = \"analysis\"")).is_err());
        assert!(RuntimePackage::parse(&text.replace("files = [\"relay\"]", "files = []")).is_err());
    }
    #[test]
    fn dynamic_timer_pt_is_explicit_and_requires_the_base_timer() {
        let legacy:EditorCapabilities=toml::from_str("fbd_blocks=['ton','tof','tp']").unwrap();assert!(!legacy.dynamic_timer_pt("ton"));
        let explicit:EditorCapabilities=toml::from_str("fbd_blocks=['ton']\nfbd_dynamic_timer_pt=['ton','tof','ctud']").unwrap();assert!(explicit.dynamic_timer_pt("ton"));assert!(!explicit.dynamic_timer_pt("tof"));assert!(!explicit.dynamic_timer_pt("ctud"));
    }
    #[test]
    fn ld_blocks_override_legacy_fbd_fallback_without_exposing_fbd_features() {
        let legacy:EditorCapabilities=toml::from_str("fbd_blocks = ['ctu', 'ctd']").unwrap();
        assert!(legacy.ld_block("ctu"));assert!(!legacy.ld_block("ctud"));assert!(legacy.ld_blocks.is_none());
        let empty:EditorCapabilities=toml::from_str("fbd_blocks = ['ctu']\nld_blocks = []").unwrap();assert!(!empty.ld_block("ctu"));
        let explicit:EditorCapabilities=toml::from_str("fbd_blocks = ['ctu']\nld_blocks = ['ctud']").unwrap();
        assert!(explicit.ld_block("ctud"));assert!(!explicit.ld_block("ctu"));assert!(!explicit.fbd_blocks.iter().any(|kind|kind=="ctud"));
    }

}
