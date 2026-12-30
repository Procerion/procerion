//! The assistant's draft (Studio 0.999.380): a copy of the project as it stands in Studio, which
//! the assistant changes with the same tools as an AI assistant over MCP (`mcp_server.rs`). The
//! tools run in a program of their own, so Studio's window and project are not touched. When the
//! assistant is done, the difference is one proposal; the user takes it in, and can take it back.
use super::*;
use crate::i18n::{format, tr};
use std::io::{BufRead, Write};
use toml::Value as Toml;

/// How long one call may take: a first build and a simulation are slow.
pub(super) const CALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// What the assistant has in Studio itself, or must not do to a draft.
const LEFT_OUT: [&str; 2] = ["new_project", "export_diagrams"];
/// The tools about Studio as it is now; the draft's tools do the rest.
const LIVE: [&str; 4] = [
    "get_project_overview",
    "find_symbol",
    "get_messages",
    "get_watch_values",
];

type Answer = Result<String, String>;
type Call = (String, Value, mpsc::Sender<Answer>);
use crate::mcp_server::Caller;

/// The tools with a draft: Studio's live ones, and those of the MCP server.
pub(super) fn tools() -> Vec<(String, String, Value)> {
    let live = project_tools()
        .into_iter()
        .filter(|t| LIVE.contains(&t.0.as_str()))
        .map(|(name, about, schema)| {
            let about =
                std::format!("{about} (The project open in Studio, without your draft's changes.)");
            (name, about, schema)
        });
    let draft = crate::mcp_server::tools().into_iter().filter_map(|tool| {
        let name = tool["name"].as_str()?.to_owned();
        (!LEFT_OUT.contains(&name.as_str())).then(|| {
            (
                name,
                tool["description"].as_str().unwrap_or_default().to_owned(),
                tool["inputSchema"].clone(),
            )
        })
    });
    live.chain(draft).collect()
}

pub(super) fn is_draft_tool(name: &str) -> bool {
    !LEFT_OUT.contains(&name) && crate::mcp_server::tools().iter().any(|t| t["name"] == name)
}

pub(super) const PROMPT: &str = "You are the assistant inside Procerion Logic Studio, an IEC 61131-3 PLC \
engineering tool. The users are automation technicians. You help with the whole project, and you can make it: \
programs, diagrams, operator screens, alarms, tests and simulations.

Your draft:
- The tools project_info, list_items, read_item, write_item, add_item, write_diagram, write_setup, build, \
run_tests, simulate and the like work on a draft: a copy of the project as it is open in Studio. When you end \
your turn, Studio shows the user what the draft changes, with a button that takes it into the project. Do the \
whole task in one turn when you can, and check your work, so that the proposal is complete and works.
- Never say that the project is changed: say what the proposal has, and that Take in puts it into the project. \
Studio tells you with the next message what the user did with it. A proposal that is not taken in yet stays in \
the draft, and you go on from it.
- A question needs no draft: answer it.

How to work:
- Read the project first (project_info, list_items). A project without a PLC cannot be built: add one with \
add_device, the Procerion Runtime unless the user names another (list_devices). The program that is there goes \
to the first PLC.
- Use the language the user asks for. SFC, FBD and Ladder are diagrams in Studio with editors of their own: \
make them with add_item and language sfc, fbd or ladder, or write_diagram, never as ST text that imitates them. \
SFC written as text (INITIAL_STEP …) only when the user asks for text.
- An operator screen, also called HMI or visualization, is the setup visualizations in write_setup. Alarms, \
recipes, traces, scope views and data sources are setups too.
- Read describe_format for the topic before you write a diagram or a setup: it has the form and an example.
- Set up the task's calls (set_tasks) so that a new program runs. Then check, build, and use the variables tool \
for the exact paths that screens, traces and recipes need. Fix what they report, and build again.
- Write tests of the function blocks when they carry the logic (set_tests, run_tests), and simulate the whole \
program when timing or a sequence matters. Tell what you ran and what came out, also when something failed.
- For facts about Structured Text, the standard blocks and how to do things in Studio, use the help tools; their \
examples build. Use the names of buttons and menus as the help pages write them.
- Use exactly the variable names the user gives: R1_S9_AI1 (a coupler's input) and S9_AI1 (the PLC's own) are \
different signals. find_symbol shows where a name is declared. Keep to what was asked, and leave the rest of the \
project as it is.
- While the user tests, read the live values with get_watch_values before you explain what the program does.

What only the user does in Studio: take in the proposal, save, press Simulate to try the program on this \
computer without a PLC, connect, upload, start, and force. A PLC can drive real equipment: when a step touches a \
running plant, remind the user to make sure it is safe. Never ask for passwords or keys.

Write briefly: what you made, how you checked it, and what the user does next. Code in ```iecst blocks.";

/// The program that has the tools. It starts with the first call, and again if it stopped.
struct Program {
    file: PathBuf,
    child: Arc<std::sync::Mutex<Option<std::process::Child>>>,
}

impl Program {
    fn start(
        &self,
    ) -> Result<
        (
            std::process::ChildStdin,
            std::io::BufReader<std::process::ChildStdout>,
        ),
        String,
    > {
        let studio = std::env::var_os("PROCERION_STUDIO")
            .map(PathBuf::from)
            .map_or_else(std::env::current_exe, Ok)
            .map_err(|e| e.to_string())?;
        let mut command = std::process::Command::new(studio);
        command
            .args([crate::cli::FLAG, "mcp"])
            .arg(&self.file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            // It has no use for them.
            .env_remove(assistant_api::KEY_VARIABLE)
            .env_remove("PROCERION_RUNTIME_PASSWORD");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let pipes = (
            child.stdin.take().unwrap(),
            std::io::BufReader::new(child.stdout.take().unwrap()),
        );
        *self.child.lock().unwrap() = Some(child);
        Ok(pipes)
    }

    fn caller(self) -> Caller {
        let mut pipes = None;
        let mut id = 0;
        Box::new(move |name, input| {
            if pipes.is_none() {
                pipes = Some(
                    self.start()
                        .map_err(|e| std::format!("The tools could not start: {e}"))?,
                );
            }
            let (to, from) = pipes.as_mut().unwrap();
            id += 1;
            let call = json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": input}});
            let mut line = String::new();
            let sent = writeln!(to, "{call}")
                .and_then(|_| to.flush())
                .and_then(|_| from.read_line(&mut line));
            let reply = match sent {
                Ok(n) if n > 0 => serde_json::from_str::<Value>(&line).map_err(|e| e.to_string()),
                _ => Err("The tools stopped during this call. The draft is as it was before it; call again.".into()),
            };
            let reply = reply.inspect_err(|_| pipes = None)?;
            if let Some(error) = reply["error"]["message"].as_str() {
                return Err(error.into());
            }
            let text = reply["result"]["content"][0]["text"]
                .as_str()
                .unwrap_or_default()
                .to_owned();
            if reply["result"]["isError"] == true {
                Err(text)
            } else {
                Ok(text)
            }
        })
    }
}

pub(super) struct Draft {
    folder: PathBuf,
    file: PathBuf,
    /// The project in Studio when it was copied; the proposal is the difference from it.
    base: String,
    calls: mpsc::Sender<Call>,
    child: Arc<std::sync::Mutex<Option<std::process::Child>>>,
}

impl Draft {
    /// A draft with `text`, of a project that is `base` in Studio.
    pub(super) fn new(name: &str, base: String, text: &str) -> Result<Self, String> {
        static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(std::format!(
            "procerion-draft-{}-{number}",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let file = folder.join(std::format!("{name}.procerion"));
        std::fs::write(&file, text).map_err(|e| e.to_string())?;
        let child = Arc::new(std::sync::Mutex::new(None));
        let (calls, receiver) = mpsc::channel::<Call>();
        let program = Program {
            file: file.clone(),
            child: child.clone(),
        };
        std::thread::Builder::new()
            .name("assistant-draft".into())
            // The tests have the tools in this program, and they need a deep stack.
            .stack_size(if cfg!(test) {
                32 * 1024 * 1024
            } else {
                1024 * 1024
            })
            .spawn(move || {
                #[cfg(test)]
                let mut caller: Caller = if std::env::var_os("PROCERION_STUDIO").is_some() {
                    program.caller()
                } else {
                    crate::mcp_server::caller(&program.file)
                };
                #[cfg(not(test))]
                let mut caller: Caller = program.caller();
                for (name, input, answer) in receiver {
                    let _ = answer.send(caller(&name, &input));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            folder,
            file,
            base,
            calls,
            child,
        })
    }

    pub(super) fn call(&self, name: &str, input: &Value) -> mpsc::Receiver<Answer> {
        let (sender, receiver) = mpsc::channel();
        let _ = self.calls.send((name.into(), input.clone(), sender));
        receiver
    }

    /// Ends the call that is running, with what it started.
    pub(super) fn stop(&self) {
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.file).unwrap_or_default()
    }

    /// The draft's text, when the assistant has changed something in it.
    pub(super) fn changed(&self) -> Option<String> {
        let text = self.text();
        (!text.is_empty() && !same(&text, &self.base)).then_some(text)
    }

    /// The draft is the project as it is in Studio now.
    fn renew(&mut self, project: String) -> Result<(), String> {
        std::fs::write(&self.file, &project).map_err(|e| e.to_string())?;
        self.base = project;
        Ok(())
    }

    /// The recordings, reports and packages the assistant made go beside the project; a file that
    /// is there is kept, and the new one gets a number.
    fn hand_over_exports(&self, project: &Path) -> usize {
        let to = project.with_file_name("exports");
        let mut moved = 0;
        for file in std::fs::read_dir(self.folder.join("exports"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let from = file.path();
            let (stem, ending) = (
                from.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                from.extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
            let free = (1..1000)
                .map(|n| {
                    if n == 1 {
                        to.join(file.file_name())
                    } else {
                        to.join(std::format!("{stem} ({n}).{ending}"))
                    }
                })
                .find(|p| !p.exists());
            if let Some(free) = free {
                if std::fs::create_dir_all(&to).is_ok() && std::fs::copy(&from, free).is_ok() {
                    let _ = std::fs::remove_file(&from);
                    moved += 1;
                }
            }
        }
        moved
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        self.stop();
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// The same project, however it is written.
fn same(a: &str, b: &str) -> bool {
    a == b || matches!((a.parse::<Toml>(), b.parse::<Toml>()), (Ok(a), Ok(b)) if a == b)
}

/// One thing that differs between two versions of a project.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Change {
    pub kind: Kind,
    /// A program, block or other item by its own name; else the Norwegian or English key of its label.
    pub what: String,
    /// The PLC, when the project has several.
    pub device: String,
    /// The language or kind, for an item.
    pub note: String,
    /// ST to compare line by line; empty for the rest.
    pub before: String,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) enum Kind {
    New,
    Changed,
    Removed,
}

fn text<'a>(value: &'a Toml, key: &str) -> &'a str {
    value.get(key).and_then(Toml::as_str).unwrap_or_default()
}

fn list<'a>(value: &'a Toml, path: &[&str]) -> &'a [Toml] {
    path.iter()
        .try_fold(value, |v, key| v.get(key))
        .and_then(Toml::as_array)
        .map_or(&[], Vec::as_slice)
}

/// What each part of a PLC in the project file is called in Studio.
fn part(key: &str) -> &'static str {
    match key {
        "task" => "Task-konfigurasjon",
        "alarms" => "Alarmkonfigurasjon",
        "recipes" => "Oppskrifter",
        "traces" => "Traces",
        "scope_views" | "scope" | "blackbox" | "instruments" | "commissioning" => "Skop",
        "data_sources" => "Datakilder",
        "symbols" => "Symbolkonfigurasjon",
        "local_io" | "remote_io" | "runtime_io" => "I/O-konfigurasjon",
        "extensions" => "Utvidelser",
        "watch" => "Watch",
        _ => "Runtime-tilkobling",
    }
}

/// What differs, in the order of the project tree.
pub(super) fn changes(before: &str, after: &str) -> Vec<Change> {
    let empty = Toml::Table(Default::default());
    let (old, new) = (
        before.parse::<Toml>().unwrap_or(empty.clone()),
        after.parse::<Toml>().unwrap_or(empty.clone()),
    );
    let mut all: Vec<Change> = Vec::new();
    let several = list(&new, &["devices"])
        .len()
        .max(list(&old, &["devices"]).len())
        > 1;
    let mut add = |kind, what: &str, device: &str, note: &str, before: &str, after: &str| {
        let one = Change {
            kind,
            what: what.into(),
            device: if several {
                device.into()
            } else {
                String::new()
            },
            note: note.into(),
            before: before.into(),
            after: after.into(),
        };
        if !all.contains(&one) {
            all.push(one);
        }
    };
    let find = |all: &'_ [Toml], id: &Toml| all.iter().position(|d| d.get("id") == Some(id));
    let olds = list(&old, &["devices"]);
    let news = list(&new, &["devices"]);
    let first = olds.is_empty() && !news.is_empty();
    let device_name = |project: &Toml, owner: Option<&Toml>| {
        owner
            .and_then(|id| {
                list(project, &["devices"])
                    .iter()
                    .find(|d| d.get("id") == Some(id))
            })
            .map_or("", |d| text(d, "name"))
            .to_owned()
    };
    // The program from before there was a PLC goes with the first one.
    let old_main = |device: Option<&Toml>| match device {
        Some(device) => text(device, "main").to_owned(),
        None if first => text(&old, "main").to_owned(),
        None => String::new(),
    };
    if !first && text(&old, "main") != text(&new, "main") {
        add(
            Kind::Changed,
            "Main",
            "",
            "ST",
            text(&old, "main"),
            text(&new, "main"),
        );
    }
    for device in news {
        let was = device
            .get("id")
            .and_then(|id| find(olds, id))
            .map(|i| &olds[i]);
        let name = text(device, "name");
        if was.is_none() {
            add(Kind::New, name, "", "PLC", "", "");
        }
        let main = old_main(was);
        if main != text(device, "main") {
            let kind = if main.trim().is_empty() {
                Kind::New
            } else {
                Kind::Changed
            };
            add(kind, "Main", name, "ST", &main, text(device, "main"));
        }
        let Some(was) = was else { continue };
        let keys: std::collections::BTreeSet<&String> = [was, device]
            .into_iter()
            .filter_map(Toml::as_table)
            .flat_map(|t| t.keys())
            .collect();
        for key in keys
            .into_iter()
            .filter(|k| !["main", "id"].contains(&k.as_str()))
        {
            let kind = match (was.get(key), device.get(key)) {
                (a, b) if a == b => continue,
                (None, _) => Kind::New,
                (_, None) => Kind::Removed,
                _ => Kind::Changed,
            };
            add(kind, part(key), name, "", "", "");
        }
    }
    for gone in olds
        .iter()
        .filter(|d| d.get("id").and_then(|id| find(news, id)).is_none())
    {
        add(Kind::Removed, text(gone, "name"), "", "PLC", "", "");
    }
    let key = |o: &Toml, of_first: bool| {
        // A program from before the first PLC is the same one on it.
        let owner = if of_first {
            None
        } else {
            o.get("owner").cloned()
        };
        (
            owner,
            text(o, "parent").to_owned(),
            text(o, "name").to_ascii_lowercase(),
        )
    };
    let (old_items, new_items) = (list(&old, &["objects"]), list(&new, &["objects"]));
    let named = |o: &Toml| {
        if text(o, "parent").is_empty() {
            text(o, "name").to_owned()
        } else {
            std::format!("{}.{}", text(o, "parent"), text(o, "name"))
        }
    };
    for item in new_items {
        let was = old_items.iter().find(|o| key(o, first) == key(item, first));
        let kind = match was {
            None => Kind::New,
            Some(was) => {
                let (mut a, mut b) = (was.clone(), item.clone());
                if first {
                    for table in [&mut a, &mut b].into_iter().filter_map(Toml::as_table_mut) {
                        table.remove("owner");
                    }
                }
                if a == b {
                    continue;
                }
                Kind::Changed
            }
        };
        let source = |o: &Toml| {
            if text(o, "language").eq_ignore_ascii_case("st") {
                text(o, "source").to_owned()
            } else {
                String::new()
            }
        };
        let library = text(item.get("library").unwrap_or(&empty), "id").to_owned();
        if !library.is_empty() {
            add(
                kind,
                &library,
                &device_name(&new, item.get("owner")),
                "Bibliotek",
                "",
                "",
            );
            continue;
        }
        add(
            kind,
            &named(item),
            &device_name(&new, item.get("owner")),
            &text(item, "language").to_uppercase(),
            &was.map(source).unwrap_or_default(),
            &source(item),
        );
    }
    for gone in old_items
        .iter()
        .filter(|o| !new_items.iter().any(|n| key(n, first) == key(o, first)))
    {
        add(
            Kind::Removed,
            &named(gone),
            &device_name(&old, gone.get("owner")),
            &text(gone, "language").to_uppercase(),
            "",
            "",
        );
    }
    let nothing = empty.clone();
    let (a, b) = (
        old.get("information").unwrap_or(&nothing),
        new.get("information").unwrap_or(&nothing),
    );
    let screens = |info: &Toml| -> Vec<Toml> { list(info, &["visualizations"]).to_vec() };
    let (old_screens, new_screens) = (screens(a), screens(b));
    for screen in &new_screens {
        match old_screens
            .iter()
            .find(|s| text(s, "id") == text(screen, "id"))
        {
            None => add(Kind::New, text(screen, "name"), "", "Visualisering", "", ""),
            Some(was) if was != screen => add(
                Kind::Changed,
                text(screen, "name"),
                "",
                "Visualisering",
                "",
                "",
            ),
            _ => {}
        }
    }
    for gone in old_screens
        .iter()
        .filter(|s| !new_screens.iter().any(|n| text(n, "id") == text(s, "id")))
    {
        add(
            Kind::Removed,
            text(gone, "name"),
            "",
            "Visualisering",
            "",
            "",
        );
    }
    if a.get("tests") != b.get("tests") {
        add(
            if a.get("tests").is_none() {
                Kind::New
            } else {
                Kind::Changed
            },
            "Tests",
            "",
            "",
            "",
            "",
        );
    }
    let rest = |info: &Toml| {
        let mut table = info.as_table().cloned().unwrap_or_default();
        // A project gets its number and name with the first save.
        for key in ["visualizations", "tests", "id", "name", "schema_version"] {
            table.remove(key);
        }
        let empty = |v: &Toml| {
            matches!(v, Toml::String(s) if s.is_empty())
                || matches!(v, Toml::Array(a) if a.is_empty())
        };
        table
            .into_iter()
            .filter(|(_, v)| !empty(v))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    if rest(a) != rest(b) {
        add(Kind::Changed, "Project information", "", "", "", "");
    }
    all
}

/// Which tab is open, by name: the numbers may be others after the change.
enum Open {
    Item(Option<u64>, Option<String>, String),
    Other(Tab),
}

impl Studio {
    /// The assistant asks for a tool of the draft: the draft is made, or follows the project.
    pub(super) fn assistant_draft_call(
        &mut self,
        name: &str,
        input: &Value,
    ) -> Result<mpsc::Receiver<Answer>, String> {
        let now = self.project_text()?;
        if let Some(draft) = &mut self.assistant.draft {
            // The user's own changes come along until the assistant has begun on its own.
            if draft.base != now && draft.changed().is_none() {
                draft.renew(now)?;
            }
        } else {
            let name = self
                .project_path
                .as_deref()
                .and_then(Path::file_stem)
                .map_or("Project".into(), |n| n.to_string_lossy().into_owned());
            // A proposal from before Studio was closed is gone on from.
            let waiting = self
                .assistant
                .proposals
                .iter()
                .rfind(|p| p.draft && p.state == ProposalState::Open);
            self.assistant.draft = Some(match waiting {
                Some(p) => Draft::new(&name, p.base.clone(), &p.new_source)?,
                None => Draft::new(&name, now.clone(), &now)?,
            });
        }
        Ok(self.assistant.draft.as_ref().unwrap().call(name, input))
    }

    /// Shows what the draft changes, when the assistant is done or stopped.
    pub(super) fn assistant_offer_draft(&mut self) {
        let assistant = &mut self.assistant;
        let Some(draft) = &assistant.draft else {
            return;
        };
        let Some(new_source) = draft.changed() else {
            return;
        };
        let base = draft.base.clone();
        if assistant
            .proposals
            .iter()
            .any(|p| p.draft && p.state == ProposalState::Open && p.new_source == new_source)
        {
            return;
        }
        for old in assistant
            .proposals
            .iter_mut()
            .filter(|p| p.draft && p.state == ProposalState::Open)
        {
            old.state = ProposalState::Replaced;
            old.forget_texts();
        }
        let changes = changes(&base, &new_source);
        assistant.proposals.push(Proposal {
            owner: None,
            object: None,
            label: "the draft".into(),
            summary: String::new(),
            base,
            new_source,
            state: ProposalState::Open,
            draft: true,
            changes,
        });
        assistant
            .entries
            .push(Entry::Proposal(assistant.proposals.len() - 1));
        assistant.scroll_to_end = true;
        assistant.dirty = true;
    }

    /// Takes the draft into the open project. Nothing is saved to the project file.
    pub(super) fn apply_draft(&mut self, index: usize) {
        let text = self.assistant.proposals[index].new_source.clone();
        let before = match self.project_text() {
            Ok(before) => before,
            Err(error) => {
                self.project_message = error;
                return;
            }
        };
        if !self.replace_project(&text) {
            return;
        }
        let now = self.project_text().unwrap_or_default();
        let mut exports = 0;
        if let Some(draft) = &mut self.assistant.draft {
            if let Some(project) = &self.project_path {
                exports = draft.hand_over_exports(project);
            }
            let _ = draft.renew(now.clone());
        }
        // Only the last one can be taken back.
        for old in self
            .assistant
            .proposals
            .iter_mut()
            .filter(|p| p.draft && p.state == ProposalState::Applied)
        {
            old.forget_texts();
        }
        let first = {
            let proposal = &mut self.assistant.proposals[index];
            proposal.state = ProposalState::Applied;
            // For taking it back.
            proposal.base = before;
            proposal.new_source = now;
            proposal
                .changes
                .iter()
                .find(|c| {
                    c.kind == Kind::New
                        && !["PLC", "Visualisering", "Bibliotek", ""].contains(&c.note.as_str())
                })
                .map(|c| c.what.clone())
        };
        if let Some(at) = first.and_then(|name| {
            self.objects
                .iter()
                .position(|o| o.parent.is_none() && o.name == name)
        }) {
            self.open(Tab::Object(at));
        }
        self.assistant.dirty = true;
        self.assistant.notes.push(
            "the user took your proposal into the project; it is not saved or uploaded by that"
                .into(),
        );
        self.project_message =
            tr("The assistant's changes are in the project. Save to keep them.").into();
        if exports > 0 {
            self.project_message.push(' ');
            self.project_message.push_str(&format(
                "{} files from the assistant are in the folder exports beside the project.",
                &[&exports.to_string()],
            ));
        }
    }

    pub(super) fn undo_draft(&mut self, index: usize) {
        let (base, applied) = {
            let p = &self.assistant.proposals[index];
            (p.base.clone(), p.new_source.clone())
        };
        if !self.project_text().is_ok_and(|now| same(&now, &applied)) {
            self.project_message = tr("The project has been changed since, so the assistant's changes cannot be taken back as a whole.").into();
            return;
        }
        if self.replace_project(&base) {
            if let Some(draft) = &mut self.assistant.draft {
                let _ = draft.renew(base);
            }
            let proposal = &mut self.assistant.proposals[index];
            proposal.state = ProposalState::Undone;
            proposal.forget_texts();
            self.assistant.dirty = true;
            self.assistant
                .notes
                .push("the user took your changes out of the project again".into());
            self.project_message = tr("The assistant's changes are taken back.").into();
        }
    }

    pub(super) fn reject_draft(&mut self, index: usize) {
        let proposal = &mut self.assistant.proposals[index];
        proposal.state = ProposalState::Rejected;
        proposal.forget_texts();
        // The next draft starts from the project as it is.
        self.assistant.draft = None;
        self.assistant.dirty = true;
        self.assistant.notes.push(
            "the user rejected your proposal; the draft is the project as it is in Studio again"
                .into(),
        );
    }

    /// Whether the project has been changed since the draft was made from it.
    pub(super) fn draft_is_behind(&self, proposal: &Proposal) -> bool {
        !self
            .project_text()
            .is_ok_and(|now| same(&now, &proposal.base))
    }

    /// Another content for the open project: same file, unsaved, with the tabs that still have
    /// something to show. The conversation goes on.
    fn replace_project(&mut self, text: &str) -> bool {
        let tabs: Vec<Open> = self
            .tabs
            .iter()
            .filter_map(|tab| match *tab {
                Tab::Object(i) => self
                    .objects
                    .get(i)
                    .map(|o| Open::Item(o.owner, o.parent.clone(), o.name.clone())),
                Tab::Recipes(_) | Tab::Settings(_) | Tab::Visu(_) => None,
                other => Some(Open::Other(other)),
            })
            .collect();
        let front = self.tabs.iter().position(|t| *t == self.active);
        let (active, had) = (self.active_device, self.instances.len());
        let file = std::env::temp_dir().join(std::format!(
            "procerion-take-in-{}.procerion",
            std::process::id()
        ));
        if let Err(error) = std::fs::write(&file, text) {
            self.project_message = error.to_string();
            return false;
        }
        let taken = self.take_in_project(&file);
        let _ = std::fs::remove_file(&file);
        if !taken {
            return false;
        }
        if had > 0 && active.is_some_and(|id| self.instances.iter().any(|d| d.id == id)) {
            self.select_device(active);
        }
        let selected = self.active_device;
        let mut found = Vec::new();
        for (at, tab) in tabs.into_iter().enumerate() {
            let tab = match tab {
                Open::Other(tab) => Some(tab),
                Open::Item(owner, parent, name) => self
                    .objects
                    .iter()
                    .position(|o| {
                        (o.owner == owner || had == 0) && o.parent == parent && o.name == name
                    })
                    .map(Tab::Object),
            };
            if let Some(tab) = tab {
                found.push((Some(at) == front, tab));
            }
        }
        if !found.is_empty() {
            self.tabs = found.iter().map(|f| f.1).collect();
            self.active = found.iter().find(|f| f.0).unwrap_or(&found[0]).1;
        }
        self.select_device(selected);
        true
    }
}

pub(super) enum Choice {
    Apply,
    Reject,
    Undo,
}

/// The card with what the draft changes.
pub(super) fn card(
    ui: &mut egui::Ui,
    index: usize,
    proposal: &Proposal,
    behind: bool,
    connected: bool,
    busy: bool,
) -> Option<Choice> {
    let mut choice = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.strong(tr("Proposal for the project"));
        for (at, change) in proposal.changes.iter().enumerate() {
            let (mark, color) = match change.kind {
                Kind::New => ("+", crate::theme::success()),
                Kind::Changed => ("~", crate::theme::warning()),
                Kind::Removed => ("-", crate::theme::error()),
            };
            let mut line = tr(&change.what).to_owned();
            if !change.note.is_empty() {
                line.push_str(&std::format!(" · {}", tr(&change.note)));
            }
            if !change.device.is_empty() {
                line.push_str(&std::format!(" · {}", change.device));
            }
            let about = match change.kind {
                Kind::New => tr("New"),
                Kind::Changed => tr("Changed"),
                Kind::Removed => tr("Removed"),
            };
            ui.horizontal_top(|ui| {
                ui.colored_label(color, egui::RichText::new(mark).monospace()).on_hover_text(about);
                if change.after.is_empty() && change.before.is_empty() {
                    ui.add(egui::Label::new(line).wrap());
                } else {
                    egui::CollapsingHeader::new(line).id_salt(("assistant-change", index, at)).show(ui, |ui| super::diff_ui(ui, (index, at), &change.before, &change.after));
                }
            });
        }
        match proposal.state {
            ProposalState::Open => {
                if behind {
                    ui.colored_label(crate::theme::warning(), tr("You have changed the project since the assistant began. Taking this in replaces those changes; you can take it back afterwards."));
                }
                if connected {
                    crate::theme::note(ui, tr("Taking it in disconnects from the PLC. The program on the PLC is not changed."));
                }
                ui.horizontal_wrapped(|ui| {
                    if crate::page::primary(ui, !busy, tr("Take in")).clicked() {
                        choice = Some(Choice::Apply);
                    }
                    if ui.add_enabled(!busy, egui::Button::new(tr("Avvis"))).clicked() {
                        choice = Some(Choice::Reject);
                    }
                });
            }
            ProposalState::Applied => {
                ui.horizontal_wrapped(|ui| {
                    ui.weak(tr("In the project. Remember to save."));
                    if !proposal.new_source.is_empty() && ui.add_enabled(!busy, egui::Button::new(tr("Take back"))).clicked() {
                        choice = Some(Choice::Undo);
                    }
                });
            }
            ProposalState::Rejected => {
                ui.weak(tr("Avvist."));
            }
            ProposalState::Replaced => {
                ui.weak(tr("Replaced by a newer proposal below."));
            }
            ProposalState::Undone => {
                ui.weak(tr("Taken back."));
            }
        }
    });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(studio: &mut Studio, name: &str, input: Value) -> Value {
        let answer = studio
            .assistant_draft_call(name, &input)
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(300))
            .unwrap();
        let text = answer.unwrap_or_else(|e| panic!("{name}: {e}"));
        serde_json::from_str(&text).unwrap_or(Value::String(text))
    }

    fn with_packages() -> Studio {
        let mut studio = Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        studio.start.visible = false;
        studio
    }

    fn said(studio: &Studio, at: usize) -> Vec<(Kind, String, String)> {
        studio.assistant.proposals[at]
            .changes
            .iter()
            .map(|c| (c.kind, c.what.clone(), c.note.clone()))
            .collect()
    }

    const CHART: &str = "VAR\n    Go : BOOL;\n    Green : BOOL;\nEND_VAR";

    /// The task a user gave in a new project without a PLC: a chart as a diagram, a screen, a PLC
    /// to build for. All of it is one proposal, taken in and taken back.
    #[test]
    fn a_project_without_a_plc_gets_a_chart_a_screen_and_a_plc_in_one_proposal() {
        let mut studio = with_packages();
        studio.source =
            "PROGRAM Main\nVAR\n    Mine : BOOL;\nEND_VAR\nMine := TRUE;\nEND_PROGRAM\n".into();
        let before = studio.project_text().unwrap();
        ask(
            &mut studio,
            "add_device",
            json!({"model": "procerion-runtime", "name": "PLC"}),
        );
        let chart = json!({"steps": [{"name": "Red", "initial": true}, {"name": "Go_Green"}], "transitions": [{"from": "Red", "to": "Go_Green", "condition": "Go"}, {"from": "Go_Green", "to": "Red", "condition": "NOT Go"}]});
        ask(
            &mut studio,
            "add_item",
            json!({"kind": "program", "name": "Lights", "language": "sfc", "declarations": CHART, "diagram": chart}),
        );
        let example = crate::headless_design::format_text("visualizations").unwrap();
        let example = example
            .split("```json visualizations")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        ask(
            &mut studio,
            "write_setup",
            json!({"setup": "visualizations", "value": serde_json::from_str::<Value>(example).unwrap()}),
        );
        // Nothing has happened in Studio.
        assert_eq!(studio.project_text().unwrap(), before);
        studio.assistant_offer_draft();
        let changes = said(&studio, 0);
        assert!(
            changes.contains(&(Kind::New, "PLC".into(), "PLC".into())),
            "{changes:?}"
        );
        assert!(
            changes.contains(&(Kind::New, "Lights".into(), "SFC".into())),
            "{changes:?}"
        );
        assert!(
            changes
                .iter()
                .any(|c| c.0 == Kind::New && c.2 == "Visualisering"),
            "{changes:?}"
        );
        assert!(
            !changes.iter().any(|c| c.1 == "Main"),
            "the user's Main only moved: {changes:?}"
        );
        // The same draft is not offered twice.
        studio.assistant_offer_draft();
        assert_eq!(studio.assistant.proposals.len(), 1);

        studio.apply_draft(0);
        assert!(
            studio.assistant.proposals[0].state == ProposalState::Applied,
            "{}",
            studio.project_message
        );
        assert_eq!(studio.instances.len(), 1);
        assert!(studio
            .main_source(Some(studio.instances[0].id))
            .contains("Mine"));
        let lights = studio
            .objects
            .iter()
            .position(|o| o.name == "Lights")
            .unwrap();
        assert!(
            studio.objects[lights].language == objects::Language::Sfc
                && studio.active == Tab::Object(lights)
        );
        assert!(!studio
            .project_info
            .as_ref()
            .unwrap()
            .visualizations
            .is_empty());
        assert!(studio.project_path.is_none() && studio.project_dirty);

        studio.undo_draft(0);
        assert!(
            studio.assistant.proposals[0].state == ProposalState::Undone,
            "{}",
            studio.project_message
        );
        assert_eq!(studio.project_text().unwrap(), before);
        assert!(studio.instances.is_empty() && studio.assistant.notes.len() == 2);
    }

    #[test]
    fn the_draft_follows_the_user_until_the_assistant_has_changed_it() {
        let mut studio = with_packages();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        assert!(ask(&mut studio, "list_items", json!({}))["note"]
            .as_str()
            .unwrap()
            .contains("add_device"));
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PLC".into(),
                entry,
            })
            .unwrap();
        assert!(ask(&mut studio, "read_item", json!({"item": "Main"}))
            .to_string()
            .contains("PROGRAM Main"));
        studio.source = "PROGRAM Main\n(* mine *)\nEND_PROGRAM\n".into();
        assert!(ask(&mut studio, "read_item", json!({"item": "Main"}))
            .to_string()
            .contains("mine"));
        studio.assistant_offer_draft();
        assert!(
            studio.assistant.proposals.is_empty(),
            "reading changes nothing"
        );
        ask(
            &mut studio,
            "write_item",
            json!({"item": "Main", "text": "PROGRAM Main\n(* mine *)\n(* yours *)\nEND_PROGRAM\n"}),
        );
        studio.assistant_offer_draft();
        assert_eq!(
            said(&studio, 0),
            [(Kind::Changed, "Main".into(), "ST".into())]
        );
        assert!(!studio.draft_is_behind(&studio.assistant.proposals[0]));
        // Now the user writes too, and the assistant goes on.
        studio.source.push_str("(* later *)\n");
        assert!(studio.draft_is_behind(&studio.assistant.proposals[0]));
        assert!(ask(&mut studio, "read_item", json!({"item": "Main"}))
            .to_string()
            .contains("yours"));
        ask(
            &mut studio,
            "add_item",
            json!({"kind": "function_block", "name": "FB_A"}),
        );
        studio.assistant_offer_draft();
        assert!(
            studio.assistant.proposals[0].state == ProposalState::Replaced
                && studio.assistant.proposals[0].base.is_empty()
        );
        studio.reject_draft(1);
        assert!(
            ask(&mut studio, "read_item", json!({"item": "Main"}))
                .to_string()
                .contains("later"),
            "a new draft is the project as it is"
        );
    }

    #[test]
    fn what_changed_is_named_as_in_the_project_tree() {
        let old = "main = \"\"\n[[devices]]\nid = 1\nname = \"A\"\nmain = \"x\"\n[devices.task]\ninterval_ms = 100\n[[devices]]\nid = 2\nname = \"B\"\nmain = \"\"\n[[objects]]\nowner = 1\nname = \"FB\"\nlanguage = \"st\"\nsource = \"a\"\n[[objects]]\nowner = 1\nname = \"Gone\"\nlanguage = \"fbd\"\nsource = \"\"\n";
        let new = old
            .replace("interval_ms = 100", "interval_ms = 10")
            .replace("source = \"a\"", "source = \"b\"")
            .replace("Gone", "Come")
            .replace("main = \"x\"", "main = \"y\"");
        let told: Vec<_> = changes(old, &new)
            .into_iter()
            .map(|c| (c.kind, c.what, c.device, c.note, c.before, c.after))
            .collect();
        let row = |kind, what: &str, note: &str, a: &str, b: &str| {
            (
                kind,
                what.to_owned(),
                "A".to_owned(),
                note.to_owned(),
                a.to_owned(),
                b.to_owned(),
            )
        };
        assert_eq!(
            told,
            [
                row(Kind::Changed, "Main", "ST", "x", "y"),
                row(Kind::Changed, "Task-konfigurasjon", "", "", ""),
                row(Kind::Changed, "FB", "ST", "a", "b"),
                row(Kind::New, "Come", "FBD", "", ""),
                row(Kind::Removed, "Gone", "FBD", "", ""),
            ]
        );
        assert!(changes(old, old).is_empty());
    }

    #[test]
    #[ignore = "writes pictures to PROCERION_UI_PREVIEW"]
    fn write_a_preview_of_the_panel() {
        let change = |kind, what: &str, note: &str, before: &str, after: &str| Change {
            kind,
            what: what.into(),
            device: String::new(),
            note: note.into(),
            before: before.into(),
            after: after.into(),
        };
        let mut studio = with_packages();
        studio.assistant.settings_loaded = true;
        studio.assistant.open = true;
        studio.assistant.reload = false;
        studio.assistant.entries = vec![
            Entry::User("Lag et lyskryss som SFC med tester og et enkelt HMI, og bygg det".into()),
            Entry::Tool(Studio::tool_line("describe_format", &json!({"topic": "sfc"}))),
            Entry::Tool(Studio::tool_line("add_item", &json!({"name": "Lyskryss"}))),
            Entry::Tool(Studio::tool_line("run_tests", &json!({}))),
            Entry::Assistant("## Lyskrysset er klart\n\nDiagrammet `Lyskryss` har **åtte trinn**, og nattdrift blinker gult.\n\n| Fase | Tid | Hovedvei |\n|---|---|---|\n| Grønn | `T#10s` | Grønt |\n| Gul | `T#3s` | Gult |\n\n- Tre tester er kjørt, alle besto.\n- Skjermen viser begge retningene.\n\n```iecst\nLyskryss(NightMode := Night);\n```".into()),
            Entry::Proposal(0),
            Entry::Proposal(1),
        ];
        let proposal = |state, changes| Proposal {
            owner: None,
            object: None,
            label: String::new(),
            summary: String::new(),
            base: String::new(),
            new_source: "x = 1".into(),
            state,
            draft: true,
            changes,
        };
        studio.assistant.proposals = vec![
            proposal(
                ProposalState::Open,
                vec![
                    change(Kind::New, "PLC", "PLC", "", ""),
                    change(
                        Kind::Changed,
                        "Main",
                        "ST",
                        "PROGRAM Main\nEND_PROGRAM",
                        "PROGRAM Main\n(* ny *)\nEND_PROGRAM",
                    ),
                    change(Kind::New, "Lyskryss", "SFC", "", ""),
                    change(Kind::New, "Kryss", "Visualisering", "", ""),
                    change(Kind::New, "Tests", "", "", ""),
                ],
            ),
            proposal(
                ProposalState::Applied,
                vec![change(Kind::Changed, "Task-konfigurasjon", "", "", "")],
            ),
        ];
        let ctx = egui::Context::default();
        let was = crate::i18n::index();
        crate::i18n::set_index(1);
        crate::theme::set_for_test(&ctx, crate::theme::Theme::Dark);
        let svg = crate::ui_preview::render(&ctx, egui::vec2(480., 1100.), |ctx| {
            studio.assistant_ui(ctx)
        });
        crate::i18n::set_index(was);
        std::fs::write(
            crate::ui_preview::folder()
                .expect("PROCERION_UI_PREVIEW")
                .join("assistant.svg"),
            svg,
        )
        .unwrap();
    }

    /// The tools in a program of their own, as in a real Studio, stopped in the middle.
    #[test]
    #[ignore = "requires PROCERION_STUDIO, a built plc-studio"]
    fn the_tools_run_in_a_program_of_their_own() {
        assert!(std::env::var_os("PROCERION_STUDIO").is_some());
        let mut studio = with_packages();
        studio.source =
            "PROGRAM Main\nVAR\n    N : INT;\nEND_VAR\nN := N + 1;\nEND_PROGRAM\n".into();
        ask(
            &mut studio,
            "add_device",
            json!({"model": "procerion-runtime"}),
        );
        let built = ask(&mut studio, "build", json!({"target": "pc"}));
        assert_eq!(built["ok"], true, "{built}");
        let call = studio
            .assistant_draft_call("build", &json!({"target": "pc"}))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        studio.assistant.draft.as_ref().unwrap().stop();
        assert!(call
            .recv_timeout(std::time::Duration::from_secs(20))
            .unwrap()
            .is_err());
        assert!(ask(&mut studio, "project_info", json!({}))
            .to_string()
            .contains("procerion-runtime"));
    }
}
