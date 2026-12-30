//! `procerion-cli mcp <project>` (Studio 0.999.377): an MCP server that can make and change one
//! project, the one it is started with, through the same code as the window (`headless.rs`). It is
//! `procerion-mcp` with the help, and these tools in addition.
//!
//! It writes to the project file, its `.bak`, the folder `diagrams` when that export is switched on, and
//! the folder `exports` beside it, and nowhere else. It does not talk to a PLC, and it is
//! never given a password.
use crate::headless::{self, Session};
use crate::headless_design::{self, Edit};
use crate::headless_run;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Room for a whole HMI with pictures in one message.
const MAX_LINE: usize = 16 * 1024 * 1024;
/// A longer answer is not given whole; the reader asks for a part.
const MAX_ANSWER: usize = 200 * 1024;
/// The folder beside the project where reports and program packages go.
const EXPORTS: &str = "exports";

struct Agent {
    path: PathBuf,
    session: Option<Session>,
}

const INSTRUCTIONS: &str = "You can also make and change one Procerion project, with the same code as \
Studio; each change is saved to the file at once. Start with project_info (or new_project when there is no \
file yet) and list_items. Write ST with write_item and add_item. Write FBD, Ladder and SFC with \
write_diagram, and alarms, HMI, scope views, traces, recipes and data sources with write_setup: read \
describe_format for the topic first, it has the form and an example. When SFC, FBD or Ladder is asked for, make \
the diagram: ST text that imitates it has no diagram in Studio. An operator screen (HMI) is the setup \
visualizations. After changes, run check, then build; \
the variables tool then gives the exact paths that HMI, traces and recipes need. Test blocks with set_tests \
and run_tests, and see the whole program work with simulate: it runs hours of a process in seconds, and its \
recordings can be read, analysed, and opened in the scope by the user. Nothing here talks to a PLC: the user connects, uploads and starts in Studio. Never ask for \
passwords or keys; name a secret, and the user sets it in Studio. If the project is open in Studio, Studio asks \
the user whether to load the changed file: they answer Load the file, else their own version stays there.";

/// A tool: name, title, what it does, its properties, the required ones, and whether it only reads.
type Tool = (
    &'static str,
    &'static str,
    &'static str,
    Value,
    &'static [&'static str],
    bool,
);

fn text(about: &str) -> Value {
    json!({ "type": "string", "description": about })
}

fn number(about: &str) -> Value {
    json!({ "type": "number", "description": about })
}
fn texts(about: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "description": about })
}

fn tool_table() -> Vec<Tool> {
    let item = || text("The item's id from list_items, or its name (Main, FB_Pump, FB_Pump.Run).");
    let device = || text("The PLC, when the project has several.");
    let hash = || text("The hash from reading: writes only if the item is unchanged since.");
    let path = || {
        text("A JSON pointer to the part, such as /networks/0 or /0/design/widgets/3; empty: all of it.")
    };
    let how = || json!({ "type": "string", "enum": ["set", "insert", "remove"], "description": "With path: set (standard) replaces the part, or adds to a list with - as the last index; insert puts it before that place in a list; remove takes it away." });
    let setup = || json!({ "type": "string", "enum": headless_design::setup_names(), "description": "Which setup." });
    let any = |about: &str| json!({ "description": about });
    vec![
        ("project_info", "The project", "Name, PLCs with their tasks and libraries, visualizations and tests.", json!({}), &[], true),
        ("new_project", "Make the project", "Makes the project file this server is started with, when it does not exist, from a template (list_templates).",
            json!({ "template": text("The template's ID (standard: org.procerion.runtime-starter, an empty program on the Procerion Runtime)."), "name": text("The project's name."), "hardware": text("IDs of the template's hardware, with commas.") }), &[], false),
        ("list_items", "List the items", "Programs, blocks, types, I/O and device settings, with id, kind, language and hash.", json!({}), &[], true),
        ("read_item", "Read an item", "The ST of an item (for a diagram the ST it builds to), I/O channels or settings.", json!({ "item": item(), "device": device() }), &["item"], true),
        ("write_item", "Write an item", "New ST for a program, block, type, method or variable list; the whole text.", json!({ "item": item(), "text": text("The whole new text."), "hash": hash(), "device": device() }), &["item", "text"], false),
        ("add_item", "Add an item", "A new program, block, type, variable list or method. With language fbd, ladder or sfc it is a diagram.",
            json!({
                "kind": { "type": "string", "enum": ["program", "function_block", "function", "gvl", "dut", "interface", "class", "method", "property"] },
                "name": text("The name."),
                "text": text("The whole ST; without it an empty one is made."),
                "language": { "type": "string", "enum": ["st", "fbd", "ladder", "sfc"], "description": "st when left out. FBD and Ladder for programs, SFC also for function blocks." },
                "declarations": text("For a diagram: its variables, from VAR to END_VAR."),
                "diagram": any("For a diagram: its content (describe_format)."),
                "parent": text("The block a method or property belongs to."),
                "returns": text("The type a function, method or property returns."),
                "device": device(),
            }), &["kind", "name"], false),
        ("rename_item", "Rename an item", "The new name, also where the project uses it.", json!({ "item": item(), "name": text("The new name."), "device": device() }), &["item", "name"], false),
        ("remove_item", "Remove an item", "Removes an item. One that is used is kept, unless force is true.", json!({ "item": item(), "force": { "type": "boolean" }, "device": device() }), &["item"], false),
        ("describe_format", "Describe a format", "How a diagram or a setup is written, with an example. Read it before writing one.",
            json!({ "topic": { "type": "string", "enum": headless_design::format_names() } }), &["topic"], true),
        ("read_diagram", "Read a diagram", "An FBD, Ladder or SFC diagram as JSON, with its declarations.", json!({ "item": item(), "path": path(), "device": device() }), &["item"], true),
        ("write_diagram", "Write a diagram", "New declarations, a new diagram, or a part of it. The answer's problems say what keeps it from building.",
            json!({ "item": item(), "declarations": text("The variables, from VAR to END_VAR."), "diagram": any("The diagram, or the part at path."), "path": path(), "edit": how(), "hash": hash(), "device": device() }), &["item"], false),
        ("read_setup", "Read a setup", "Alarms, HMI (visualizations), scope views, traces, recipes, data sources and the like, as JSON.", json!({ "setup": setup(), "path": path(), "device": device() }), &["setup"], true),
        ("write_setup", "Write a setup", "A new setup, or a part of it. The value null removes it.",
            json!({ "setup": setup(), "value": any("The setup, or the part at path."), "path": path(), "edit": how(), "device": device() }), &["setup"], false),
        ("list_scope_views", "List the scope's analyses", "The installed analyses (power, control, ventilation) with their inputs, settings and ready views for scope_views.", json!({}), &[], true),
        ("get_tasks", "The tasks", "The PLC's tasks with interval, priority and the programs they call.", json!({ "device": device() }), &[], true),
        ("set_tasks", "Set the tasks", "All the tasks: [{\"name\": \"Main\", \"interval_ms\": 100, \"priority\": 1, \"calls\": [{\"program\": \"Main\", \"instance\": \"MainInstance\"}]}].",
            json!({ "tasks": { "type": "array", "items": { "type": "object" } }, "device": device() }), &["tasks"], false),
        ("list_devices", "Devices to add", "The PLCs and devices add_device can add.", json!({}), &[], true),
        ("add_device", "Add a device", "A PLC or other device by its model.", json!({ "model": text("The model from list_devices."), "name": text("Its name in the project.") }), &["model"], false),
        ("list_libraries", "Libraries to add", "The libraries with their blocks.", json!({}), &[], true),
        ("add_library", "Add a library", "Adds a library, or changes to the version.", json!({ "library": text("The id from list_libraries."), "version": text("The version; the newest when left out."), "device": device() }), &["library"], false),
        ("check", "Check the program", "Check ST for all programs of the PLC, and the build's own checks. Quick; use it after each change.", json!({ "device": device() }), &[], true),
        ("analyze", "Static analysis", "Variables written by several tasks, outputs written twice, unused names, loops and more.", json!({}), &[], true),
        ("build", "Build the program", "Compiles the program package. Says also what HMI, traces and recipes name that the program does not have.",
            json!({ "target": { "type": "string", "enum": ["pc", "linux-arm"], "description": "The PLC's own when left out." }, "save_as": text("Keep the package as exports/<name>.prcpkg."), "device": device() }), &[], false),
        ("variables", "The built variables", "Paths and types of the program built last, as HMI, traces and recipes name them.", json!({ "filter": text("Only paths that contain this.") }), &[], true),
        ("get_tests", "The tests", "The test cases of function blocks and functions.", json!({}), &[], true),
        ("set_tests", "Set the tests", "All the test cases; a function's result is the column OUT: [{\"name\": \"up\", \"pou\": \"FB_Ramp\", \"cycle_ms\": 10, \"columns\": [\"Target\", \"Value\"], \"rows\": [{\"at_ms\": 0, \"values\": {\"Target\": \"2.0\", \"Value\": \"1.0\"}}, {\"at_ms\": 30, \"values\": {\"Value\": \"2.0 ± 0.01\"}}]}].",
            json!({ "tests": { "type": "array", "items": { "type": "object" } } }), &["tests"], false),
        ("run_tests", "Run the tests", "Runs the tests, or the one named, on this computer's runtime.", json!({ "name": text("One test's name.") }), &[], false),
        ("simulate", "Simulate the program", "Runs the program on this computer with a simulated clock, much faster than real time: writes values at given times and tells what the others did. It builds first when needed. See describe_format simulation.", json!({
            "duration_s": number("How long the program runs, on its own clock."),
            "record": texts("Numbers, BOOL and TIME to follow: a table, first, last, minimum, maximum, mean and RMS."),
            "watch": texts("States and texts: when each changes."),
            "steps": { "type": "array", "items": { "type": "object" }, "description": "What is written when: [{\"at_s\": 5, \"set\": {\"Start\": true}, \"force\": {\"Sensor\": 20.5}, \"release\": [\"Valve\"]}]." },
            "trace": text("A trace of the project whose channels are recorded too."),
            "record_from_s": number("The recording begins here; before it the program is only run. For a few seconds of fine samples late in a run."),
            "sample_ms": number("Between two samples; every scan of a short run when left out."),
            "cycle_ms": number("The scan; the fastest task's interval when left out."),
            "start_utc": text("What UTC_SECONDS() begins with, such as 2026-12-29T06:00:00Z."),
            "points": number("Rows in the table (11)."),
            "limit_s": number("The real time it may take (60, at most 300)."),
            "save_as": text("Keep the samples as exports/<name>.pscope, for the scope and the tools below."),
            "device": device(),
        }), &["duration_s"], false),
        ("read_recording", "Read a recording", "What the channels of a recording did in a stretch of it, with a table and the events.", json!({
            "recording": text("The file's name in exports, such as start.pscope."),
            "channels": text("The channels, with commas between; all when left out."),
            "from_s": number("From this time."), "to_s": number("To this time."), "points": number("Rows in the table (11, at most 200)."),
        }), &["recording"], true),
        ("analyse_recording", "Analyse a recording", "Gives a recording to the scope's analyses (power, control loops, ventilation) and tells what their panels show.", json!({
            "recording": text("The file's name in exports."),
            "view": text("A scope view of the project; its analyses are used."),
            "tool": text("Or an analysis by its key from list_scope_views."),
            "inputs": { "type": "object", "description": "With tool: the channel of each input by its id. Left out, they are proposed from the names." },
            "settings": { "type": "object", "description": "With tool: the settings by id." },
            "at_s": number("The moment to look at; the end when left out."),
            "panels": text("Only these panels, with commas between. Left out: all but the curves, which are named in more_panels."),
            "device": device(),
        }), &["recording"], true),
        ("export", "Export", "A report (html, html-source, json, json-source, md), I/O list (io-csv, mapping-csv) or program (st, plcopen). With save_as in the folder exports beside the project, else in the answer.",
            json!({ "format": { "type": "string", "enum": ["html", "html-source", "json", "json-source", "md", "io-csv", "mapping-csv", "st", "plcopen"] }, "item": text("One program, for st and plcopen."), "save_as": text("A file name, such as report.html."), "device": device() }), &["format"], false),
        ("export_diagrams", "Diagrams as pages", "Switches on the export of FBD, Ladder and SFC as SVG pages in the folder diagrams beside the project, and writes them.", json!({ "paper": { "type": "string", "enum": ["A3", "A4", "ANSI-B"] } }), &[], false),
    ]
}

/// The arguments of one call.
struct Given<'a>(&'a Map<String, Value>);
impl<'a> Given<'a> {
    fn text(&self, name: &str) -> Result<Option<&'a str>, String> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) => Ok(Some(text)),
            Some(_) => Err(format!("{name} is a text.")),
        }
    }
    fn need(&self, name: &str) -> Result<&'a str, String> {
        self.text(name)?
            .ok_or_else(|| format!("{name} is missing."))
    }
    /// JSON, also when it was sent as text.
    fn json(&self, name: &str) -> Result<Option<Value>, String> {
        match self.0.get(name) {
            Some(Value::String(text)) if text.trim_start().starts_with(['{', '[']) => {
                serde_json::from_str(text)
                    .map(Some)
                    .map_err(|e| format!("{name}: {e}"))
            }
            other => Ok(other.cloned()),
        }
    }
}

impl Given<'_> {
    fn number(&self, name: &str) -> Result<Option<f64>, String> {
        match self.0.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_f64()
                .or_else(|| value.as_str()?.trim().parse().ok())
                .map(Some)
                .ok_or_else(|| format!("{name} is a number.")),
        }
    }
}

impl Agent {
    /// A recording that is there already.
    fn recording(&self, name: &str) -> Result<PathBuf, String> {
        let file = self.export_file(name, &["pscope"])?;
        if file.is_file() {
            return Ok(file);
        }
        let folder = std::fs::read_dir(self.path.with_file_name(EXPORTS));
        let mut there: Vec<_> = folder
            .into_iter()
            .flatten()
            .flatten()
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .filter(|f| f.to_ascii_lowercase().ends_with(".pscope"))
            .collect();
        there.sort();
        Err(if there.is_empty() {
            "There are no recordings yet. simulate makes one with save_as.".into()
        } else {
            format!(
                "There is no recording {name}. There are: {}.",
                there.join(", ")
            )
        })
    }

    /// The project as it is on disk now.
    fn open(&mut self) -> Result<&mut Session, String> {
        let old = match self.session.take() {
            Some(session) if !session.stale() => return Ok(self.session.insert(session)),
            old => old,
        };
        if !self.path.is_file() {
            return Err(format!(
                "There is no project at {} yet. Make it with new_project.",
                self.path.display()
            ));
        }
        let mut session = Session::open(&self.path)?;
        if let Some(old) = old {
            session.built = old.built;
            session.simulated = old.simulated;
        }
        Ok(self.session.insert(session))
    }

    /// A file of the agent's own: a plain name in the folder beside the project.
    fn export_file(&self, name: &str, endings: &[&str]) -> Result<PathBuf, String> {
        let plain = !name.is_empty()
            && name.len() <= 100
            && !name.starts_with('.')
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || " ._-".contains(c));
        let ending = endings
            .iter()
            .any(|e| name.to_ascii_lowercase().ends_with(&format!(".{e}")));
        if !plain || !ending {
            return Err(format!(
                "save_as is a plain file name that ends with .{}.",
                endings.join(" or .")
            ));
        }
        let folder = self.path.with_file_name(EXPORTS);
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(folder.join(name))
    }

    fn work(&mut self, name: &str, given: Given) -> Result<Value, String> {
        let device = given.text("device")?;
        match name {
            "describe_format" => {
                return headless_design::format_text(given.need("topic")?).map(Value::String)
            }
            "list_devices" => return Ok(headless::devices()),
            "list_libraries" => return Ok(headless::libraries()),
            "list_scope_views" => return Ok(headless_design::scope_views()),
            "read_recording" => {
                return headless_run::read_recording(
                    &self.recording(given.need("recording")?)?,
                    given.text("channels")?,
                    given.number("from_s")?,
                    given.number("to_s")?,
                    given.number("points")?.map(|n| n as usize),
                )
            }
            "analyse_recording" => {
                let file = self.recording(given.need("recording")?)?;
                let (inputs, settings) = (given.json("inputs")?, given.json("settings")?);
                return self.open()?.analyse(
                    &file,
                    device,
                    headless_run::Analysis {
                        view: given.text("view")?,
                        tool: given.text("tool")?,
                        inputs: inputs.as_ref(),
                        settings: settings.as_ref(),
                        at_s: given.number("at_s")?,
                        panels: given.text("panels")?,
                    },
                );
            }
            "new_project" => {
                let template = given
                    .text("template")?
                    .unwrap_or("org.procerion.runtime-starter");
                let session = Session::create(
                    &self.path,
                    template,
                    given.text("name")?,
                    given.text("hardware")?,
                )?;
                return Ok(self.session.insert(session).info());
            }
            _ => {}
        }
        let file = match (name, given.text("save_as")?) {
            ("simulate", Some(file)) => Some(self.export_file(file, &["pscope"])?),
            ("build", Some(file)) => Some(self.export_file(file, &["prcpkg"])?),
            ("export", Some(file)) => Some(self.export_file(
                file,
                match given.need("format")? {
                    "html" | "html-source" => &["html"],
                    "json" | "json-source" => &["json"],
                    "md" => &["md"],
                    "st" => &["st"],
                    "plcopen" => &["xml"],
                    _ => &["csv"],
                },
            )?),
            _ => None,
        };
        let session = self.open()?;
        let path = given.text("path")?.unwrap_or("");
        let edit = Edit::named(given.text("edit")?.unwrap_or(""))?;
        Ok(match name {
            "project_info" => session.info(),
            "list_items" => session.list(),
            "read_item" => session.read(given.need("item")?, device)?,
            "write_item" => session.write(
                given.need("item")?,
                device,
                given.need("text")?,
                given.text("hash")?,
            )?,
            "add_item" => {
                let (kind, name) = (given.need("kind")?, given.need("name")?);
                match given.text("language")?.unwrap_or("st") {
                    "st" => session.add(
                        kind,
                        name,
                        device,
                        given.text("parent")?,
                        given.text("returns")?,
                        given.text("text")?,
                    )?,
                    language => session.add_diagram(
                        kind,
                        name,
                        device,
                        language,
                        given.text("declarations")?,
                        given.json("diagram")?,
                    )?,
                }
            }
            "rename_item" => session.rename(given.need("item")?, device, given.need("name")?)?,
            "remove_item" => session.remove(
                given.need("item")?,
                device,
                given.0.get("force") == Some(&json!(true)),
            )?,
            "read_diagram" => session.diagram(given.need("item")?, device, path)?,
            "write_diagram" => {
                let (declarations, diagram) = (given.text("declarations")?, given.json("diagram")?);
                if declarations.is_none() && diagram.is_none() && edit != Edit::Remove {
                    return Err("Give declarations, diagram or both.".into());
                }
                session.set_diagram(
                    given.need("item")?,
                    device,
                    declarations,
                    diagram,
                    path,
                    edit,
                    given.text("hash")?,
                )?
            }
            "read_setup" => session.setup(given.need("setup")?, device, path)?,
            "write_setup" => {
                let value = given.json("value")?;
                if value.is_none() && edit != Edit::Remove {
                    return Err("value is missing.".into());
                }
                session.set_setup(
                    given.need("setup")?,
                    device,
                    path,
                    edit,
                    value.unwrap_or_default(),
                )?
            }
            "get_tasks" => session.tasks(device, None)?,
            "set_tasks" => session.tasks(
                device,
                Some(&given.json("tasks")?.ok_or("tasks is missing.")?.to_string()),
            )?,
            "add_device" => session.add_device(given.need("model")?, given.text("name")?)?,
            "add_library" => {
                session.add_library(given.need("library")?, given.text("version")?, device)?
            }
            "check" => session.check(device)?,
            "analyze" => session.analyze()?,
            "build" => {
                let mut answer = session.build(device, given.text("target")?, file.as_deref())?;
                if file.is_none() {
                    answer.as_object_mut().map(|a| a.remove("file"));
                }
                answer
            }
            "variables" => session.variables(given.text("filter")?.unwrap_or(""))?,
            "get_tests" => session.tests(None)?,
            "set_tests" => session.tests(Some(
                &given.json("tests")?.ok_or("tests is missing.")?.to_string(),
            ))?,
            "run_tests" => session.test(given.text("name")?)?,
            "simulate" => {
                let mut setup = Map::new();
                for (key, value) in given.0.iter() {
                    if !["save_as", "device"].contains(&key.as_str()) && !value.is_null() {
                        // A list sent as text is taken too.
                        let value = match key.as_str() {
                            "record" | "watch" | "steps" => given.json(key)?.unwrap_or_default(),
                            _ => value.clone(),
                        };
                        setup.insert(key.clone(), value);
                    }
                }
                session.simulate(device, &Value::Object(setup), file.as_deref())?
            }
            "export" => {
                let text = session.export(given.need("format")?, device, given.text("item")?)?;
                match file {
                    Some(file) => {
                        std::fs::write(&file, &text)
                            .map_err(|e| format!("{}: {e}", file.display()))?;
                        json!({ "file": file.display().to_string(), "bytes": text.len() })
                    }
                    None => Value::String(text),
                }
            }
            "export_diagrams" => session.diagrams(given.text("paper")?)?,
            _ => return Err(format!("There is no tool {name}.")),
        })
    }
}

/// Whether a text among the arguments has the pragma that carries C++ into the program.
fn has_external(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            text
            .split('{')
            .skip(1)
            .any(|after| after.trim_start().get(..8).is_some_and(|w| w.eq_ignore_ascii_case("external")))
            // JSON sent as text may hide it behind escapes.
            || serde_json::from_str::<Value>(text).is_ok_and(|inner| !inner.is_string() && has_external(&inner))
        }
        Value::Array(list) => list.iter().any(has_external),
        Value::Object(object) => object.values().any(has_external),
        _ => false,
    }
}

/// The tools as MCP lists them; the assistant panel offers them too.
pub fn tools() -> Vec<Value> {
    tool_table()
        .into_iter()
        .map(|(name, title, description, properties, required, reads)| {
            json!({
                "name": name, "title": title, "description": description,
                "inputSchema": { "type": "object", "properties": properties, "required": required, "additionalProperties": false },
                "annotations": { "readOnlyHint": reads, "destructiveHint": name == "remove_item", "openWorldHint": false },
            })
        })
        .collect()
}

/// Calls a tool with its arguments.
pub type Caller = Box<dyn FnMut(&str, &Value) -> Result<String, String>>;

/// The tools without the program around them, for the assistant panel's tests.
#[cfg(test)]
pub fn caller(path: &Path) -> Caller {
    use procerion_mcp::Tools;
    let mut agent = Agent {
        path: path.to_owned(),
        session: None,
    };
    Box::new(move |name, input| {
        agent
            .call(name, input)
            .unwrap_or_else(|| Err(format!("There is no tool {name}.")))
    })
}

impl procerion_mcp::Tools for Agent {
    fn instructions(&self) -> String {
        INSTRUCTIONS.into()
    }

    fn list(&self) -> Vec<Value> {
        tools()
    }

    fn call(&mut self, name: &str, arguments: &Value) -> Option<Result<String, String>> {
        let (_, _, _, properties, _, _) = tool_table().into_iter().find(|t| t.0 == name)?;
        let empty = Map::new();
        let given = arguments.as_object().unwrap_or(&empty);
        if let Some(unknown) = given.keys().find(|k| properties.get(k.as_str()).is_none()) {
            return Some(Err(format!("{name} does not take {unknown}.")));
        }
        if has_external(arguments) {
            return Some(Err("C++ in {external …} is not written from here: tests run on this computer. The user can write it in Studio.".into()));
        }
        let started = std::time::SystemTime::now();
        let answer = self.work(name, Given(given));
        crate::build::discard_since(started);
        if answer.is_err() {
            // Whatever was half done is not in the file: read it again.
            if let (Some(old), Ok(session)) = (self.session.take(), self.open()) {
                session.built = old.built;
                session.simulated = old.simulated;
            }
        }
        Some(answer.and_then(|answer| {
            let text = match answer {
                Value::String(text) => text,
                answer => headless_run::written(&answer),
            };
            if text.len() > MAX_ANSWER {
                return Err(format!(
                    "The answer is {} KB, too long to give whole. {}",
                    text.len() / 1024,
                    match name {
                        "read_diagram" | "read_setup" => "Ask for a part with path.",
                        "export" => "Give save_as to write it to a file.",
                        _ => "Ask for less.",
                    }
                ));
            }
            Ok(text)
        }))
    }
}

/// Serves until standard input ends. Gives the exit code.
pub fn run(path: &Path) -> i32 {
    let agent = Agent {
        path: path.to_owned(),
        session: None,
    };
    procerion_mcp::serve(procerion_mcp::Server::with_tools(Box::new(agent)), MAX_LINE);
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use procerion_mcp::Tools;

    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_tool_takes_its_own_arguments_and_writes_only_beside_the_project() {
        let folder =
            Folder(std::env::temp_dir().join(format!("procerion-agent-{}", std::process::id())));
        std::fs::create_dir_all(&folder.0).unwrap();
        let mut agent = Agent {
            path: folder.0.join("A.procerion"),
            session: None,
        };
        assert!(agent.call("fly", &json!({})).is_none());
        assert!(agent
            .call("check", &json!({ "devise": "x" }))
            .unwrap()
            .unwrap_err()
            .contains("devise"));
        assert!(agent
            .call("project_info", &json!({}))
            .unwrap()
            .unwrap_err()
            .contains("new_project"));
        for hidden in [
            json!("x := 1; { External foo(); }"),
            json!([{ "code": "{external a}" }]),
            json!("[\"{\\u0065xternal a}\"]"),
        ] {
            let answer = agent
                .call("write_diagram", &json!({ "item": "A", "diagram": hidden }))
                .unwrap();
            assert!(answer.unwrap_err().contains("C++"));
        }
        assert!(!has_external(&json!("{\"a\": 1} (* external *)")));
        for wrong in [
            "../x.html",
            "C:\\x.html",
            "a/b.html",
            "x.exe",
            ".html",
            "A.procerion",
        ] {
            assert!(agent.export_file(wrong, &["html"]).is_err(), "{wrong}");
        }
        assert_eq!(
            agent.export_file("My report.html", &["html"]).unwrap(),
            folder.0.join("exports").join("My report.html")
        );
    }

    #[test]
    fn every_tool_has_a_schema_with_its_required_arguments() {
        let agent = Agent {
            path: PathBuf::new(),
            session: None,
        };
        for tool in agent.list() {
            let schema = &tool["inputSchema"];
            for needed in schema["required"].as_array().unwrap() {
                assert!(
                    schema["properties"].get(needed.as_str().unwrap()).is_some(),
                    "{tool}"
                );
            }
            assert!(tool["description"].as_str().unwrap().len() > 20);
        }
    }
}
