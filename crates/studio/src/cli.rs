//! `procerion-cli` (Studio 0.999.376): Studio's work on a project from the command line, for scripts,
//! CI and agents. The program of that name starts Studio with `--cli`; this is what then runs.
//! The answer is one JSON object on stdout with `ok`; the exit code is 0 when `ok`, 1 when the
//! work did not succeed, 2 when the command is not understood.
use crate::headless::{self, Session};
use crate::headless_design::{self, Edit};
use crate::headless_run;
use serde_json::{json, Value};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const FLAG: &str = "--cli";

pub const HELP: &str = "\
procerion-cli: work on a Procerion project without the window.

  procerion-cli <command> [<project.procerion>] [arguments] [--device <PLC>] [--language en|nb|de|fr]

Projects
  templates                                 the templates to start from
  new <project> [--template ID] [--name N] [--hardware ID,ID]
                                            a new project (default: org.procerion.runtime-starter)
  devices                                   the PLCs and devices that can be added
  add-device <project> <model> [--name N]
  info <project>                            devices, tasks, libraries, tests
  list <project>                            programs, blocks, types and the rest, with id and hash
  read <project> <item> [--out F]           the content; a diagram as the ST it builds to
  write <project> <item> --from F [--hash H]  new ST; with --hash only if it is what was read
  add <project> --kind K --name N [--from F] [--returns TYPE] [--parent BLOCK]
      [--as fbd|ladder|sfc] [--declarations F]  as a diagram: F is its JSON and its variables
      K: program function_block function gvl dut interface class method property
  rename <project> <item> --name N          also where it is used
  remove <project> <item> [--force]         --force: even when it is used
  tasks <project> [--from F]                the tasks as JSON, or set them
  diagram <project> <item> [--path P]       an FBD, Ladder or SFC diagram as JSON, with its declarations
  write-diagram <project> <item> [--from F] [--declarations F] [--path P] [--edit E] [--hash H]
  setup <project> <setup> [--path P]        alarms, HMI, scope views, recipes and the like as JSON
  write-setup <project> <setup> [--from F] [--path P] [--edit E]
      P: a JSON pointer to a part, such as /networks/0; E: set insert remove
  formats [<topic>]                         how a diagram or setup is written, with an example
  scope-views                               the scope's installed analyses and their ready views
  libraries                                 the libraries that can be added
  add-library <project> <id> [--version V]  adds it, or changes to that version

Checking and building
  check <project>                           Check ST and the build's own checks
  analyze <project>                         the static analysis
  build <project> [--target linux-arm|pc] [--out F] [--variables TEXT]
                                            also gives the built variables that contain TEXT
  tests <project> [--from F]                the test cases as JSON, or set them
  test <project> [--name N]                 runs them on this computer

Simulating (formats simulation)
  simulate <project> --from F [--out REC.pscope]
                                            the whole program on this computer, faster than real time
  recording <REC.pscope> [--channels A,B] [--start S] [--end S] [--points N]
  analyse <project> <REC.pscope> --view NAME | --tool KEY [--inputs JSON] [--settings JSON]
      [--at S] [--panels P,P]               what the scope's analyses show of a recording

Exporting
  export <project> --format FORMAT [--item PROGRAM] [--out F]
      FORMAT: html html-source json json-source md io-csv mapping-csv st plcopen
  diagrams <project> [--paper A3|A4|ANSI-B]  the diagrams as pages for the electrical design

For an agent
  mcp <project>                             serves the above to an AI assistant (MCP, docs/MCP.md)

F is a file; - is standard input or output. An item is an id from list, or a name (Main, Pump,
Motor.Run). Every answer is one JSON object with \"ok\"; exit code 0 ok, 1 not ok, 2 wrong command.
Changes are saved to the project file at once. Studio asks what to do when the file it has open was
changed here. Nothing is sent to a PLC.
";

struct Arguments {
    words: Vec<String>,
    options: Vec<(String, String)>,
}

/// The options each command takes; `force` alone has no value.
fn allowed(command: &str) -> Option<(&'static [&'static str], usize, usize)> {
    Some(match command {
        "templates" | "libraries" | "devices" | "scope-views" => (&[], 0, 0),
        "formats" => (&[], 0, 1),
        "mcp" => (&[], 1, 1),
        "diagram" | "setup" => (&["path", "out", "device"], 2, 2),
        "write-diagram" => (
            &["from", "declarations", "path", "edit", "hash", "device"],
            2,
            2,
        ),
        "write-setup" => (&["from", "path", "edit", "device"], 2, 2),
        "new" => (&["template", "name", "hardware"], 1, 1),
        "add-device" => (&["name"], 2, 2),
        "info" | "list" | "analyze" => (&[], 1, 1),
        "read" => (&["out", "device"], 2, 2),
        "write" => (&["from", "hash", "device"], 2, 2),
        "add" => (
            &[
                "kind",
                "name",
                "from",
                "returns",
                "parent",
                "as",
                "declarations",
                "device",
            ],
            1,
            1,
        ),
        "rename" => (&["name", "device"], 2, 2),
        "remove" => (&["force", "device"], 2, 2),
        "tasks" => (&["from", "device"], 1, 1),
        "add-library" => (&["version", "device"], 2, 2),
        "check" => (&["device"], 1, 1),
        "build" => (&["target", "out", "variables", "device"], 1, 1),
        "simulate" => (&["from", "out", "device"], 1, 1),
        "recording" => (&["channels", "start", "end", "points"], 1, 1),
        "analyse" => (
            &[
                "view", "tool", "inputs", "settings", "at", "panels", "device",
            ],
            2,
            2,
        ),
        "tests" => (&["from"], 1, 1),
        "test" => (&["name"], 1, 1),
        "export" => (&["format", "item", "out", "device"], 1, 1),
        "diagrams" => (&["paper"], 1, 1),
        _ => return None,
    })
}

impl Arguments {
    fn parse(command: &str, args: &[String]) -> Result<Self, String> {
        let (options, least, most) =
            allowed(command).ok_or_else(|| format!("There is no command {command}."))?;
        let mut found = Self {
            words: Vec::new(),
            options: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let Some(name) = arg.strip_prefix("--") else {
                found.words.push(arg.clone());
                continue;
            };
            if name != "language" && !options.contains(&name) {
                return Err(format!("{command} does not take --{name}."));
            }
            if found.get(name).is_some() {
                return Err(format!("--{name} is given twice."));
            }
            let value = if name == "force" {
                String::new()
            } else {
                args.next()
                    .ok_or_else(|| format!("--{name} needs a value."))?
                    .clone()
            };
            found.options.push((name.into(), value));
        }
        if !(least..=most).contains(&found.words.len()) {
            return Err(format!(
                "{command} takes {least} argument(s) besides its options, not {}.",
                found.words.len()
            ));
        }
        Ok(found)
    }
    fn get(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
    fn need(&self, name: &str) -> Result<&str, String> {
        self.get(name)
            .ok_or_else(|| format!("--{name} is missing."))
    }
}

/// What went wrong: the command as typed (exit code 2), or the work (1).
#[derive(Debug)]
enum Failure {
    Usage(String),
    Work(String),
}
impl From<String> for Failure {
    fn from(text: String) -> Self {
        Self::Work(text)
    }
}

/// A path as the user wrote it, from the folder the command was started in; Studio itself runs
/// in its resource folder.
fn place(base: &Path, path: &str) -> PathBuf {
    let path = base.join(path);
    std::path::absolute(&path).unwrap_or(path)
}

fn text_of(base: &Path, from: Option<&str>) -> Result<Option<String>, Failure> {
    let Some(from) = from else { return Ok(None) };
    let mut bytes = Vec::new();
    if from == "-" {
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
    } else {
        bytes = std::fs::read(place(base, from)).map_err(|e| format!("{from}: {e}"))?;
    }
    let text = String::from_utf8(bytes).map_err(|_| format!("{from} is not UTF-8 text."))?;
    Ok(Some(
        text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned(),
    ))
}

/// Text to a file (told in the answer) or to stdout in place of the answer.
fn give(base: &Path, out: Option<&str>, text: String) -> Result<Reply, Failure> {
    Ok(match out {
        Some("-") => Reply::Text(text),
        Some(out) => {
            let path = place(base, out);
            std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
            Reply::Json(json!({ "file": path.display().to_string(), "bytes": text.len() }))
        }
        None => Reply::Json(json!({ "text": text })),
    })
}

#[derive(Debug)]
enum Reply {
    Json(Value),
    Text(String),
}

fn work(base: &Path, command: &str, args: &[String]) -> Result<Reply, Failure> {
    let args = Arguments::parse(command, args).map_err(Failure::Usage)?;
    let need = |name: &str| args.need(name).map_err(Failure::Usage);
    match command {
        "templates" => return Ok(Reply::Json(headless::templates())),
        "libraries" => return Ok(Reply::Json(headless::libraries())),
        "devices" => return Ok(Reply::Json(headless::devices())),
        "scope-views" => return Ok(Reply::Json(headless_design::scope_views())),
        "formats" => {
            return Ok(match args.words.first() {
                Some(topic) => Reply::Text(headless_design::format_text(topic)?),
                None => Reply::Json(json!({ "formats": headless_design::format_names() })),
            })
        }
        _ => {}
    }
    let path = place(base, &args.words[0]);
    if command == "new" {
        let template = args
            .get("template")
            .unwrap_or("org.procerion.runtime-starter");
        let session = Session::create(&path, template, args.get("name"), args.get("hardware"))?;
        return Ok(Reply::Json(session.info()));
    }
    let number = |name: &str| -> Result<Option<f64>, Failure> {
        let text = args.get(name);
        text.map(|t| {
            t.parse()
                .map_err(|_| Failure::Usage(format!("--{name} is a number.")))
        })
        .transpose()
    };
    if command == "recording" {
        return Ok(Reply::Json(headless_run::read_recording(
            &path,
            args.get("channels"),
            number("start")?,
            number("end")?,
            number("points")?.map(|n| n as usize),
        )?));
    }
    // Mistakes in the command are found before the project is opened.
    match command {
        "write" | "simulate" => _ = need("from")?,
        "rename" => _ = need("name")?,
        "export" => _ = need("format")?,
        "add" => {
            need("kind")?;
            need("name")?;
        }
        _ => {}
    }
    let from = text_of(base, args.get("from"))?;
    let declarations = text_of(base, args.get("declarations"))?;
    let part = args.get("path").unwrap_or("");
    let edit = Edit::named(args.get("edit").unwrap_or("")).map_err(Failure::Usage)?;
    let value = |text: Option<&String>| -> Result<Option<Value>, Failure> {
        let value = text.map(|t| serde_json::from_str(t)).transpose();
        value.map_err(|e| Failure::Work(format!("--from is not JSON: {e}")))
    };
    if command == "write-setup" && from.is_none() && edit != Edit::Remove {
        return Err(Failure::Usage("--from is missing.".into()));
    }
    if command == "write-diagram"
        && from.is_none()
        && declarations.is_none()
        && edit != Edit::Remove
    {
        return Err(Failure::Usage(
            "--from or --declarations is missing.".into(),
        ));
    }
    let mut session = Session::open(&path)?;
    let device = args.get("device");
    let item = args.words.get(1).map(String::as_str).unwrap_or("");
    Ok(Reply::Json(match command {
        "info" => session.info(),
        "list" => session.list(),
        "read" => {
            let answer = session.read(item, device)?;
            match (args.get("out"), answer["text"].as_str()) {
                (Some(out), Some(text)) => return give(base, Some(out), text.to_owned()),
                _ => answer,
            }
        }
        "write" => session.write(
            item,
            device,
            from.as_deref().unwrap_or(""),
            args.get("hash"),
        )?,
        "diagram" | "setup" => {
            let (answer, key) = if command == "diagram" {
                (session.diagram(item, device, part)?, "diagram")
            } else {
                (session.setup(item, device, part)?, "value")
            };
            match args.get("out") {
                Some(out) => {
                    let text = serde_json::to_string_pretty(&answer[key]).unwrap_or_default();
                    return give(base, Some(out), text + "\n");
                }
                None => answer,
            }
        }
        "write-diagram" => session.set_diagram(
            item,
            device,
            declarations.as_deref(),
            value(from.as_ref())?,
            part,
            edit,
            args.get("hash"),
        )?,
        "write-setup" => {
            let new = value(from.as_ref())?.unwrap_or_default();
            session.set_setup(item, device, part, edit, new)?
        }
        "add" if args.get("as").is_some_and(|l| l != "st") => session.add_diagram(
            need("kind")?,
            need("name")?,
            device,
            need("as")?,
            declarations.as_deref(),
            value(from.as_ref())?,
        )?,
        "add" => session.add(
            need("kind")?,
            need("name")?,
            device,
            args.get("parent"),
            args.get("returns"),
            from.as_deref(),
        )?,
        "rename" => session.rename(item, device, need("name")?)?,
        "remove" => session.remove(item, device, args.get("force").is_some())?,
        "tasks" => session.tasks(device, from.as_deref())?,
        "add-device" => session.add_device(item, args.get("name"))?,
        "add-library" => session.add_library(item, args.get("version"), device)?,
        "check" => session.check(device)?,
        "analyze" => session.analyze()?,
        "build" => {
            let out = args.get("out").map(|out| place(base, out));
            let mut answer = session.build(device, args.get("target"), out.as_deref())?;
            if let (Some(filter), true) = (args.get("variables"), answer["ok"] == true) {
                answer["variables"] = session.variables(filter)?["variables"].take();
            }
            answer
        }
        "simulate" => {
            let out = args.get("out").map(|out| place(base, out));
            let setup = value(from.as_ref())?.unwrap_or_default();
            session.simulate(device, &setup, out.as_deref())?
        }
        "analyse" => {
            let json = |name: &str| -> Result<Option<Value>, Failure> {
                let text = args.get(name);
                text.map(|t| {
                    serde_json::from_str(t)
                        .map_err(|e| Failure::Usage(format!("--{name} is not JSON: {e}")))
                })
                .transpose()
            };
            let (inputs, settings) = (json("inputs")?, json("settings")?);
            let asked = headless_run::Analysis {
                view: args.get("view"),
                tool: args.get("tool"),
                inputs: inputs.as_ref(),
                settings: settings.as_ref(),
                at_s: number("at")?,
                panels: args.get("panels"),
            };
            session.analyse(&place(base, item), device, asked)?
        }
        "tests" => session.tests(from.as_deref())?,
        "test" => session.test(args.get("name"))?,
        "export" => {
            let text = session.export(need("format")?, device, args.get("item"))?;
            return give(base, args.get("out"), text);
        }
        "diagrams" => session.diagrams(args.get("paper"))?,
        _ => return Err(Failure::Usage(format!("There is no command {command}."))),
    }))
}

/// Runs the command after `--cli`; `base` is the folder it was started in. Gives the exit code.
pub fn run(base: &Path, args: &[String]) -> i32 {
    // Reading a large project goes deeper than the main thread's stack on Windows (1 MB) allows.
    std::thread::scope(|scope| {
        let work = std::thread::Builder::new()
            .stack_size(32 * 1024 * 1024)
            .spawn_scoped(scope, || run_here(base, args));
        work.map_or(1, |work| work.join().unwrap_or(1))
    })
}

fn run_here(base: &Path, args: &[String]) -> i32 {
    let started = std::time::SystemTime::now();
    if args.first().is_some_and(|a| a == "mcp") {
        crate::i18n::load();
        return match Arguments::parse("mcp", &args[1..]) {
            Ok(found) => {
                if found.get("language").is_none() {
                    crate::i18n::set_index(0);
                }
                crate::mcp_server::run(&place(base, &found.words[0]))
            }
            Err(error) => {
                eprintln!("procerion-cli: {error}");
                2
            }
        };
    }
    let (text, code) = answer(base, args);
    crate::build::discard_since(started);
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(text.as_bytes()).and_then(|_| out.flush());
    code
}

fn answer(base: &Path, args: &[String]) -> (String, i32) {
    crate::i18n::load();
    // The same words on every computer; the user's language only when asked for.
    if !args.iter().any(|a| a == "--language") {
        crate::i18n::set_index(0);
    }
    let Some(command) = args
        .first()
        .filter(|c| !matches!(c.as_str(), "help" | "--help" | "-h"))
    else {
        return (HELP.into(), if args.is_empty() { 2 } else { 0 });
    };
    if matches!(command.as_str(), "--version" | "version") {
        return (format!("procerion-cli {}\n", env!("CARGO_PKG_VERSION")), 0);
    }
    let (mut value, code) = match work(base, command, &args[1..]) {
        Ok(Reply::Text(text)) => return (text, 0),
        Ok(Reply::Json(value)) => {
            let ok = value["ok"].as_bool().unwrap_or(true);
            (value, i32::from(!ok))
        }
        Err(Failure::Work(error)) => (json!({ "error": error }), 1),
        Err(Failure::Usage(error)) => (
            json!({ "error": format!("{error} See procerion-cli help.") }),
            2,
        ),
    };
    value["ok"] = json!(code == 0);
    value["command"] = json!(command);
    (headless_run::written(&value) + "\n", code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Arguments, String> {
        let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
        Arguments::parse(&words[0], &words[1..])
    }

    #[test]
    fn a_command_takes_its_own_arguments_and_no_others() {
        let found = parse("write a.procerion Main --from - --hash 12 --language nb").unwrap();
        assert_eq!(found.words, ["a.procerion", "Main"]);
        assert_eq!(
            (found.get("from"), found.get("hash")),
            (Some("-"), Some("12"))
        );
        assert!(parse("remove a.procerion Pump --force --device PLC").is_ok());
        for wrong in [
            "fly a.procerion",
            "check",
            "check a.procerion b.procerion",
            "check a.procerion --form x",
            "write a.procerion Main --from",
            "new a.procerion --name A --name B",
        ] {
            assert!(parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_help_names_every_command() {
        for command in [
            "templates",
            "libraries",
            "devices",
            "new",
            "info",
            "list",
            "read",
            "write",
            "add",
            "rename",
            "remove",
            "tasks",
            "add-device",
            "add-library",
            "check",
            "analyze",
            "build",
            "tests",
            "test",
            "export",
            "diagrams",
            "diagram",
            "write-diagram",
            "setup",
            "write-setup",
            "formats",
            "scope-views",
            "mcp",
        ] {
            assert!(allowed(command).is_some(), "{command}");
            assert!(HELP.contains(&format!("\n  {command} ")), "{command}");
        }
    }
}
