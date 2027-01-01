//! Opening CODESYS V3 projects (`.project`) through the user's own CODESYS installation.
//!
//! The project file format is not public, so Studio does not read it. It copies the project
//! to a work folder and runs CODESYS without a window with `codesys_export.py`, which writes
//! the project's own objects as JSON: POU, GVL and DUT text, tasks, the device tree with its
//! parameters and the library references. The project is never saved, and library contents
//! are never opened. The JSON is then turned into Studio objects and a report of what was
//! not carried over (graphical bodies, actions, properties, WAGO library blocks, tasks and
//! Modbus channels).
use crate::objects::{Kind, Language};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// The export script, run inside CODESYS.
pub const SCRIPT: &str = include_str!("codesys_export.py");
/// The JSON format the script writes.
pub const FORMAT: u32 = 1;
/// How long one CODESYS run may take.
pub const TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installation {
    /// For example "CODESYS V3.5 SP22 Patch 1" (the profile name).
    pub profile: String,
    pub exe: PathBuf,
}

/// CODESYS installations under Program Files, newest profile first.
pub fn installations() -> Vec<Installation> {
    let roots: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    installations_in(&roots)
}

pub fn installations_in(roots: &[PathBuf]) -> Vec<Installation> {
    let mut found = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.to_ascii_uppercase().starts_with("CODESYS") {
                continue;
            }
            for base in [entry.path().join("CODESYS"), entry.path()] {
                let exe = base.join("Common").join("CODESYS.exe");
                if !exe.is_file() {
                    continue;
                }
                let Ok(profiles) = std::fs::read_dir(base.join("Profiles")) else {
                    continue;
                };
                for profile in profiles.flatten() {
                    let file = profile.file_name().to_string_lossy().to_string();
                    if let Some(profile) = file.strip_suffix(".profile.xml") {
                        let installation = Installation {
                            profile: profile.to_owned(),
                            exe: exe.clone(),
                        };
                        if !found.contains(&installation) {
                            found.push(installation);
                        }
                    }
                }
            }
        }
    }
    found.sort_by_key(|i| std::cmp::Reverse(version_key(&i.profile)));
    found
}

/// "CODESYS V3.5 SP22 Patch 1" → [3, 5, 22, 1] for ordering.
fn version_key(profile: &str) -> Vec<u32> {
    profile
        .split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect()
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Export {
    pub format: u32,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub objects: Vec<Object>,
    #[serde(default)]
    pub tasks: Vec<Task>,
    #[serde(default)]
    pub devices: Vec<Device>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Object {
    pub name: String,
    pub parent: Option<usize>,
    pub path: String,
    #[serde(default)]
    pub declaration: Option<String>,
    #[serde(default)]
    pub implementation: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Task {
    pub name: String,
    pub kind: String,
    pub interval: String,
    pub interval_unit: String,
    pub priority: String,
    #[serde(default)]
    pub pous: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Device {
    pub path: String,
    pub name: String,
    #[serde(default, rename = "type")]
    pub device_type: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Parameter {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Library {
    pub name: String,
    pub namespace: String,
    pub resolution: String,
}

pub fn parse_export(json: &str) -> Result<Export, String> {
    let export: Export = serde_json::from_str(json.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("CODESYS export could not be read: {e}"))?;
    if export.format != FORMAT {
        return Err(format!(
            "CODESYS export format {} is not supported (expected {FORMAT}).",
            export.format
        ));
    }
    if !export.ok {
        return Err(format!(
            "CODESYS could not open the project: {}",
            export.error.as_deref().unwrap_or("unknown error")
        ));
    }
    Ok(export)
}

/// Runs CODESYS on a copy of `project` in `work` and reads the export.
pub fn export(
    installation: &Installation,
    project: &Path,
    work: &Path,
    timeout: Duration,
) -> Result<Export, String> {
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let copy = work.join("in.project");
    std::fs::copy(project, &copy).map_err(|e| format!("{}: {e}", project.display()))?;
    let script = work.join("codesys_export.py");
    std::fs::write(&script, SCRIPT).map_err(|e| format!("{}: {e}", script.display()))?;
    let result = work.join("export.json");
    let _ = std::fs::remove_file(&result);
    let log = work.join("codesys.log");
    run(installation, &script, &log, timeout)?;
    let json = std::fs::read_to_string(&result).map_err(|_| {
        let text = std::fs::read_to_string(&log).unwrap_or_default();
        let tail: Vec<&str> = text.lines().rev().take(4).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        format!(
            "{} gave no export. {}",
            installation.profile,
            if tail.is_empty() {
                "CODESYS wrote nothing.".to_owned()
            } else {
                tail.join(" ")
            }
        )
    })?;
    parse_export(&json)
}

#[cfg(windows)]
fn run(
    installation: &Installation,
    script: &Path,
    log: &Path,
    timeout: Duration,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let out = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    // CODESYS reads `--name="value"` itself; the quotes must reach it unchanged.
    let mut child = std::process::Command::new(&installation.exe)
        .raw_arg(format!("--profile=\"{}\"", installation.profile))
        .arg("--noUI")
        .raw_arg(format!("--runscript=\"{}\"", script.display()))
        .stdin(std::process::Stdio::null())
        .stdout(out)
        .stderr(err)
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| format!("{}: {e}", installation.exe.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} did not finish within {} s.",
                    installation.profile,
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(200)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

#[cfg(not(windows))]
fn run(_: &Installation, _: &Path, _: &Path, _: Duration) -> Result<(), String> {
    Err("CODESYS projects can only be opened on Windows with CODESYS installed.".into())
}

/// Tries each installation until one exports the project.
pub fn export_with_any(
    installations: &[Installation],
    project: &Path,
    timeout: Duration,
) -> Result<(Installation, Export), String> {
    if installations.is_empty() {
        return Err("No CODESYS installation found. Opening a CODESYS project needs CODESYS V3.5 on this PC.".into());
    }
    let mut errors = Vec::new();
    for installation in installations {
        let work = std::env::temp_dir().join(format!(
            "procerion-codesys-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let result = export(installation, project, &work, timeout);
        let _ = std::fs::remove_dir_all(&work);
        match result {
            Ok(export) => return Ok((installation.clone(), export)),
            Err(error) => errors.push(error),
        }
    }
    Err(errors.join("\n"))
}

/// One Studio object made from a CODESYS object.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub name: String,
    pub kind: Kind,
    pub language: Language,
    pub source: String,
    pub declarations: String,
    /// Where it was in the CODESYS project.
    pub path: String,
}

/// A Modbus channel of a Modbus TCP slave in the CODESYS device tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Channel {
    pub name: String,
    pub function: u8,
    pub read_start: u16,
    pub read_count: u16,
    pub write_start: u16,
    pub write_count: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModbusSlave {
    pub name: String,
    pub address: String,
    pub port: u16,
    pub unit: u8,
    pub channels: Vec<Channel>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Conversion {
    pub items: Vec<Item>,
    /// What was not carried over, one line each.
    pub notes: Vec<String>,
    pub tasks: Vec<String>,
    pub libraries: Vec<String>,
    pub devices: Vec<String>,
    pub modbus: Vec<ModbusSlave>,
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Removes lines that hold only a pragma (`{attribute 'qualified_only'}`); returns them.
fn strip_pragmas(text: &str) -> (String, Vec<String>) {
    let mut kept = String::new();
    let mut pragmas = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('{') && trimmed.ends_with('}') && !trimmed[1..].contains('{') {
            pragmas.push(trimmed.to_owned());
        } else {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    (kept, pragmas)
}

/// The text without comments and pragmas, for finding the header.
fn code_only(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut depth = 0;
    while i < chars.len() {
        let next = chars.get(i + 1).copied();
        if chars[i] == '(' && next == Some('*') {
            depth += 1;
            i += 2;
        } else if depth > 0 && chars[i] == '*' && next == Some(')') {
            depth -= 1;
            i += 2;
            out.push(' ');
        } else if depth > 0 {
            i += 1;
        } else if chars[i] == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if chars[i] == '{' {
            while i < chars.len() && chars[i] != '}' {
                i += 1;
            }
            i += 1;
            out.push(' ');
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

const MODIFIERS: [&str; 6] = [
    "PUBLIC",
    "PRIVATE",
    "PROTECTED",
    "INTERNAL",
    "ABSTRACT",
    "FINAL",
];

/// The declaration's keyword (upper case) and name.
pub fn header(declaration: &str) -> Option<(String, String)> {
    let code = code_only(declaration);
    let mut words = code
        .split(|c: char| c.is_whitespace() || c == ':' || c == ';')
        .filter(|w| !w.is_empty());
    let keyword = words.next()?.to_ascii_uppercase();
    let name = words
        .find(|w| !MODIFIERS.contains(&w.to_ascii_uppercase().as_str()))
        .unwrap_or("")
        .to_owned();
    Some((keyword, name))
}

/// The declaration after its header line (the variable sections).
fn after_header(declaration: &str, keyword: &str) -> String {
    let mut lines = declaration.lines();
    let mut rest = String::new();
    for line in lines.by_ref() {
        if line.trim_start().to_ascii_uppercase().starts_with(keyword) {
            break;
        }
    }
    for line in lines {
        rest.push_str(line);
        rest.push('\n');
    }
    rest
}

/// Studio replacements for WAGO library blocks that drive modules.
fn replacement(namespace: &str, name: &str) -> Option<&'static str> {
    let ns = namespace.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    if ns == "wagosysfieldbusmodule" {
        return Some(match name.as_str() {
            "fbmodule_750_643" => "FB_MPBUS (libraries/wago-mpbus) on the module's 8 bytes",
            "fbmodule_753_647" => "FB_DALI_EASY (libraries/wago-dali) on the module's bytes",
            n if n.contains("650") || n.contains("652") || n.contains("653") => {
                "FB_SERIAL_* (libraries/wago-serial) on the module's bytes"
            }
            n if n.contains("646") => {
                "no direct replacement (KNX module protocol is not public); use KNX over KNXnet/IP (KNX tab)"
            }
            _ => "no Procerion block yet; the module's process image can be read as bytes",
        });
    }
    match ns.as_str() {
        "wagoappmp_bus" => {
            Some("FB_MPBUS_MASTER with FB_MPBUS_VAV, FB_MPBUS_CAV, FB_MPBUS_DAMPER, FB_MPBUS_COMMAND and FB_MPBUS_ADDRESS (libraries/wago-mpbus 0.4.0); data pool devices are not covered")
        }
        "wagoappdali" => Some("FB_DALI_EASY (libraries/wago-dali)"),
        "wagoappknx" => Some("KNX over KNXnet/IP (KNX tab and procerion-knx-gateway)"),
        _ => None,
    }
}

/// `Namespace.Name` uses of the referenced libraries in `text`.
fn library_uses(text: &str, namespaces: &[String]) -> Vec<(String, String)> {
    let code = code_only(text);
    let mut uses = Vec::new();
    let bytes: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == '_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == '_') {
                i += 1;
            }
            let word: String = bytes[start..i].iter().collect();
            let preceded = start > 0 && bytes[start - 1] == '.';
            if !preceded && i < bytes.len() && bytes[i] == '.' {
                if let Some(ns) = namespaces.iter().find(|n| n.eq_ignore_ascii_case(&word)) {
                    let begin = i + 1;
                    let mut end = begin;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == '_')
                    {
                        end += 1;
                    }
                    if end > begin {
                        let name: String = bytes[begin..end].iter().collect();
                        let entry = (ns.clone(), name);
                        if !uses.contains(&entry) {
                            uses.push(entry);
                        }
                    }
                }
            }
        } else {
            i += 1;
        }
    }
    uses
}

/// `{23, 16#0000, 4, 16#0000, 4, 5, 20, true, }` → channel (function, read, write).
fn channel(name: &str, value: &str) -> Option<Channel> {
    let inner = value.trim().strip_prefix('{')?.strip_suffix('}')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() < 5 {
        return None;
    }
    let number = |s: &str| -> Option<u32> {
        if let Some(hex) = s.strip_prefix("16#") {
            u32::from_str_radix(&hex.replace('_', ""), 16).ok()
        } else {
            s.parse().ok()
        }
    };
    let function = number(parts[0])?;
    if !(1..=127).contains(&function) {
        return None;
    }
    Some(Channel {
        name: name.to_owned(),
        function: function as u8,
        read_start: u16::try_from(number(parts[1])?).ok()?,
        read_count: u16::try_from(number(parts[2])?).ok()?,
        write_start: u16::try_from(number(parts[3])?).ok()?,
        write_count: u16::try_from(number(parts[4])?).ok()?,
    })
}

fn modbus_slave(device: &Device) -> Option<ModbusSlave> {
    let find = |name: &str| {
        device
            .parameters
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.value.trim().to_owned())
    };
    let address = find("IPAddress")?;
    let address = address
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split(',')
        .map(str::trim)
        .collect::<Vec<_>>()
        .join(".");
    let port = find("Port").and_then(|p| p.parse().ok()).unwrap_or(502);
    let unit = find("Unit-ID").and_then(|u| u.parse().ok()).unwrap_or(255);
    let channels: Vec<Channel> = device
        .parameters
        .iter()
        .filter_map(|p| channel(&p.name, &p.value))
        .collect();
    if channels.is_empty() {
        return None;
    }
    Some(ModbusSlave {
        name: device.name.clone(),
        address,
        port,
        unit,
        channels,
    })
}

/// Turns an export into Studio objects and a report.
pub fn convert(export: &Export) -> Conversion {
    let mut result = Conversion::default();
    let namespaces: Vec<String> = export
        .libraries
        .iter()
        .flat_map(|l| {
            [
                l.namespace.clone(),
                l.name.trim_start_matches('#').to_owned(),
            ]
        })
        .filter(|n| !n.is_empty() && n != "None")
        .collect();
    let has_declaration = |index: Option<usize>| {
        index
            .and_then(|i| export.objects.get(i))
            .is_some_and(|o| o.declaration.is_some())
    };
    let mut used: Vec<String> = Vec::new();
    let mut uses: Vec<(String, String, String)> = Vec::new();
    for (index, object) in export.objects.iter().enumerate() {
        let Some(declaration) = &object.declaration else {
            continue;
        };
        // Methods, properties and actions belong to their POU.
        if has_declaration(object.parent) {
            continue;
        }
        let declaration = normalize(declaration);
        let (declaration, pragmas) = strip_pragmas(&declaration);
        let Some((keyword, header_name)) = header(&declaration) else {
            continue;
        };
        let name = if header_name.is_empty() || keyword == "VAR_GLOBAL" {
            object.name.clone()
        } else {
            header_name
        };
        let path = object.path.clone();
        let kind = match keyword.as_str() {
            "PROGRAM" => Kind::Program,
            "FUNCTION_BLOCK" => Kind::FunctionBlock,
            "FUNCTION" => Kind::Function,
            "VAR_GLOBAL" => Kind::Gvl,
            "TYPE" => Kind::Dut,
            "INTERFACE" => Kind::Interface,
            other => {
                result.notes.push(format!(
                    "{path}: {} is not imported ({other}).",
                    object.name
                ));
                continue;
            }
        };
        if used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
            result.notes.push(format!(
                "{path}: a second object named {name} is not imported."
            ));
            continue;
        }
        if !pragmas.is_empty() {
            result
                .notes
                .push(format!("{name}: pragmas removed: {}.", pragmas.join(" ")));
        }
        let children: Vec<&Object> = export
            .objects
            .iter()
            .filter(|o| o.parent == Some(index))
            .collect();
        let source = match kind {
            Kind::Gvl | Kind::Dut => declaration.clone(),
            // The method prototypes in the interface's text (Studio 0.999.168).
            Kind::Interface => {
                let mut text = format!("{}\n", declaration.trim_end());
                for child in &children {
                    match &child.declaration {
                        Some(d) if header(d).is_some_and(|(k, _)| k == "METHOD") => {
                            let (d, _) = strip_pragmas(&normalize(d));
                            text.push_str(d.trim_end());
                            text.push_str("\nEND_METHOD\n");
                        }
                        // The property's accessors are its children Get and Set; without
                        // them in the export it has both, as CODESYS creates it (0.999.177).
                        Some(d) if header(d).is_some_and(|(k, _)| k == "PROPERTY") => {
                            let (d, _) = strip_pragmas(&normalize(d));
                            let at = export.objects.iter().position(|o| std::ptr::eq(o, *child));
                            let accessors: Vec<String> = export
                                .objects
                                .iter()
                                .filter(|o| at.is_some() && o.parent == at)
                                .map(|o| o.name.to_ascii_uppercase())
                                .collect();
                            let both = !accessors.iter().any(|a| a == "GET" || a == "SET");
                            text.push_str(d.trim_end());
                            text.push('\n');
                            for accessor in ["GET", "SET"] {
                                if both || accessors.iter().any(|a| a == accessor) {
                                    text.push_str(&format!("{accessor}\nEND_{accessor}\n"));
                                }
                            }
                            text.push_str("END_PROPERTY\n");
                        }
                        _ => {}
                    }
                }
                text.push_str("END_INTERFACE\n");
                text
            }
            _ => {
                let Some(implementation) = &object.implementation else {
                    result.notes.push(format!(
                        "{name}: graphical body (FBD, LD, CFC or SFC) is not imported. Export it from CODESYS as PLCopen XML (Project → Export PLCopenXML) and import that file."
                    ));
                    continue;
                };
                let mut methods = String::new();
                for child in &children {
                    match (&child.declaration, &child.implementation) {
                        (Some(d), Some(i)) if header(d).is_some_and(|(k, _)| k == "METHOD") => {
                            let (d, _) = strip_pragmas(&normalize(d));
                            methods.push_str(d.trim_end());
                            methods.push('\n');
                            methods.push_str(normalize(i).trim_end());
                            methods.push_str("\nEND_METHOD\n\n");
                        }
                        (Some(d), _) if header(d).is_some_and(|(k, _)| k == "METHOD") => {
                            result.notes.push(format!(
                                "{name}.{}: graphical method is not imported.",
                                child.name
                            ));
                        }
                        (Some(d), _) if header(d).is_some_and(|(k, _)| k == "PROPERTY") => {
                            result.notes.push(format!(
                                "{name}.{}: properties are not imported.",
                                child.name
                            ));
                        }
                        (None, Some(_)) => {
                            result.notes.push(format!(
                                "{name}.{}: actions are not imported; move the code into a method or the body.",
                                child.name
                            ));
                        }
                        _ => {}
                    }
                }
                let keyword = match kind {
                    Kind::Program => "PROGRAM",
                    Kind::Function => "FUNCTION",
                    _ => "FUNCTION_BLOCK",
                };
                format!(
                    "{}\n\n{methods}{}\nEND_{keyword}\n",
                    declaration.trim_end(),
                    normalize(implementation).trim_end()
                )
            }
        };
        let declarations = match kind {
            Kind::Gvl | Kind::Dut | Kind::Interface => String::new(),
            _ => after_header(&declaration, &keyword),
        };
        for (ns, block) in library_uses(&source, &namespaces) {
            uses.push((name.clone(), ns, block));
        }
        used.push(name.clone());
        result.items.push(Item {
            name,
            kind,
            language: Language::St,
            source,
            declarations,
            path,
        });
    }
    for (object, ns, block) in &uses {
        let suggestion = replacement(ns, block)
            .map(|r| format!(" Procerion: {r}."))
            .unwrap_or_default();
        result.notes.push(format!(
            "{object}: uses {ns}.{block} from a CODESYS library, which Procerion does not have.{suggestion}"
        ));
    }
    for task in &export.tasks {
        result.tasks.push(format!(
            "{}: {} {} {}, priority {} – {}",
            task.name,
            task.kind,
            task.interval,
            task.interval_unit,
            task.priority,
            if task.pous.is_empty() {
                "no POU".to_owned()
            } else {
                task.pous.join(", ")
            }
        ));
    }
    if !export.tasks.is_empty() {
        result.notes.push(
            "Tasks are not imported: call the imported programs from Main or set up the task in the device."
                .into(),
        );
    }
    for library in &export.libraries {
        result.libraries.push(format!(
            "{} → {}",
            library.name.trim_start_matches('#'),
            if library.resolution.is_empty() || library.resolution == "None" {
                "not resolved"
            } else {
                library.resolution.as_str()
            }
        ));
    }
    for device in &export.devices {
        result.devices.push(format!(
            "{} (type {}, {} {})",
            device.path, device.device_type, device.id, device.version
        ));
        if let Some(slave) = modbus_slave(device) {
            result.modbus.push(slave);
        }
    }
    if !result.modbus.is_empty() {
        result.notes.push(
            "Modbus TCP channels are shown for reference; they are not set up as I/O yet.".into(),
        );
    }
    for warning in &export.warnings {
        result.notes.push(format!("CODESYS: {warning}"));
    }
    result
}

/// The report as Markdown, for the clipboard.
pub fn report(path: &str, profile: &str, conversion: &Conversion) -> String {
    let mut text =
        format!("# CODESYS import\n\n{path}\n\nOpened with {profile}.\n\n## Objects\n\n");
    for item in &conversion.items {
        text += &format!(
            "- {} ({}) from {}\n",
            item.name,
            item.kind.label(),
            item.path
        );
    }
    let section = |title: &str, lines: &[String]| {
        if lines.is_empty() {
            String::new()
        } else {
            format!(
                "\n## {title}\n\n{}",
                lines.iter().map(|l| format!("- {l}\n")).collect::<String>()
            )
        }
    };
    text += &section("Not carried over", &conversion.notes);
    text += &section("Tasks", &conversion.tasks);
    text += &section("Libraries", &conversion.libraries);
    text += &section("Devices", &conversion.devices);
    for slave in &conversion.modbus {
        text += &format!(
            "\n## Modbus TCP {} ({}:{}, unit {})\n\n| Channel | FC | Read | Write |\n|---|---|---|---|\n",
            slave.name, slave.address, slave.port, slave.unit
        );
        for c in &slave.channels {
            text += &format!(
                "| {} | {} | {} ({}) | {} ({}) |\n",
                c.name, c.function, c.read_start, c.read_count, c.write_start, c.write_count
            );
        }
    }
    text
}

type Outcome = Result<(Installation, Export), String>;

pub enum State {
    Running {
        path: String,
        owner: Option<u64>,
        epoch: u64,
        started: Instant,
        receiver: mpsc::Receiver<Outcome>,
    },
    Preview(Preview),
}

pub struct Preview {
    pub path: String,
    pub owner: Option<u64>,
    pub epoch: u64,
    pub profile: String,
    pub conversion: Conversion,
}

impl super::Studio {
    pub(super) fn choose_codesys_import(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter("CODESYS project", &["project"])
            .pick_file()
        else {
            return;
        };
        self.start_codesys_import(path, installations());
    }

    pub(super) fn start_codesys_import(&mut self, path: PathBuf, installations: Vec<Installation>) {
        let (sender, receiver) = mpsc::channel();
        let project = path.clone();
        std::thread::spawn(move || {
            let _ = sender.send(export_with_any(&installations, &project, TIMEOUT));
        });
        self.codesys_import = Some(State::Running {
            path: path.display().to_string(),
            owner: self.active_device,
            epoch: self.main_epoch,
            started: Instant::now(),
            receiver,
        });
    }

    /// Takes a finished export; returns whether the state changed.
    pub(super) fn poll_codesys_import(&mut self) -> bool {
        let Some(State::Running {
            receiver,
            path,
            owner,
            epoch,
            ..
        }) = &self.codesys_import
        else {
            return false;
        };
        let outcome = match receiver.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => Err("The CODESYS export stopped.".into()),
        };
        let (path, owner, epoch) = (path.clone(), *owner, *epoch);
        match outcome {
            Ok((installation, export)) => {
                self.codesys_import = Some(State::Preview(Preview {
                    path,
                    owner,
                    epoch,
                    profile: installation.profile,
                    conversion: convert(&export),
                }));
            }
            Err(error) => {
                self.codesys_import = None;
                self.project_message = error;
            }
        }
        true
    }

    pub(super) fn check_codesys_import(&self, preview: &Preview) -> Result<(), String> {
        if preview.epoch != self.main_epoch || preview.owner != self.active_device {
            return Err("Project or target changed. Open the CODESYS project again.".into());
        }
        if preview.conversion.items.is_empty() {
            return Err("No objects that Studio can import (see the report).".into());
        }
        let mut names = self.object_names(preview.owner);
        let caps = self.editor_capabilities(preview.owner);
        for item in &preview.conversion.items {
            crate::add_device::valid_name(&item.name, &names)
                .map_err(|e| format!("{}: {e}", item.name))?;
            if !crate::objects::permitted(&caps, item.kind, item.language) {
                return Err(format!(
                    "Selected target does not support {} {} objects.",
                    item.language.label(),
                    item.kind.label()
                ));
            }
            names.push(item.name.clone());
        }
        Ok(())
    }

    pub(super) fn apply_codesys_import(&mut self, preview: &Preview) -> Result<usize, String> {
        self.check_codesys_import(preview)?;
        let objects: Vec<_> = preview
            .conversion
            .items
            .iter()
            .map(|item| {
                let mut object = crate::objects::Object::new(
                    preview.owner,
                    item.name.clone(),
                    item.kind,
                    item.language,
                    "BOOL",
                );
                object.source = item.source.clone();
                object.declarations = item.declarations.clone();
                object
            })
            .collect();
        let count = objects.len();
        let index = self.objects.len();
        self.objects.extend(objects);
        self.project_dirty = true;
        self.dirty_checked = None;
        self.open(super::Tab::Object(index));
        Ok(count)
    }

    pub(super) fn codesys_import_dialog(&mut self, ctx: &eframe::egui::Context) {
        use eframe::egui;
        if self.poll_codesys_import() {
            ctx.request_repaint();
        }
        let Some(state) = self.codesys_import.take() else {
            return;
        };
        let mut open = true;
        match state {
            State::Running {
                path,
                owner,
                epoch,
                started,
                receiver,
            } => {
                let mut cancel = false;
                egui::Window::new(crate::i18n::tr("Open CODESYS project"))
                    .id(egui::Id::unique("codesys-import"))
                    .collapsible(false)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.add(egui::Label::new(&path).wrap());
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(crate::i18n::format("CODESYS is reading the project ({} s). The project is opened as a copy and not changed.", &[&(started.elapsed().as_secs()).to_string()]));
                        });
                        cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                    });
                ctx.request_repaint_after(Duration::from_millis(500));
                if open && !cancel {
                    self.codesys_import = Some(State::Running {
                        path,
                        owner,
                        epoch,
                        started,
                        receiver,
                    });
                }
            }
            State::Preview(preview) => {
                let target = preview
                    .owner
                    .and_then(|id| self.instances.iter().find(|d| d.id == id))
                    .map(|d| d.name.clone())
                    .unwrap_or_else(|| "Offline workspace".into());
                let error = self.check_codesys_import(&preview).err();
                let mut apply = false;
                let mut cancel = false;
                egui::Window::new(crate::i18n::tr("Import CODESYS project — preview")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
                    .id(egui::Id::unique("codesys-import"))
                    .collapsible(false)
                    .default_width(680.)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        let c = &preview.conversion;
                        ui.add(egui::Label::new(&preview.path).wrap());
                        ui.label(crate::i18n::format("Read with {}. Destination: {}", &[&preview.profile.to_string(), &target.to_string()]));
                        ui.label(crate::i18n::format("{} new objects. Existing objects are not replaced. Libraries, tasks and I/O are not imported.", &[&(c.items.len()).to_string()]));
                        egui::ScrollArea::vertical().max_height(420.).show(ui, |ui| {
                            for item in &c.items {
                                ui.collapsing(
                                    format!("{} · {} · {}", item.name, item.kind.label(), item.path),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(egui::RichText::new(&item.source).monospace())
                                                .wrap(),
                                        );
                                    },
                                );
                            }
                            let list = |ui: &mut egui::Ui, title: &str, lines: &[String]| {
                                if !lines.is_empty() {
                                    ui.collapsing(format!("{title} ({})", lines.len()), |ui| {
                                        for line in lines {
                                            ui.add(egui::Label::new(line).wrap());
                                        }
                                    });
                                }
                            };
                            list(ui, "Not carried over", &c.notes);
                            list(ui, "Tasks", &c.tasks);
                            list(ui, "Libraries", &c.libraries);
                            list(ui, "Devices", &c.devices);
                            for slave in &c.modbus {
                                ui.collapsing(
                                    format!(
                                        "Modbus TCP {} · {}:{} · unit {}",
                                        slave.name, slave.address, slave.port, slave.unit
                                    ),
                                    |ui| {
                                        egui::Grid::new(("codesys-modbus", &slave.name)).striped(true).show(ui, |ui| {
                                            for title in ["Channel", "FC", crate::i18n::tr("Read"), crate::i18n::tr("Write")] {
                                                crate::theme::column(ui, title);
                                            }
                                            ui.end_row();
                                            for ch in &slave.channels {
                                                ui.label(&ch.name);
                                                ui.label(ch.function.to_string());
                                                ui.label(crate::i18n::format("{} ({} words)", &[&ch.read_start.to_string(), &ch.read_count.to_string()]));
                                                ui.label(crate::i18n::format("{} ({} words)", &[&ch.write_start.to_string(), &ch.write_count.to_string()]));
                                                ui.end_row();
                                            }
                                        });
                                    },
                                );
                            }
                        });
                        if let Some(error) = &error {
                            ui.colored_label(crate::theme::error(), error);
                        }
                        crate::page::dialog_buttons(ui, |ui| {
                            apply = crate::page::primary(ui, error.is_none(), crate::i18n::tr("Import all"))
                                .clicked();
                            if ui.button(crate::i18n::tr("Copy report")).clicked() {
                                ui.ctx().copy_text(report(&preview.path, &preview.profile, c));
                            }
                            cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
                        });
                    });
                if apply {
                    self.project_message = match self.apply_codesys_import(&preview) {
                        Ok(count) => format!(
                            "Imported {count} objects from the CODESYS project. Save the project to keep them."
                        ),
                        Err(error) => error,
                    };
                } else if open && !cancel {
                    self.codesys_import = Some(State::Preview(preview));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(name: &str, parent: Option<usize>, decl: Option<&str>, imp: Option<&str>) -> Object {
        Object {
            name: name.into(),
            parent,
            path: format!("Device/Plc Logic/Application/{name}"),
            declaration: decl.map(Into::into),
            implementation: imp.map(Into::into),
        }
    }

    /// A small project in the shape the script writes (written for the test).
    fn sample() -> Export {
        Export {
            format: FORMAT,
            ok: true,
            objects: vec![
                object("Application", None, None, None),
                object(
                    "PLC_PRG",
                    Some(0),
                    Some("PROGRAM PLC_PRG\r\nVAR\r\n\tPump : FB_Pump;\r\nEND_VAR\r\n"),
                    Some("Pump(Run := GVL.Start);\r\n"),
                ),
                object(
                    "FB_Pump",
                    Some(0),
                    Some("// pump\nFUNCTION_BLOCK PUBLIC FB_Pump\nVAR_INPUT\n\tRun : BOOL;\nEND_VAR\nVAR\n\tPort : WagoSysFieldbusModule.FbModule_750_643;\nEND_VAR\n"),
                    Some("IF Run THEN Count := Count + 1; END_IF;"),
                ),
                object(
                    "Reset",
                    Some(2),
                    Some("METHOD Reset : BOOL\nVAR_INPUT\n\tHard : BOOL;\nEND_VAR\n"),
                    Some("Reset := TRUE;"),
                ),
                object("Flush", Some(2), None, Some("Run := FALSE;")),
                object(
                    "GVL",
                    Some(0),
                    Some("{attribute 'qualified_only'}\nVAR_GLOBAL\n\tStart : BOOL;\nEND_VAR\n"),
                    None,
                ),
                object(
                    "ST_Point",
                    Some(0),
                    Some("TYPE ST_Point :\nSTRUCT\n\tX : INT;\nEND_STRUCT\nEND_TYPE\n"),
                    None,
                ),
                object(
                    "F_Add",
                    Some(0),
                    Some("FUNCTION F_Add : INT\nVAR_INPUT\n\tA, B : INT;\nEND_VAR\n"),
                    Some("F_Add := A + B;"),
                ),
                object(
                    "Cfc_Logic",
                    Some(0),
                    Some("PROGRAM Cfc_Logic\nVAR\nEND_VAR\n"),
                    None,
                ),
                object("I_Run", Some(0), Some("INTERFACE I_Run\n"), None),
                // A property of the interface with only its Get accessor (0.999.177).
                object("Level", Some(9), Some("PROPERTY Level : INT\n"), None),
                object("Get", Some(10), Some(""), None),
            ],
            tasks: vec![Task {
                name: "MainTask".into(),
                kind: "Cyclic".into(),
                interval: "20".into(),
                interval_unit: "ms".into(),
                priority: "11".into(),
                pous: vec!["PLC_PRG".into()],
            }],
            devices: vec![Device {
                path: "Device/Ethernet/Modbus_TCP_Master/Slave_362".into(),
                name: "Slave_362".into(),
                device_type: "89".into(),
                id: "0000 0005".into(),
                version: "4.1.0.0".into(),
                parameters: vec![
                    Parameter { name: "Unit-ID".into(), value: "255".into() },
                    Parameter { name: "IPAddress".into(), value: "[192, 168, 1, 18]".into() },
                    Parameter { name: "Port".into(), value: "502".into() },
                    Parameter { name: "MpBus".into(), value: "{23, 16#0000, 4, 16#0000, 4, 5, 20, true, }".into() },
                    Parameter { name: "Dali".into(), value: "{23, 16#0004, 12, 16#0004, 12, 5, 20, true, }".into() },
                    Parameter { name: "MpBus".into(), value: "{{FALSE, FALSE}}".into() },
                ],
            }],
            libraries: vec![Library {
                name: "#WagoSysFieldbusModule".into(),
                namespace: "WagoSysFieldbusModule".into(),
                resolution: "WagoSysFieldbusModule, 1.0.0.0 (WAGO)".into(),
            }],
            ..Default::default()
        }
    }

    #[test]
    fn headers_skip_comments_pragmas_and_modifiers() {
        assert_eq!(
            header("(* x *)\n{attribute 'a'}\nFUNCTION_BLOCK FINAL FB_A EXTENDS B"),
            Some(("FUNCTION_BLOCK".into(), "FB_A".into()))
        );
        assert_eq!(
            header("TYPE E_Mode :\n(A, B);\nEND_TYPE"),
            Some(("TYPE".into(), "E_Mode".into()))
        );
        assert_eq!(
            header("FUNCTION F:INT"),
            Some(("FUNCTION".into(), "F".into()))
        );
        assert_eq!(header("  "), None);
    }

    #[test]
    fn a_project_becomes_objects_and_a_report() {
        let c = convert(&sample());
        let names: Vec<&str> = c.items.iter().map(|i| i.name.as_str()).collect();
        assert_eq!(
            names,
            ["PLC_PRG", "FB_Pump", "GVL", "ST_Point", "F_Add", "I_Run"]
        );

        let program = &c.items[0];
        assert_eq!(program.kind, Kind::Program);
        assert_eq!(
            program.source,
            "PROGRAM PLC_PRG\nVAR\n\tPump : FB_Pump;\nEND_VAR\n\nPump(Run := GVL.Start);\nEND_PROGRAM\n"
        );
        assert_eq!(program.declarations, "VAR\n\tPump : FB_Pump;\nEND_VAR\n");

        // The method goes between the variables and the body; the action is reported.
        let fb = &c.items[1];
        assert_eq!(fb.kind, Kind::FunctionBlock);
        let method = fb.source.find("METHOD Reset : BOOL").unwrap();
        let body = fb.source.find("IF Run THEN").unwrap();
        assert!(method < body);
        assert!(fb.source.contains("Reset := TRUE;\nEND_METHOD\n"));
        assert!(fb.source.ends_with("END_FUNCTION_BLOCK\n"));

        assert_eq!(c.items[2].kind, Kind::Gvl);
        assert_eq!(c.items[2].source, "VAR_GLOBAL\n\tStart : BOOL;\nEND_VAR\n");
        assert_eq!(c.items[3].kind, Kind::Dut);
        assert_eq!(c.items[4].kind, Kind::Function);
        assert!(c.items[4]
            .source
            .ends_with("F_Add := A + B;\nEND_FUNCTION\n"));

        let notes = c.notes.join("\n");
        assert!(notes.contains("FB_Pump.Flush: actions are not imported"));
        assert!(notes.contains("Cfc_Logic: graphical body"));
        // Studio 0.999.168: an interface comes in as an interface.
        assert!(!notes.contains("I_Run is not imported"), "{notes}");
        let interface = c
            .items
            .iter()
            .find(|item| item.name == "I_Run")
            .expect("the interface");
        assert_eq!(interface.kind, Kind::Interface);
        assert!(
            interface.source.starts_with("INTERFACE I_Run")
                && interface.source.ends_with("END_INTERFACE\n"),
            "{}",
            interface.source
        );
        assert!(
            interface.source.contains("PROPERTY Level : INT\nGET\nEND_GET\nEND_PROPERTY\n"),
            "{}",
            interface.source
        );
        assert!(notes.contains("GVL: pragmas removed: {attribute 'qualified_only'}"));
        assert!(notes.contains("FB_Pump: uses WagoSysFieldbusModule.FbModule_750_643"));
        assert!(notes.contains("FB_MPBUS"));
        assert!(notes.contains("Tasks are not imported"));

        assert_eq!(c.tasks, ["MainTask: Cyclic 20 ms, priority 11 – PLC_PRG"]);
        assert_eq!(
            c.libraries,
            ["WagoSysFieldbusModule → WagoSysFieldbusModule, 1.0.0.0 (WAGO)"]
        );
        assert_eq!(c.modbus.len(), 1);
        let slave = &c.modbus[0];
        assert_eq!(
            (slave.address.as_str(), slave.port, slave.unit),
            ("192.168.1.18", 502, 255)
        );
        assert_eq!(
            slave.channels,
            [
                Channel {
                    name: "MpBus".into(),
                    function: 23,
                    read_start: 0,
                    read_count: 4,
                    write_start: 0,
                    write_count: 4
                },
                Channel {
                    name: "Dali".into(),
                    function: 23,
                    read_start: 4,
                    read_count: 12,
                    write_start: 4,
                    write_count: 12
                },
            ]
        );

        let report = report("x.project", "CODESYS V3.5 SP22 Patch 1", &c);
        assert!(report.contains("| Dali | 23 | 4 (12) | 4 (12) |"));
        assert!(report.contains("- PLC_PRG (Program) from Device/Plc Logic/Application/PLC_PRG"));
    }

    #[test]
    fn exports_are_checked() {
        assert!(parse_export(r#"{"format":2,"ok":true}"#)
            .unwrap_err()
            .contains("format 2"));
        assert!(parse_export(r#"{"format":1,"ok":false,"error":"locked"}"#)
            .unwrap_err()
            .contains("locked"));
        let export = parse_export(
            "\u{feff}{\"format\":1,\"ok\":true,\"objects\":[{\"name\":\"A\",\"parent\":null,\"path\":\"A\",\"kinds\":[\"device\"]}]}",
        )
        .unwrap();
        assert_eq!(export.objects[0].name, "A");
    }

    #[test]
    fn installations_are_found_newest_first() {
        let root =
            std::env::temp_dir().join(format!("procerion-codesys-find-{}", std::process::id()));
        for (dir, profile) in [
            ("CODESYS 3.5.21.50", "CODESYS V3.5 SP21 Patch 5"),
            ("CODESYS 3.5.22.10", "CODESYS V3.5 SP22 Patch 1"),
            ("Other", "Not CODESYS"),
        ] {
            let base = root.join(dir).join("CODESYS");
            std::fs::create_dir_all(base.join("Common")).unwrap();
            std::fs::create_dir_all(base.join("Profiles")).unwrap();
            std::fs::write(base.join("Common").join("CODESYS.exe"), b"").unwrap();
            std::fs::write(
                base.join("Profiles").join(format!("{profile}.profile.xml")),
                b"",
            )
            .unwrap();
        }
        let found = installations_in(std::slice::from_ref(&root));
        let _ = std::fs::remove_dir_all(&root);
        let profiles: Vec<&str> = found.iter().map(|i| i.profile.as_str()).collect();
        assert_eq!(
            profiles,
            ["CODESYS V3.5 SP22 Patch 1", "CODESYS V3.5 SP21 Patch 5"]
        );
    }

    #[test]
    fn no_installation_gives_a_clear_message() {
        let error = export_with_any(&[], Path::new("x.project"), TIMEOUT).unwrap_err();
        assert!(error.contains("No CODESYS installation"));
    }

    #[test]
    fn studio_imports_the_preview_into_the_project() {
        let mut studio = super::super::Studio::new();
        let before = studio.objects.len();
        let mut conversion = convert(&sample());
        conversion.items.retain(|i| i.kind != Kind::Gvl);
        let preview = Preview {
            path: "x.project".into(),
            owner: studio.active_device,
            epoch: studio.main_epoch,
            profile: "CODESYS V3.5 SP22 Patch 1".into(),
            conversion,
        };
        studio.check_codesys_import(&preview).unwrap();
        // PLC_PRG, FB_Pump, ST_Point, F_Add and the interface I_Run (Studio 0.999.168).
        assert_eq!(studio.apply_codesys_import(&preview).unwrap(), 5);
        assert_eq!(studio.objects.len(), before + 5);
        assert!(studio
            .objects
            .iter()
            .any(|o| o.name == "I_Run" && o.kind == Kind::Interface));
        let program = studio.objects.iter().find(|o| o.name == "PLC_PRG").unwrap();
        assert!(program.source.contains("Pump(Run := GVL.Start);"));
        assert!(studio.project_dirty);
        // A second import clashes with the names now in the project.
        assert!(studio.check_codesys_import(&preview).is_err());
        let stale = Preview {
            epoch: preview.epoch + 1,
            ..preview
        };
        assert!(studio
            .check_codesys_import(&stale)
            .unwrap_err()
            .contains("changed"));
    }

    /// With PROCERION_CODESYS_PROJECT set to a .project file, runs the installed CODESYS.
    #[test]
    fn a_real_project_opens_in_the_installed_codesys() {
        let Some(project) = std::env::var_os("PROCERION_CODESYS_PROJECT") else {
            eprintln!("skipped: set PROCERION_CODESYS_PROJECT");
            return;
        };
        let (installation, export) =
            export_with_any(&installations(), Path::new(&project), TIMEOUT).unwrap();
        let conversion = convert(&export);
        eprintln!(
            "{}",
            report(
                &project.to_string_lossy(),
                &installation.profile,
                &conversion
            )
        );
        assert!(!export.objects.is_empty());
    }
}
