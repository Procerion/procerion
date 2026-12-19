//! The project tools: read a saved Procerion project file (`--project <file>`), never write it.
//!
//! The file is read again for every call, so the assistant sees what Studio last saved. It is
//! read as plain TOML, not through Studio's model, so the server stays small and accepts every
//! schema. Connection profiles (endpoints, user names, certificates) are never read out, and
//! every key that looks like a secret is dropped from what is shown.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A larger file is refused rather than read into memory.
const MAX_FILE: u64 = 64 * 1024 * 1024;
/// Longer text from one tool call is cut, with a note.
const MAX_OUTPUT: usize = 200 * 1024;
const MAX_HITS: usize = 100;

pub struct Project {
    path: PathBuf,
}

/// One program organisation unit, GVL or DUT, or a device's Main.
struct Unit {
    name: String,
    device: Option<String>,
    kind: String,
    language: String,
    source: String,
    declarations: String,
    graphics: Option<(&'static str, Value)>,
    library: bool,
}

struct Loaded {
    root: toml::Value,
}

impl Project {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&self) -> Result<Loaded, String> {
        let name = self.file_name();
        let metadata = std::fs::metadata(&self.path)
            .map_err(|e| format!("Cannot read the project file {name}: {e}"))?;
        if metadata.len() > MAX_FILE {
            return Err(format!("The project file {name} is larger than 64 MiB."));
        }
        let text = std::fs::read_to_string(&self.path)
            .map_err(|e| format!("Cannot read the project file {name}: {e}"))?;
        // The parser's message can quote a line of the file; only say where it failed.
        let root: toml::Value = toml::from_str(&text).map_err(|e| match e.line_col() {
            Some((line, _)) => format!("{name} is not a valid project file (line {}).", line + 1),
            None => format!("{name} is not a valid project file."),
        })?;
        if root.get("schema_version").and_then(toml::Value::as_integer).is_none() {
            return Err(format!("{name} is not a Procerion project file (no schema_version)."));
        }
        Ok(Loaded { root })
    }

    fn file_name(&self) -> String {
        self.path.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Runs project tool `name`: `None` when there is no such tool.
    pub fn call(&self, name: &str, arguments: &Value) -> Option<Result<String, String>> {
        let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("").trim().to_string();
        let run = |f: &dyn Fn(&Loaded) -> Result<String, String>| self.load().and_then(|l| f(&l)).map(cut);
        Some(match name {
            "project_overview" => run(&|l| Ok(self.overview(l))),
            "read_object" => run(&|l| read_object(l, &text("name"), &text("device"))),
            "list_io" => run(&|l| Ok(list_io(l))),
            "find_symbol" => run(&|l| find_symbol(l, &text("name"))),
            _ => return None,
        })
    }

    fn overview(&self, loaded: &Loaded) -> String {
        let root = &loaded.root;
        let mut out = String::new();
        let info = root.get("information");
        let project_name = info.and_then(|i| str_of(i, "name")).filter(|n| !n.is_empty());
        out += &format!("Project: {}\n", project_name.unwrap_or("(no name)"));
        out += &format!("File: {}\n", self.file_name());
        if let Some(schema) = root.get("schema_version").and_then(toml::Value::as_integer) {
            out += &format!("Schema: {schema}\n");
        }
        if let Some(i) = info {
            for (key, label) in [("customer", "Customer"), ("site", "Site"), ("revision", "Revision"), ("status", "Status"), ("description", "Description")] {
                if let Some(value) = str_of(i, key).filter(|v| !v.trim().is_empty()) {
                    out += &format!("{label}: {}\n", value.trim());
                }
            }
        }
        out += "\nDevices:\n";
        let devices = array(root, "devices");
        if devices.is_empty() {
            out += "- none\n";
        }
        for device in devices {
            out += &format!(
                "- {} ({}, package {})",
                str_of(device, "name").unwrap_or("?"),
                str_of(device, "model").unwrap_or("?"),
                str_of(device, "package").unwrap_or("?")
            );
            if let Some(ms) = device.get("task").and_then(|t| t.get("interval_ms")).and_then(toml::Value::as_integer) {
                out += &format!(", task every {ms} ms");
            }
            let couplers = array(device, "remote_io");
            if !couplers.is_empty() {
                let modules: usize = couplers.iter().map(|c| array(c, "modules").len()).sum();
                out += &format!(", {} remote coupler(s) with {modules} module(s)", couplers.len());
            }
            if let Some(local) = device.get("local_io") {
                out += &format!(", {} local K-bus module(s)", array(local, "modules").len());
            }
            if device.get("knx").is_some() {
                out += ", KNX";
            }
            out += "\n";
        }
        out += "\nObjects (name · kind · language · device):\n";
        for unit in units(root) {
            let lines = unit.source.lines().count();
            out += &format!(
                "- {} · {} · {} · {}{}{}\n",
                unit.name,
                unit.kind,
                unit.language,
                unit.device.as_deref().unwrap_or("project"),
                if unit.graphics.is_some() { String::new() } else { format!(" · {lines} line(s)") },
                if unit.library { " · library" } else { "" }
            );
        }
        let visualizations = info.map(|i| array(i, "visualizations")).unwrap_or_default();
        if !visualizations.is_empty() {
            out += "\nVisualizations:\n";
            for v in visualizations {
                let widgets = v.get("design").map(|d| array(d, "widgets").len()).unwrap_or(0);
                out += &format!("- {} ({widgets} widget(s))\n", str_of(v, "name").unwrap_or("?"));
            }
        }
        out += "\nThis is the saved file; changes not yet saved in Studio are not included.";
        out
    }
}

/// The tool definitions, for `tools/list`.
pub fn tools() -> Value {
    let read_only = json!({"readOnlyHint": true, "openWorldHint": false});
    json!([
        {
            "name": "project_overview",
            "title": "Project overview",
            "description": "The saved project: name, devices (model, task interval, I/O), every \
                object (programs, function blocks, functions, GVLs, DUTs) with kind, language and \
                device, and the visualizations. Connection details are never shown.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        },
        {
            "name": "read_object",
            "title": "Read an object",
            "description": "The source of one object: Structured Text as written, or for FBD and \
                Ladder the declarations and the networks or rungs as JSON. Main is the main \
                program; with several devices, give the device.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Object name, for example Main or FB_Pump (any case)."},
                    "device": {"type": "string", "description": "Device name, when more than one device has an object of that name."}
                },
                "required": ["name"]
            },
            "annotations": read_only
        },
        {
            "name": "list_io",
            "title": "List the I/O",
            "description": "Per device: the remote couplers and their modules by slot, the local \
                K-bus modules, the KNX setup and the runtime I/O, and every located variable \
                (AT %I…/%Q…/%M…) declared in the project with the object it is in.",
            "inputSchema": {"type": "object", "properties": {}},
            "annotations": read_only
        },
        {
            "name": "find_symbol",
            "title": "Find a symbol",
            "description": "Every line in the Structured Text and declarations where the name \
                occurs as a whole word (any case), as object:line, and the FBD and Ladder objects \
                that mention it. Use it to see where a variable is declared, written and read.",
            "inputSchema": {
                "type": "object",
                "properties": {"name": {"type": "string", "description": "Variable, POU or type name."}},
                "required": ["name"]
            },
            "annotations": read_only
        }
    ])
}

fn str_of<'a>(value: &'a toml::Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(toml::Value::as_str)
}

fn array<'a>(value: &'a toml::Value, key: &str) -> Vec<&'a toml::Value> {
    value.get(key).and_then(toml::Value::as_array).map(|a| a.iter().collect()).unwrap_or_default()
}

fn plain(text: &str) -> String {
    text.replace("\r\n", "\n")
}

/// Keys whose values are never shown: connections are skipped whole, and anything that
/// looks like a secret.
fn hidden(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key == "connection"
        || ["password", "token", "secret", "credential", "pem", "private"].iter().any(|word| key.contains(word))
        || ["key", "user", "username"].contains(&key.as_str())
        || key.ends_with("_key")
        || key.ends_with("_user")
}

/// TOML to JSON without the hidden keys.
fn shown(value: &toml::Value) -> Value {
    match value {
        toml::Value::Table(table) => Value::Object(
            table.iter().filter(|(k, _)| !hidden(k)).map(|(k, v)| (k.clone(), shown(v))).collect(),
        ),
        toml::Value::Array(items) => Value::Array(items.iter().map(shown).collect()),
        toml::Value::String(s) => Value::String(s.clone()),
        toml::Value::Integer(i) => json!(i),
        toml::Value::Float(f) => json!(f),
        toml::Value::Boolean(b) => json!(b),
        toml::Value::Datetime(d) => Value::String(d.to_string()),
    }
}

fn units(root: &toml::Value) -> Vec<Unit> {
    let devices = array(root, "devices");
    let device_name = |id: i64| {
        devices
            .iter()
            .find(|d| d.get("id").and_then(toml::Value::as_integer) == Some(id))
            .and_then(|d| str_of(d, "name"))
            .map(str::to_string)
    };
    let main = |source: &str, device: Option<String>| Unit {
        name: "Main".into(),
        device,
        kind: "Program".into(),
        language: "ST".into(),
        source: plain(source),
        declarations: String::new(),
        graphics: None,
        library: false,
    };
    let mut out = Vec::new();
    let device_mains: Vec<Unit> = devices
        .iter()
        .filter_map(|d| str_of(d, "main").map(|m| main(m, str_of(d, "name").map(str::to_string))))
        .collect();
    if device_mains.is_empty() {
        if let Some(source) = str_of(root, "main") {
            out.push(main(source, None));
        }
    }
    out.extend(device_mains);
    for object in array(root, "objects") {
        let language = match str_of(object, "language").unwrap_or("St") {
            "St" => "ST",
            "Fbd" => "FBD",
            "Ld" => "Ladder",
            other => other,
        }
        .to_string();
        let graphics = match language.as_str() {
            "FBD" => object.get("fbd").map(|f| ("FBD networks", shown(f))),
            "Ladder" => object.get("ladder").map(|l| ("Ladder rungs", shown(l))),
            _ => None,
        };
        out.push(Unit {
            name: str_of(object, "name").unwrap_or("?").to_string(),
            device: object.get("owner").and_then(toml::Value::as_integer).and_then(device_name),
            kind: match str_of(object, "kind").unwrap_or("?") {
                "FunctionBlock" => "Function block",
                "Gvl" => "GVL",
                "Dut" => "DUT",
                other => other,
            }
            .to_string(),
            language,
            source: plain(str_of(object, "source").unwrap_or("")),
            declarations: plain(str_of(object, "declarations").unwrap_or("")),
            graphics,
            library: object.get("library").is_some(),
        });
    }
    out
}

fn read_object(loaded: &Loaded, name: &str, device: &str) -> Result<String, String> {
    if name.is_empty() {
        return Err("Give the object name, for example Main.".into());
    }
    let all = units(&loaded.root);
    let matches: Vec<&Unit> = all
        .iter()
        .filter(|u| u.name.eq_ignore_ascii_case(name))
        .filter(|u| device.is_empty() || u.device.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(device)))
        .collect();
    let unit = match matches.as_slice() {
        [unit] => *unit,
        [] => {
            let names: Vec<&str> = all.iter().map(|u| u.name.as_str()).collect();
            return Err(format!("No object named {name}. Objects: {}.", names.join(", ")));
        }
        several => {
            let devices: Vec<&str> = several.iter().map(|u| u.device.as_deref().unwrap_or("project")).collect();
            return Err(format!("{name} exists on several devices ({}); give the device.", devices.join(", ")));
        }
    };
    let mut out = format!(
        "{} · {} · {} · {}\n\n",
        unit.name,
        unit.kind,
        unit.language,
        unit.device.as_deref().unwrap_or("project")
    );
    match &unit.graphics {
        Some((label, graphics)) => {
            if !unit.declarations.trim().is_empty() {
                out += &format!("Declarations:\n{}\n\n", unit.declarations.trim_end());
            }
            out += &format!("{label} (JSON):\n{}", serde_json::to_string(graphics).unwrap_or_default());
        }
        None => out += &unit.source,
    }
    Ok(out)
}

fn list_io(loaded: &Loaded) -> String {
    let root = &loaded.root;
    let mut out = String::new();
    for device in array(root, "devices") {
        out += &format!("Device {} ({}):\n", str_of(device, "name").unwrap_or("?"), str_of(device, "model").unwrap_or("?"));
        let mut any = false;
        for coupler in array(device, "remote_io") {
            any = true;
            out += &format!(
                "- Remote coupler {} ({}, {}, unit {})\n",
                str_of(coupler, "name").unwrap_or("?"),
                str_of(coupler, "definition").unwrap_or("?"),
                str_of(coupler, "protocol").unwrap_or("?"),
                coupler.get("unit").and_then(toml::Value::as_integer).unwrap_or(0)
            );
            for module in array(coupler, "modules") {
                out += &format!(
                    "  - slot {}: {}\n",
                    module.get("slot").and_then(toml::Value::as_integer).unwrap_or(0),
                    str_of(module, "model").unwrap_or("?")
                );
            }
        }
        if let Some(local) = device.get("local_io") {
            any = true;
            out += "- Local K-bus:\n";
            for module in array(local, "modules") {
                out += &format!(
                    "  - slot {}: {}\n",
                    module.get("slot").and_then(toml::Value::as_integer).unwrap_or(0),
                    str_of(module, "model").unwrap_or("?")
                );
            }
        }
        for (key, label) in [("knx", "KNX"), ("runtime_io", "Runtime I/O")] {
            if let Some(value) = device.get(key) {
                any = true;
                out += &format!("- {label} (JSON): {}\n", serde_json::to_string(&shown(value)).unwrap_or_default());
            }
        }
        if !any {
            out += "- no I/O configured\n";
        }
    }
    let located: Vec<String> = units(root)
        .iter()
        .flat_map(|unit| {
            let place = unit.device.as_ref().map(|d| format!("{} on {d}", unit.name)).unwrap_or_else(|| unit.name.clone());
            unit.source
                .lines()
                .chain(unit.declarations.lines())
                .filter(|line| located_address(line))
                .map(move |line| format!("- {}  ({place})", line.trim()))
                .collect::<Vec<_>>()
        })
        .collect();
    out += "\nLocated variables:\n";
    if located.is_empty() {
        out += "- none\n";
    }
    for line in located {
        out += &line;
        out += "\n";
    }
    out
}

/// `X AT %IX0.0 : BOOL;`, outside a comment start.
fn located_address(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("").split("(*").next().unwrap_or("");
    let upper = code.to_ascii_uppercase();
    upper.split_whitespace().collect::<Vec<_>>().windows(2).any(|w| w[0] == "AT" && w[1].starts_with('%'))
}

fn whole_word(line: &str, word: &str) -> bool {
    let line = line.to_ascii_lowercase();
    let word = word.to_ascii_lowercase();
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices(&word).any(|(at, _)| {
        let before = line[..at].chars().next_back().is_none_or(|c| !ident(c));
        let after = line[at + word.len()..].chars().next().is_none_or(|c| !ident(c));
        before && after
    })
}

fn mentions(value: &Value, word: &str) -> bool {
    match value {
        Value::String(s) => whole_word(s, word),
        Value::Array(items) => items.iter().any(|v| mentions(v, word)),
        Value::Object(map) => map.values().any(|v| mentions(v, word)),
        _ => false,
    }
}

fn find_symbol(loaded: &Loaded, name: &str) -> Result<String, String> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
        return Err("Give a name of letters, digits, _ and . only.".into());
    }
    let mut hits = Vec::new();
    let mut graphics = Vec::new();
    for unit in units(&loaded.root) {
        let place = unit.device.as_ref().map(|d| format!("{} on {d}", unit.name)).unwrap_or_else(|| unit.name.clone());
        for (number, line) in unit.source.lines().enumerate() {
            if whole_word(line, name) {
                hits.push(format!("{place}:{}: {}", number + 1, line.trim()));
            }
        }
        if unit.graphics.is_some() {
            for (number, line) in unit.declarations.lines().enumerate() {
                if whole_word(line, name) {
                    hits.push(format!("{place} (declarations):{}: {}", number + 1, line.trim()));
                }
            }
        }
        if let Some((label, value)) = &unit.graphics {
            if mentions(value, name) {
                graphics.push(format!("{place} ({label})"));
            }
        }
    }
    if hits.is_empty() && graphics.is_empty() {
        return Ok(format!("{name} does not occur in the project."));
    }
    let total = hits.len();
    let mut out: String = hits.into_iter().take(MAX_HITS).map(|h| h + "\n").collect();
    if total > MAX_HITS {
        out += &format!("… {} more\n", total - MAX_HITS);
    }
    if !graphics.is_empty() {
        out += &format!("Mentioned in: {}\n", graphics.join(", "));
    }
    Ok(out)
}

fn cut(mut text: String) -> String {
    if text.len() > MAX_OUTPUT {
        let mut end = MAX_OUTPUT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text += "\n… (cut at 200 KiB)";
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_and_connections_are_never_shown() {
        for key in ["connection", "password", "remember_password", "token", "jwt_token", "ca_pem", "api_key", "private_key", "username", "client_secret"] {
            assert!(hidden(key), "{key}");
        }
        for key in ["host", "name", "model", "input_group", "points", "keypad", "monkey", "users_note"] {
            assert!(!hidden(key), "{key}");
        }
    }

    #[test]
    fn words_and_addresses() {
        assert!(whole_word("TEMP_REAL := TEMP_PFC / 10;", "temp_pfc"));
        assert!(!whole_word("TEMP_PFC2 := 1;", "TEMP_PFC"));
        assert!(whole_word("Main_1.Lamp", "Lamp"));
        assert!(located_address("    R1_S1_DI1 AT %IX0.0 : BOOL;"));
        assert!(located_address("x at %QW3:INT;"));
        assert!(!located_address("    Lamp : BOOL; // AT %IX0.0"));
        assert!(!located_address("    Sat : BOOL;"));
    }
}
