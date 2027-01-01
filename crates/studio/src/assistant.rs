//! The assistant panel: a chat with Claude that helps a technician through the whole project,
//! from planning and I/O to ST, building, deployment and testing.
//!
//! The assistant reads the help (the same tools as `procerion-mcp`), and, when the user allows
//! it, the open project and its messages. Claude works on a draft of the project
//! (`assistant_draft.rs`) with the tools of the MCP server, and the user takes the draft in; a
//! local model proposes ST for one source at a time (one undo step in the editor). It cannot save,
//! upload, force or start anything.
//! Questions and what the assistant reads are sent to Anthropic; passwords and keys never are.
use super::*;
use crate::assistant_api::{self, Event, KeySource};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};

#[path = "assistant_draft.rs"]
mod draft;
#[path = "assistant_markdown.rs"]
mod markdown;
use markdown::markdown_ui;

/// API calls per user message before the panel stops the loop.
const MAX_STEPS: usize = 25;
/// The same with a draft: a whole project with screens, tests and simulations takes many.
const MAX_DRAFT_STEPS: usize = 150;
/// The most text one tool result sends back.
const MAX_TOOL_TEXT: usize = 60_000;

#[derive(Serialize, Deserialize)]
enum Entry {
    User(String),
    Assistant(String),
    /// A tool the assistant used, as a short line.
    Tool(String),
    Proposal(usize),
    Error(String),
}

#[derive(Serialize, Deserialize)]
struct Proposal {
    owner: Option<u64>,
    /// `None` is Main.
    object: Option<String>,
    label: String,
    summary: String,
    base: String,
    new_source: String,
    state: ProposalState,
    /// The whole project (base and new_source are project files) instead of one ST source.
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    changes: Vec<draft::Change>,
}

impl Proposal {
    /// A draft that cannot be taken in or back any more needs no project texts.
    fn forget_texts(&mut self) {
        self.base.clear();
        self.new_source.clear();
        for change in &mut self.changes {
            change.before.clear();
            change.after.clear();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
enum ProposalState {
    Open,
    Applied,
    Rejected,
    /// The assistant went on and made a newer one.
    Replaced,
    /// Applied, and taken back.
    Undone,
}

/// Ollama's models with whether each can use tools, or why they could not be listed.
type ModelList = Result<Vec<(String, bool)>, String>;

/// The service that answers.
#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Service {
    /// Claude from Anthropic, over the internet with an API key.
    #[default]
    Claude,
    /// A model in Ollama, normally on this machine.
    Ollama,
}

/// The panel's settings, stored in `.studio/assistant/settings.json` (never a key).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Settings {
    service: Service,
    model: String,
    ollama_url: String,
    ollama_model: String,
    read_project: bool,
}

/// A conversation as stored for a project file.
#[derive(Serialize, Deserialize)]
struct Saved {
    project: String,
    messages: Vec<Value>,
    entries: Vec<Entry>,
    proposals: Vec<Proposal>,
    notes: Vec<String>,
    #[serde(default)]
    prefix: String,
}

/// A stored conversation larger than this is not read or written.
const MAX_SAVED_BYTES: usize = 16 * 1024 * 1024;

/// A turn whose tool calls are answered one after the other; the first one waits.
struct Pending {
    results: Vec<Value>,
    /// The calls that are not answered yet.
    calls: std::collections::VecDeque<Value>,
    wait: Wait,
    steps: usize,
    started: std::time::Instant,
}

enum Wait {
    /// Check ST, with the local findings to put first.
    Check(String),
    /// A trial build (build_st).
    Build(mpsc::Receiver<String>),
    /// A tool of the draft.
    Draft(mpsc::Receiver<Result<String, String>>),
}

fn tool_result(call: &Value, outcome: Result<String, String>) -> Value {
    let (text, error) = match outcome {
        Ok(text) => (clip(text), false),
        Err(text) => (text, true),
    };
    json!({"type": "tool_result", "tool_use_id": call["id"], "content": text, "is_error": error})
}

struct Running {
    events: mpsc::Receiver<Event>,
    cancel: Arc<AtomicBool>,
    live: String,
    busy: String,
    steps: usize,
}

pub struct Assistant {
    pub open: bool,
    input: String,
    /// The API conversation.
    messages: Vec<Value>,
    entries: Vec<Entry>,
    proposals: Vec<Proposal>,
    running: Option<Running>,
    pending: Option<Pending>,
    draft: Option<draft::Draft>,
    /// The system text and tools the conversation so far was made with, as a fingerprint.
    prefix: String,
    /// The assistant's own Check ST service, so the user's results are left alone.
    checker: Option<crate::semantic::Client>,
    /// Notes from Studio for the next user message (a proposal applied or rejected).
    notes: Vec<String>,
    pub model: String,
    pub read_project: bool,
    pub service: Service,
    ollama_url: String,
    ollama_model: String,
    /// The models Ollama has, with tool support, once listed.
    ollama_models: Option<ModelList>,
    ollama_listing: Option<mpsc::Receiver<ModelList>>,
    settings_loaded: bool,
    settings: bool,
    key_input: String,
    key_message: String,
    /// Where the key is, read when the settings open (`None`: not read yet).
    key_source: Option<Option<KeySource>>,
    scroll_to_end: bool,
    /// Where conversations are stored, one file per project file.
    store_dir: PathBuf,
    /// The project file the conversation belongs to (`None`: unsaved project).
    conversation_for: Option<PathBuf>,
    /// A project was opened or created: load its conversation next frame.
    reload: bool,
    /// The conversation changed since it was stored.
    dirty: bool,
    /// The conversation was loaded from an earlier session.
    resumed: bool,
    save_error: String,
    /// The API address; only tests change it (to a local server), never a setting or a file.
    endpoint: String,
    #[cfg(test)]
    test_key: Option<String>,
}

impl Default for Assistant {
    fn default() -> Self {
        Self {
            open: false,
            input: String::new(),
            messages: Vec::new(),
            entries: Vec::new(),
            proposals: Vec::new(),
            running: None,
            pending: None,
            draft: None,
            prefix: String::new(),
            checker: None,
            notes: Vec::new(),
            model: assistant_api::MODELS[0].0.to_string(),
            read_project: true,
            service: Service::Claude,
            ollama_url: assistant_api::OLLAMA_DEFAULT.to_string(),
            ollama_model: String::new(),
            ollama_models: None,
            ollama_listing: None,
            settings_loaded: false,
            settings: false,
            key_input: String::new(),
            key_message: String::new(),
            key_source: None,
            scroll_to_end: false,
            store_dir: plc_studio::state::path("assistant"),
            conversation_for: None,
            reload: true,
            dirty: false,
            resumed: false,
            save_error: String::new(),
            endpoint: assistant_api::ENDPOINT.to_string(),
            #[cfg(test)]
            test_key: None,
        }
    }
}

fn system_prompt(language: &str) -> String {
    format!(
        "You are the assistant inside Procerion Logic Studio, an IEC 61131-3 PLC engineering tool. \
The users are automation technicians building projects, often for building automation on WAGO \
PFC200 controllers and 750-362 couplers, with KNX and operator panels (HMI). Help them through the \
whole process: planning, devices and I/O mapping, writing Structured Text, checking and building, \
deploying to the controller, and testing with Watch.

How to work:
- For facts about Structured Text, the standard blocks and how to do things in Studio, use the help \
tools (search_help, read_help_page, get_example). Their examples build with Studio's compiler \
(STruC++); prefer them over memory. Use the exact button and menu names from the help pages.
- Before advising on the user's project, read it: get_project_overview, read_source, get_messages. \
Variables used in Main but not declared there are usually global variables from a GVL (Device view \
writes the I/O mapping into one); read_source of Main lists them before the source, with the module \
each belongs to in its comment. \
- Use exactly the variable names the user gives, never a similar one: R1_S9_AI1 (a coupler's input, \
in a GVL) and S9_AI1 (the controller's own K-bus, in Main) are different signals. When the user \
names a variable, call find_symbol first to see where it is declared and what it is. \
While the user tests, read the live values with get_watch_values before you explain what the \
program does.
- To change code, first call check_st with the complete new source and fix what it reports, then \
build_st with the same source (it builds with the real compiler for the controller, which finds \
what Check ST cannot), then call propose_st_change with the same source for one ST object or Main. \
When the user asks why the project does not build, call build_st without a source. \
The user sees the proposal and decides; never say a change is made until Studio tells you it was \
applied. Keep changes small and explain them briefly. FBD and Ladder are read-only for you.
- You cannot save, upload, force, or start or stop the controller; build_st is a trial build that \
keeps nothing. Tell the user which Studio command does the rest (Build, Upload build and start).
- A controller can drive real equipment. When a step affects a running plant (upload, force, \
outputs), remind the user to make sure it is safe.
- Be concise and practical: short steps, code in ```iecst blocks. Studio's language is \
`{language}`; answer in the language the user writes in."
    )
}

/// The declaration lines in the VAR_GLOBAL blocks of a GVL as written, comments included (they
/// say which module a mapped I/O variable belongs to).
fn global_lines(source: &str) -> Vec<String> {
    let mut active = false;
    let mut out = Vec::new();
    for line in source.lines() {
        let upper = line.trim().to_ascii_uppercase();
        if upper.starts_with("VAR_GLOBAL") {
            active = true;
        } else if upper.starts_with("END_VAR") {
            active = false;
        } else if active && line.contains(':') && !upper.starts_with("(*") && !upper.starts_with("//") {
            out.push(line.trim().to_string());
        }
    }
    out
}

/// Whether `word` occurs in `line` as a whole identifier, in any case.
fn whole_word(line: &str, word: &str) -> bool {
    let (line, word) = (line.to_ascii_lowercase(), word.to_ascii_lowercase());
    let ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    line.match_indices(&word).any(|(at, _)| {
        line[..at].chars().next_back().is_none_or(|c| !ident(c))
            && line[at + word.len()..].chars().next().is_none_or(|c| !ident(c))
    })
}

/// Whether `line` declares `word`: the name before the colon (`Name : TYPE`, `A, Name AT %IX0.0 : BOOL`).
fn declares(line: &str, word: &str) -> bool {
    let code = line.split("(*").next().unwrap_or("").split("//").next().unwrap_or("");
    let Some((names, rest)) = code.split_once(':') else { return false };
    // `Name := 5;` assigns, it does not declare.
    if rest.starts_with('=') || names.contains('=') {
        return false;
    }
    names
        .split(',')
        .filter_map(|n| n.split_whitespace().next())
        .any(|n| n.eq_ignore_ascii_case(word))
}

/// The declarations in the VAR_GLOBAL blocks of a GVL, one per item, without comments or pragmas.
fn global_declarations(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut active = false;
    let mut current = String::new();
    for token in st_language::lex(source, st_language::Dialect::Portable) {
        let word = &source[token.bytes.clone()];
        match token.kind {
            st_language::Kind::Comment | st_language::Kind::Extension => continue,
            st_language::Kind::Keyword => {
                let upper = word.to_ascii_uppercase();
                if upper == "END_VAR" || upper.starts_with("VAR") {
                    active = upper == "VAR_GLOBAL";
                    current.clear();
                    continue;
                }
                if current.is_empty()
                    && matches!(upper.as_str(), "CONSTANT" | "RETAIN" | "PERSISTENT")
                {
                    continue;
                }
            }
            _ => {}
        }
        if !active {
            continue;
        }
        if token.kind == st_language::Kind::Whitespace {
            if !current.is_empty() && !current.ends_with(' ') {
                current.push(' ');
            }
        } else if word == ";" {
            let declaration = current.trim().to_string();
            if !declaration.is_empty() {
                out.push(declaration);
            }
            current.clear();
        } else {
            current.push_str(word);
        }
    }
    out
}

fn project_tools() -> Vec<(String, String, Value)> {
    let device = json!({"type": "string", "description": "Device name; the active device when left out."});
    vec![
        (
            "get_project_overview".into(),
            "The open project: its devices (controllers with runtime and couplers) and the \
             program objects of each, with kind and language, and which device is active."
                .into(),
            json!({"type": "object", "properties": {}}),
        ),
        (
            "read_source".into(),
            "The source of Main or of a program object (POU, GVL, DUT). ST is returned as text; \
             FBD and Ladder as their declarations and the diagram translated to ST or as JSON. \
             For Main, the global variables of the device's GVLs follow the source."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Main, or the object name."},
                    "device": device
                },
                "required": ["name"]
            }),
        ),
        (
            "find_symbol".into(),
            "Where a variable, POU or type name occurs on the active device: every line in Main and \
             the ST objects (GVLs included) and in FBD/Ladder declarations, as object:line, the \
             declaration first with its comment (which module a mapped I/O variable belongs to). \
             Without a hit it lists similar names. Use it for every name the user gives."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "The name, for example R1_S9_AI1 or FB_Pump."},
                    "device": device.clone()
                },
                "required": ["name"]
            }),
        ),
        (
            "get_messages".into(),
            "The current errors and warnings from the ST check and the last build for the \
             active device, and Studio's latest status messages."
                .into(),
            json!({"type": "object", "properties": {}}),
        ),
        (
            "get_watch_values".into(),
            "Live values from Watch on the active device, read only: whether Studio is connected \
             to the runtime, the latest values of the variables chosen for Watch with their age, \
             and which variables are forced. Use it when the user tests the program."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "filter": {"type": "string", "description": "Only paths containing this text, for example LAMP."}
                }
            }),
        ),
        (
            "check_st".into(),
            "Check a candidate source for Main or an ST object of the active device without \
             changing anything: the local structure check and Studio's Check ST (syntax and \
             types with the other objects of the device). Use it before propose_st_change."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Main, or the ST object name."},
                    "device": device.clone(),
                    "new_source": {"type": "string", "description": "The complete candidate source."}
                },
                "required": ["name", "new_source"]
            }),
        ),
        (
            "build_st".into(),
            "Build the active device's program with Studio's real compiler and toolchain for the \
             controller, as Build does, without keeping anything: nothing is uploaded and the \
             user's own last build stays. With name and new_source, the candidate replaces that \
             source for the build only; without them the project is built as it is in Studio. \
             Returns success or the compiler's errors. Takes up to a few minutes."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Main, or the ST object name (with new_source)."},
                    "device": device.clone(),
                    "new_source": {"type": "string", "description": "The complete candidate source (optional)."}
                }
            }),
        ),
        (
            "propose_st_change".into(),
            "Propose a new complete source for Main or an ST object. Studio shows it to the user, \
             who applies or rejects it; you are told the outcome with the next message."
                .into(),
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Main, or the ST object name."},
                    "device": device,
                    "new_source": {"type": "string", "description": "The complete new source."},
                    "summary": {"type": "string", "description": "One sentence: what changes and why."}
                },
                "required": ["name", "new_source", "summary"]
            }),
        ),
    ]
}

/// The lines of a minimal line diff: ' ' kept, '-' removed, '+' added.
fn line_diff<'a>(old: &'a str, new: &'a str) -> Vec<(char, &'a str)> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let prefix = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let suffix = a[prefix..]
        .iter()
        .rev()
        .zip(b[prefix..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (am, bm) = (&a[prefix..a.len() - suffix], &b[prefix..b.len() - suffix]);
    let mut out: Vec<(char, &str)> = a[..prefix].iter().map(|l| (' ', *l)).collect();
    if am.len() * bm.len() <= 1_000_000 {
        // Longest common subsequence of the changed middle.
        let mut table = vec![vec![0u32; bm.len() + 1]; am.len() + 1];
        for i in (0..am.len()).rev() {
            for j in (0..bm.len()).rev() {
                table[i][j] = if am[i] == bm[j] {
                    table[i + 1][j + 1] + 1
                } else {
                    table[i + 1][j].max(table[i][j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < am.len() || j < bm.len() {
            if i < am.len() && j < bm.len() && am[i] == bm[j] {
                out.push((' ', am[i]));
                i += 1;
                j += 1;
            } else if j < bm.len() && (i == am.len() || table[i][j + 1] >= table[i + 1][j]) {
                out.push(('+', bm[j]));
                j += 1;
            } else {
                out.push(('-', am[i]));
                i += 1;
            }
        }
    } else {
        out.extend(am.iter().map(|l| ('-', *l)));
        out.extend(bm.iter().map(|l| ('+', *l)));
    }
    out.extend(a[a.len() - suffix..].iter().map(|l| (' ', *l)));
    out
}

fn clip(mut text: String) -> String {
    if text.len() > MAX_TOOL_TEXT {
        let mut end = MAX_TOOL_TEXT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n… (cut off)");
    }
    text
}

impl Assistant {
    fn busy(&self) -> bool {
        self.running.is_some() || self.pending.is_some()
    }

    /// Stops a running request or a waiting check. Unanswered tool calls get a result, so the
    /// conversation stays valid for the next message.
    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.store(true, Ordering::Relaxed);
        }
        if let Some(mut pending) = self.pending.take() {
            for call in &pending.calls {
                pending.results.push(tool_result(call, Err("Stopped by the user.".into())));
            }
            if let (Wait::Draft(_), Some(draft)) = (&pending.wait, &self.draft) {
                draft.stop();
            }
            self.messages.push(json!({"role": "user", "content": pending.results}));
        }
        self.entries.push(Entry::Error(crate::i18n::tr("Stoppet.").into()));
    }

    fn new_conversation(&mut self) {
        self.clear();
        if let Some(project) = &self.conversation_for {
            let _ = std::fs::remove_file(self.store_path(project));
        }
        self.dirty = false;
    }

    fn clear(&mut self) {
        if let Some(running) = self.running.take() {
            running.cancel.store(true, Ordering::Relaxed);
        }
        self.pending = None;
        self.draft = None;
        self.prefix.clear();
        self.messages.clear();
        self.entries.clear();
        self.proposals.clear();
        self.notes.clear();
        self.resumed = false;
    }

    /// Screenshot QA: the panel open on the Ollama settings, without storing them.
    pub fn show_ollama_settings(&mut self) {
        self.load_settings();
        self.open = true;
        self.settings = true;
        self.service = Service::Ollama;
    }

    fn settings(&self) -> Settings {
        Settings {
            service: self.service,
            model: self.model.clone(),
            ollama_url: self.ollama_url.clone(),
            ollama_model: self.ollama_model.clone(),
            read_project: self.read_project,
        }
    }

    fn load_settings(&mut self) {
        self.settings_loaded = true;
        let Ok(text) = std::fs::read_to_string(self.store_dir.join("settings.json")) else {
            return;
        };
        let Ok(settings) = serde_json::from_str::<Settings>(&text) else {
            return;
        };
        self.service = settings.service;
        if assistant_api::MODELS.iter().any(|(id, _)| *id == settings.model) {
            self.model = settings.model;
        }
        if assistant_api::ollama_base(&settings.ollama_url).is_ok() {
            self.ollama_url = settings.ollama_url;
        }
        self.ollama_model = settings.ollama_model;
        self.read_project = settings.read_project;
    }

    fn save_settings(&mut self) {
        let text = serde_json::to_string_pretty(&self.settings()).unwrap_or_default();
        if let Err(error) = std::fs::create_dir_all(&self.store_dir)
            .and_then(|_| std::fs::write(self.store_dir.join("settings.json"), text))
        {
            self.save_error = error.to_string();
        }
    }

    /// Lists Ollama's models in the background.
    fn list_ollama_models(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let base = self.ollama_url.clone();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(assistant_api::ollama_models(&base));
            repaint.request_repaint();
        });
        self.ollama_listing = Some(receiver);
    }

    fn model_label(&self) -> String {
        match self.service {
            Service::Claude => assistant_api::MODELS
                .iter()
                .find(|(id, _)| *id == self.model)
                .map_or(self.model.clone(), |(_, label)| label.to_string()),
            Service::Ollama if self.ollama_model.is_empty() => "Ollama".into(),
            Service::Ollama => format!("Ollama · {}", self.ollama_model),
        }
    }

    /// A project was opened or a new one created; its own conversation is loaded.
    pub fn project_opened(&mut self) {
        self.reload = true;
    }

    fn store_path(&self, project: &Path) -> PathBuf {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(project.to_string_lossy().as_bytes());
        let name: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        self.store_dir.join(format!("{name}.json"))
    }

    /// Stores the conversation for its project file (none for an unsaved project).
    fn save(&mut self) {
        self.dirty = false;
        let Some(project) = self.conversation_for.clone() else {
            return;
        };
        let path = self.store_path(&project);
        if self.messages.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        let saved = Saved {
            project: project.to_string_lossy().into_owned(),
            messages: self.messages.clone(),
            entries: std::mem::take(&mut self.entries),
            proposals: std::mem::take(&mut self.proposals),
            notes: self.notes.clone(),
            prefix: self.prefix.clone(),
        };
        let text = serde_json::to_string(&saved);
        self.entries = saved.entries;
        self.proposals = saved.proposals;
        self.save_error = match text {
            Ok(text) if text.len() <= MAX_SAVED_BYTES => std::fs::create_dir_all(&self.store_dir)
                .and_then(|_| std::fs::write(&path, text))
                .err()
                .map(|e| e.to_string())
                .unwrap_or_default(),
            Ok(_) => crate::i18n::tr("Samtalen er for stor til å lagres. Start en ny samtale.").into(),
            Err(e) => e.to_string(),
        };
    }

    /// Loads the stored conversation of `project`, or starts empty.
    fn load(&mut self, project: Option<&Path>) {
        self.clear();
        self.conversation_for = project.map(Path::to_path_buf);
        let Some(project) = project else {
            return;
        };
        let path = self.store_path(project);
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        if text.len() > MAX_SAVED_BYTES {
            return;
        }
        let Ok(saved) = serde_json::from_str::<Saved>(&text) else {
            return;
        };
        if saved.project != project.to_string_lossy() {
            return;
        }
        // Only a conversation that ends with a complete turn can go on.
        let valid = saved.messages.first().is_some_and(|m| m["role"] == "user")
            && saved.messages.iter().all(|m| m["role"] == "user" || m["role"] == "assistant");
        if !valid {
            return;
        }
        self.messages = saved.messages;
        self.entries = saved.entries;
        self.proposals = saved.proposals;
        self.notes = saved.notes;
        self.prefix = saved.prefix;
        self.resumed = !self.entries.is_empty();
        self.scroll_to_end = true;
    }

    /// Follows the project: loads another project's conversation, keeps the conversation when
    /// only the file name changed (Save as), and stores changes when nothing is running.
    fn sync_project(&mut self, project: Option<&Path>) {
        if self.reload {
            self.reload = false;
            if self.dirty && !self.busy() {
                self.save();
            }
            self.load(project);
            self.dirty = false;
        } else if self.conversation_for.as_deref() != project {
            self.conversation_for = project.map(Path::to_path_buf);
            self.dirty = true;
        }
        if self.dirty && !self.busy() {
            self.save();
        }
    }

    fn tools(&self) -> Vec<(String, String, Value)> {
        let mut tools = procerion_mcp::help_tools();
        if self.drafts() {
            tools.extend(draft::tools());
        } else if self.read_project {
            tools.extend(project_tools());
        }
        tools
    }

    /// Whether the assistant works on a draft of the whole project. A local model has room for
    /// a few small tools, so it proposes ST for one source at a time.
    fn drafts(&self) -> bool {
        self.read_project && self.service == Service::Claude
    }

    fn system(&self) -> String {
        if self.drafts() {
            // The names of the buttons as the user sees them.
            format!(
                "{} Studio's language is `{}`; answer in the language the user writes in. The proposal's button is called «{}», and afterwards «{}».",
                draft::PROMPT,
                crate::i18n::code(),
                crate::i18n::tr("Take in"),
                crate::i18n::tr("Take back"),
            )
        } else {
            system_prompt(crate::i18n::code())
        }
    }

    /// Claude's thinking belongs to the system text and tools it was made with. When they are
    /// others now (a newer Studio, another language, the switch for reading the project), the
    /// thinking so far is left out; what was said and done stays.
    fn follow_prefix(&mut self, system: &str, tools: &[(String, String, Value)]) {
        use sha2::Digest;
        let digest = sha2::Sha256::digest(json!([system, tools]).to_string().as_bytes());
        let now: String = digest.iter().take(12).map(|b| format!("{b:02x}")).collect();
        if self.prefix != now {
            for message in &mut self.messages {
                let Some(blocks) = message["content"].as_array_mut() else {
                    continue;
                };
                blocks.retain(|b| b["type"] != "thinking" && b["type"] != "redacted_thinking");
                if blocks.is_empty() {
                    blocks.push(json!({"type": "text", "text": "…"}));
                }
            }
            self.prefix = now;
        }
    }

    fn request(&mut self, ctx: &egui::Context, steps: usize) {
        if self.service == Service::Ollama {
            if self.ollama_model.is_empty() {
                self.entries.push(Entry::Error(
                    crate::i18n::tr("Velg en Ollama-modell under Innstillinger i panelet.").into(),
                ));
                self.settings = true;
                return;
            }
            let body = assistant_api::ollama_body(
                &self.ollama_model,
                &system_prompt(crate::i18n::code()),
                &self.tools(),
                &self.messages,
            );
            let (sender, events) = mpsc::channel();
            let cancel = Arc::new(AtomicBool::new(false));
            let repaint = ctx.clone();
            assistant_api::start_ollama(self.ollama_url.clone(), body, cancel.clone(), sender, move || {
                repaint.request_repaint()
            });
            self.running = Some(Running {
                events,
                cancel,
                live: String::new(),
                busy: String::new(),
                steps,
            });
            return;
        }
        #[cfg(test)]
        let key = self.test_key.clone().map(|k| (k, KeySource::Environment));
        #[cfg(not(test))]
        let key = assistant_api::api_key();
        let Some((key, _)) = key else {
            self.entries.push(Entry::Error(
                crate::i18n::tr("Ingen API-nøkkel. Legg den inn under Innstillinger i panelet, eller sett ANTHROPIC_API_KEY.").into(),
            ));
            self.settings = true;
            return;
        };
        let (system, tools) = (self.system(), self.tools());
        self.follow_prefix(&system, &tools);
        let body = assistant_api::request_body(&self.model, &system, &tools, &self.messages);
        let (sender, events) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let repaint = ctx.clone();
        assistant_api::start(self.endpoint.clone(), key, body, cancel.clone(), sender, move || repaint.request_repaint());
        self.running = Some(Running {
            events,
            cancel,
            live: String::new(),
            busy: String::new(),
            steps,
        });
    }

    fn send(&mut self, ctx: &egui::Context) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.busy() {
            return;
        }
        self.input.clear();
        self.entries.push(Entry::User(text.clone()));
        let mut content = String::new();
        for note in self.notes.drain(..) {
            content.push_str(&format!("[Studio: {note}]\n"));
        }
        content.push_str(&text);
        self.messages.push(json!({"role": "user", "content": content}));
        self.scroll_to_end = true;
        self.request(ctx, 1);
    }
}

impl Studio {
    /// Device id by name, or the active device.
    fn assistant_device(&self, name: &str) -> Result<Option<u64>, String> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(self.active_device);
        }
        self.instances
            .iter()
            .find(|d| d.name.eq_ignore_ascii_case(name))
            .map(|d| Some(d.id))
            .ok_or_else(|| {
                let names: Vec<&str> = self.instances.iter().map(|d| d.name.as_str()).collect();
                format!("No device \"{name}\". Devices: {}", names.join(", "))
            })
    }

    fn assistant_object(&self, owner: Option<u64>, name: &str) -> Result<usize, String> {
        let found: Vec<usize> = self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, o)| o.owner == owner && o.name.eq_ignore_ascii_case(name.trim()))
            .map(|(i, _)| i)
            .collect();
        match found.as_slice() {
            [index] => Ok(*index),
            _ => Err(format!(
                "No object \"{}\" on this device. Use get_project_overview for the names.",
                name.trim()
            )),
        }
    }

    fn assistant_overview(&self) -> String {
        let mut out = format!("Project: {}\n", self.project_name());
        if self.has_unsaved_changes() {
            out.push_str("The project has unsaved changes.\n");
        }
        let device_label = |owner: Option<u64>| {
            owner
                .and_then(|id| self.instances.iter().find(|d| d.id == id))
                .map_or("Without a device".to_string(), |d| d.name.clone())
        };
        if self.instances.is_empty() {
            out.push_str(
                "No controller added yet (Add device …). Main and the objects below can still be \
                 read, checked and changed, and the AT addresses in their declarations apply: \
                 read_source with name Main works without a device.\n",
            );
        } else {
            out.push_str(&format!("Active device: {}\n", device_label(self.active_device)));
        }
        let mut owners: Vec<Option<u64>> = self.instances.iter().map(|d| Some(d.id)).collect();
        if self.objects.iter().any(|o| o.owner.is_none()) || self.instances.is_empty() {
            owners.push(None);
        }
        for owner in owners {
            out.push_str(&format!("\n## {}\n", device_label(owner)));
            if let Some(device) = owner.and_then(|id| self.instances.iter().find(|d| d.id == id)) {
                out.push_str(&format!(
                    "Model: {} ({})\n",
                    device.entry.model.name, device.entry.package.name
                ));
                if let Some(rack) = &device.local_io {
                    out.push_str(&format!("Local I/O: {} with {} modules\n", rack.head, rack.modules.len()));
                }
                for coupler in &device.remote_io {
                    out.push_str(&format!("Coupler: {} ({}, {})\n", coupler.name, coupler.product(), coupler.network_name()));
                }
            }
            out.push_str("Objects: Main (PROGRAM, ST)\n");
            for object in self.objects.iter().filter(|o| o.owner == owner) {
                let globals = if object.kind == objects::Kind::Gvl {
                    format!(
                        ", {} global variables usable in Main and all POUs",
                        global_declarations(&object.source).len()
                    )
                } else {
                    String::new()
                };
                out.push_str(&format!(
                    "- {} ({}, {}{globals})\n",
                    object.name,
                    object.kind.label(),
                    object.language.label()
                ));
            }
        }
        out
    }

    fn assistant_source(&self, input: &Value) -> Result<String, String> {
        let owner = self.assistant_device(input["device"].as_str().unwrap_or(""))?;
        let name = input["name"].as_str().unwrap_or("").trim();
        if name.eq_ignore_ascii_case("main") {
            // The globals first: a long Main would otherwise push them out of a small model's view.
            let globals = self.assistant_globals(owner);
            let main = self.main_source(owner);
            return Ok(if globals.is_empty() {
                main.to_string()
            } else {
                format!("{}\n\nMain:\n{main}", globals.trim_start())
            });
        }
        let object = &self.objects[self.assistant_object(owner, name)?];
        Ok(match object.language {
            objects::Language::St => object.source.clone(),
            objects::Language::Fbd => {
                match crate::fbd_compile::with_declarations(
                    &object.fbd.document,
                    &object.name,
                    &object.declarations,
                ) {
                    Ok(st) => format!("FBD object, translated to ST as Studio builds it:\n{st}"),
                    Err(e) => format!(
                        "FBD object. Declarations:\n{}\n\n(Could not translate the diagram to ST: {e})",
                        object.declarations
                    ),
                }
            }
            _ => format!(
                "{} object. Declarations:\n{}\n\nThe diagram as JSON:\n{}",
                object.language.label(),
                object.declarations,
                serde_json::to_string(&object.ladder).unwrap_or_default()
            ),
        })
    }

    /// Where `name` occurs on a device: every line in Main and the ST objects (GVLs included) and
    /// in FBD/Ladder declarations, declarations first; without a hit, similar declared names.
    fn assistant_find_symbol(&self, input: &Value) -> Result<String, String> {
        let owner = self.assistant_device(input["device"].as_str().unwrap_or(""))?;
        let name = input["name"].as_str().unwrap_or("").trim();
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            return Err("Give a name of letters, digits, _ and . only.".into());
        }
        let wanted = name.rsplit('.').next().unwrap_or(name);
        let mut sources: Vec<(String, String)> = vec![("Main".into(), self.main_source(owner).to_string())];
        for object in self.objects.iter().filter(|o| o.owner == owner || o.owner.is_none()) {
            match object.language {
                objects::Language::St => sources.push((object.name.clone(), object.source.clone())),
                _ => sources.push((format!("{} (declarations)", object.name), object.declarations.clone())),
            }
        }
        let mut declarations = Vec::new();
        let mut uses = Vec::new();
        for (source_name, text) in &sources {
            for (number, line) in text.lines().enumerate() {
                if !whole_word(line, wanted) {
                    continue;
                }
                let entry = format!("{source_name}:{}: {}", number + 1, line.trim());
                if declares(line, wanted) {
                    declarations.push(entry);
                } else {
                    uses.push(entry);
                }
            }
        }
        if declarations.is_empty() && uses.is_empty() {
            let lower = wanted.to_ascii_lowercase();
            let mut similar: Vec<String> = sources
                .iter()
                .flat_map(|(_, text)| text.lines())
                .filter_map(|line| line.split(':').next().map(str::trim))
                .flat_map(|names| names.split(',').map(|n| n.split_whitespace().next().unwrap_or("").to_string()))
                .filter(|n| {
                    let n = n.to_ascii_lowercase();
                    n.len() > 1 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && (n.contains(&lower) || lower.contains(&n))
                })
                .collect();
            similar.sort();
            similar.dedup();
            similar.truncate(8);
            return Ok(if similar.is_empty() {
                format!("{name} does not occur on this device.")
            } else {
                format!("{name} does not occur on this device. Similar names: {}.", similar.join(", "))
            });
        }
        let mut out = String::new();
        if !declarations.is_empty() {
            out.push_str("Declared:\n");
            for line in declarations.iter().take(20) {
                out.push_str(&format!("  {line}\n"));
            }
        }
        if !uses.is_empty() {
            out.push_str(&format!("Used ({}):\n", uses.len()));
            for line in uses.iter().take(60) {
                out.push_str(&format!("  {line}\n"));
            }
        }
        Ok(out)
    }

    /// The global variables of the GVLs that Main sees, as a note before Main's source.
    fn assistant_globals(&self, owner: Option<u64>) -> String {
        const LIMIT: usize = 400;
        let mut out = String::new();
        let mut shown = 0usize;
        for object in self
            .objects
            .iter()
            .filter(|o| o.owner == owner && o.kind == objects::Kind::Gvl)
        {
            let declarations = global_lines(&object.source);
            if declarations.is_empty() {
                continue;
            }
            if out.is_empty() {
                out.push_str(
                    "(Studio: global variables from the GVLs of this device, with the module each \
                     belongs to in its comment. Main and all POUs use them without declaring them.)\n",
                );
            }
            out.push_str(&format!("GVL {}:\n", object.name));
            for (i, declaration) in declarations.iter().enumerate() {
                if shown == LIMIT {
                    out.push_str(&format!(
                        "… {} more; read_source {} for all.\n",
                        declarations.len() - i,
                        object.name
                    ));
                    break;
                }
                out.push_str(&format!("  {declaration}\n"));
                shown += 1;
            }
        }
        out
    }

    fn assistant_messages(&self, ctx: &egui::Context) -> String {
        let mut out = String::new();
        let findings = self.st_messages(ctx);
        if findings.is_empty() {
            out.push_str("No ST errors or warnings for the active device.\n");
        } else {
            for finding in findings.iter().take(100) {
                out.push_str(&finding.summary());
                out.push('\n');
            }
        }
        let recent = self.messages.recent(10);
        if !recent.is_empty() {
            out.push_str("\nLatest status messages, oldest first:\n");
            for line in recent {
                out.push_str(&format!("- {line}\n"));
            }
        }
        out
    }

    fn assistant_propose(&mut self, input: &Value) -> Result<String, String> {
        let owner = self.assistant_device(input["device"].as_str().unwrap_or(""))?;
        let name = input["name"].as_str().unwrap_or("").trim().to_string();
        let new_source = input["new_source"]
            .as_str()
            .ok_or("new_source is missing.")?
            .to_string();
        let summary = input["summary"].as_str().unwrap_or("").trim().to_string();
        let (object, base, label) = if name.eq_ignore_ascii_case("main") {
            (None, self.main_source(owner).to_string(), "Main".to_string())
        } else {
            let index = self.assistant_object(owner, &name)?;
            let object = &self.objects[index];
            if object.language != objects::Language::St {
                return Err("Only ST objects and Main can be changed; FBD and Ladder are read-only.".into());
            }
            (Some(object.name.clone()), object.source.clone(), object.name.clone())
        };
        if base == new_source {
            return Err("The proposal is the same as the current source.".into());
        }
        self.assistant.proposals.push(Proposal {
            owner,
            object,
            label,
            summary,
            base,
            new_source,
            state: ProposalState::Open,
            draft: false,
            changes: Vec::new(),
        });
        let index = self.assistant.proposals.len() - 1;
        self.assistant.entries.push(Entry::Proposal(index));
        Ok("The proposal is shown to the user with Apply and Reject. It is not applied yet; \
            you will be told the outcome with the next user message."
            .into())
    }

    /// The Check ST bundle with the candidate in place of the current source, and the local
    /// structure findings. Studio's state is the same afterwards.
    fn assistant_check_bundle(&mut self, input: &Value) -> Result<(String, String), String> {
        let owner = self.assistant_device(input["device"].as_str().unwrap_or(""))?;
        if owner != self.active_device || self.main_owner != self.active_device {
            return Err("check_st works on the active device. Ask the user to select the device in the project tree first.".into());
        }
        let name = input["name"].as_str().unwrap_or("").trim().to_string();
        let candidate = input["new_source"].as_str().ok_or("new_source is missing.")?.to_string();
        if candidate.len() > 1_000_000 {
            return Err("The source exceeds the 1 MB limit.".into());
        }
        let label = if name.eq_ignore_ascii_case("main") { "Main".to_string() } else { name.clone() };
        let mut local = String::new();
        let findings = crate::build_diagnostics::local_structure(&candidate, self.dialect);
        if findings.is_empty() {
            local.push_str("Local structure check: no problems.\n");
        } else {
            for finding in findings.iter().take(50) {
                local.push_str(&format!(
                    "error · {label} line {}:{} · {}\n",
                    finding.line, finding.column, finding.message
                ));
            }
        }
        let bundle = if name.eq_ignore_ascii_case("main") {
            crate::source_bundle::assemble_entries(
                &[("Entry program".into(), None, candidate)],
                self.active_device,
                &self.objects,
            )
        } else {
            let index = self.assistant_object(owner, &name)?;
            if self.objects[index].language != objects::Language::St {
                return Err("Only ST objects and Main can be checked this way.".into());
            }
            let old = std::mem::replace(&mut self.objects[index].source, candidate.clone());
            let entries = if self.objects[index].kind == objects::Kind::Program {
                vec![(self.objects[index].name.clone(), Some(index), candidate)]
            } else {
                vec![("Entry program".into(), None, self.source.clone())]
            };
            let bundle = crate::source_bundle::assemble_entries(&entries, self.active_device, &self.objects);
            self.objects[index].source = old;
            bundle
        };
        Ok((bundle, local))
    }

    /// The build source of the active device with the candidate (if any) in place of its source;
    /// Studio's state is the same afterwards.
    fn assistant_build_source(&mut self, input: &Value) -> Result<String, String> {
        let owner = self.assistant_device(input["device"].as_str().unwrap_or(""))?;
        if owner != self.active_device || self.main_owner != self.active_device {
            return Err("build_st works on the active device. Ask the user to select the device in the project tree first.".into());
        }
        let Some(candidate) = input["new_source"].as_str().map(str::to_string) else {
            return self.configured_build_source();
        };
        if candidate.len() > 1_000_000 {
            return Err("The source exceeds the 1 MB limit.".into());
        }
        let name = input["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() || name.eq_ignore_ascii_case("main") {
            let old = std::mem::replace(&mut self.source, candidate);
            let source = self.configured_build_source();
            self.source = old;
            return source;
        }
        let index = self.assistant_object(owner, &name)?;
        if self.objects[index].language != objects::Language::St {
            return Err("Only ST objects and Main can be replaced for a trial build.".into());
        }
        let old = std::mem::replace(&mut self.objects[index].source, candidate);
        let source = self.configured_build_source();
        self.objects[index].source = old;
        source
    }

    /// Starts a trial build on another thread; the receiver gets the report for the assistant.
    pub(crate) fn assistant_start_build(&mut self, input: &Value) -> Result<mpsc::Receiver<String>, String> {
        let source = self.assistant_build_source(input)?;
        let job = self.current_runtime().trial_build(source)?;
        let target = self.current_runtime().build_target();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(build_report(job(), target.as_deref()));
        });
        Ok(receiver)
    }

    fn assistant_tool(&mut self, ctx: &egui::Context, name: &str, input: &Value) -> Result<String, String> {
        if let Some(raw) = input.get("__invalid_json") {
            let _ = raw;
            return Err("INVALID_JSON: the tool input was not complete JSON. Send the call again.".into());
        }
        if let Some(result) = procerion_mcp::call_help_tool(name, input) {
            return result;
        }
        if !self.assistant.read_project {
            return Err("The user has not allowed reading the project.".into());
        }
        match name {
            "get_project_overview" => Ok(self.assistant_overview()),
            "find_symbol" => self.assistant_find_symbol(input),
            "read_source" => self.assistant_source(input),
            "get_messages" => Ok(self.assistant_messages(ctx)),
            "get_watch_values" => Ok(self
                .current_runtime()
                .watch_report(input["filter"].as_str().unwrap_or(""))),
            "propose_st_change" => self.assistant_propose(input),
            _ => Err(format!("Unknown tool {name}.")),
        }
    }

    fn tool_line(name: &str, input: &Value) -> String {
        let arg = |key: &str| input[key].as_str().unwrap_or("").to_string();
        match name {
            "search_help" => crate::i18n::format("Søkte i hjelpen: {}", &[&arg("query")]),
            "read_help_page" => crate::i18n::format("Leste hjelpesiden {}", &[&arg("id")]),
            "get_example" => crate::i18n::format("Hentet eksemplet {}", &[&arg("name")]),
            "list_help_topics" => crate::i18n::tr("Leste innholdet i hjelpen").into(),
            "list_templates" => crate::i18n::tr("Leste listen over maler og eksempler").into(),
            "read_template" => crate::i18n::format("Leste malen {}", &[&arg("name")]),
            "get_project_overview" => crate::i18n::tr("Leste prosjektoversikten").into(),
            "find_symbol" => crate::i18n::format("Slo opp {}", &[&arg("name")]),
            "read_source" => crate::i18n::format("Leste {}", &[&arg("name")]),
            "get_messages" => crate::i18n::tr("Leste meldingene").into(),
            "get_watch_values" => crate::i18n::tr("Leste Watch-verdiene").into(),
            "propose_st_change" => crate::i18n::format("Foreslo en endring i {}", &[&arg("name")]),
            "check_st" => crate::i18n::format("Kontrollerte et forslag til {}", &[&arg("name")]),
            "build_st" if input.get("new_source").is_some() => crate::i18n::format("Prøvebygde et forslag til {}", &[&arg("name")]),
            "build_st" => crate::i18n::tr("Prøvebygde prosjektet").into(),
            "project_info" | "list_items" | "get_tasks" | "get_tests" | "variables" => crate::i18n::tr("Read the draft").into(),
            "read_item" | "read_diagram" => crate::i18n::format("Leste {}", &[&arg("item")]),
            "read_setup" => crate::i18n::format("Leste {}", &[&arg("setup")]),
            "describe_format" => crate::i18n::format("Read how {} is written", &[&arg("topic")]),
            "list_devices" | "list_libraries" | "list_scope_views" => crate::i18n::tr("Read what Studio has to add").into(),
            "write_item" | "write_diagram" => crate::i18n::format("Wrote {} in the draft", &[&arg("item")]),
            "write_setup" => crate::i18n::format("Wrote {} in the draft", &[&arg("setup")]),
            "add_item" => crate::i18n::format("Added {} to the draft", &[&arg("name")]),
            "add_library" => crate::i18n::format("Added {} to the draft", &[&arg("library")]),
            "add_device" => crate::i18n::format("Added {} to the draft", &[&arg("model")]),
            "rename_item" => crate::i18n::format("Renamed {} in the draft", &[&arg("item")]),
            "remove_item" => crate::i18n::format("Removed {} from the draft", &[&arg("item")]),
            "set_tasks" => crate::i18n::tr("Set the tasks in the draft").into(),
            "set_tests" => crate::i18n::tr("Wrote tests in the draft").into(),
            "check" | "analyze" => crate::i18n::tr("Checked the draft").into(),
            "build" => crate::i18n::tr("Built the draft").into(),
            "run_tests" => crate::i18n::tr("Ran the tests").into(),
            "simulate" => crate::i18n::tr("Simulated the draft").into(),
            "read_recording" | "analyse_recording" => crate::i18n::format("Leste {}", &[&arg("recording")]),
            "export" => crate::i18n::format("Exported the draft as {}", &[&arg("format")]),
            _ => name.to_string(),
        }
    }

    /// Takes the worker's events; runs the tools when the reply asks for them.
    /// Finishes a turn that waits for the ST check.
    fn assistant_poll_check(&mut self, ctx: &egui::Context) {
        let Some(pending) = &self.assistant.pending else {
            return;
        };
        let started = pending.started.elapsed();
        let answer = match &pending.wait {
            Wait::Check(_) => None,
            Wait::Build(build) => Some((build.try_recv().map(Ok), BUILD_TIMEOUT, "The trial build did not finish within 5 minutes.")),
            Wait::Draft(call) => Some((call.try_recv(), draft::CALL_TIMEOUT, "The call did not finish within 10 minutes and was stopped.")),
        };
        if let Some((answer, limit, late)) = answer {
            let outcome = match answer {
                Ok(outcome) => outcome,
                Err(mpsc::TryRecvError::Empty) if started < limit => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if let (Wait::Draft(_), Some(draft)) = (&pending.wait, &self.assistant.draft) {
                        draft.stop();
                    }
                    Err(late.into())
                }
                Err(mpsc::TryRecvError::Disconnected) => Err("It stopped without a result.".into()),
            };
            self.assistant_answer(ctx, outcome);
            return;
        }
        let Some(checker) = &mut self.assistant.checker else {
            return;
        };
        checker.poll();
        let timed_out = pending.started.elapsed() > std::time::Duration::from_secs(90);
        if checker.busy && !timed_out {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        let mut text = match &pending.wait {
            Wait::Check(local) => local.clone(),
            _ => String::new(),
        };
        match (&checker.result, timed_out && checker.busy) {
            (_, true) => text.push_str("Check ST did not finish within 90 seconds.\n"),
            (Some(Ok(report)), _) => {
                let errors = report.diagnostics.iter().filter(|f| f.severity == "error").count();
                text.push_str(&format!(
                    "Check ST ({}): {} error(s), {} finding(s) in all.\n",
                    report.engine,
                    errors,
                    report.total
                ));
                for finding in report.diagnostics.iter().take(50) {
                    let issue = &finding.location;
                    text.push_str(&format!(
                        "{} · {} line {}:{} · {}\n",
                        finding.severity, issue.source, issue.line, issue.column, issue.message
                    ));
                }
            }
            (Some(Err(error)), _) => text.push_str(&format!("Check ST is not available: {error}\n")),
            (None, _) => text.push_str("Check ST gave no result.\n"),
        }
        self.assistant_answer(ctx, Ok(text));
    }

    fn assistant_poll(&mut self, ctx: &egui::Context) {
        self.assistant_poll_check(ctx);
        let Some(running) = &mut self.assistant.running else {
            return;
        };
        let mut done = None;
        while let Ok(event) = running.events.try_recv() {
            match event {
                Event::Text(text) => {
                    running.live.push_str(&text);
                    running.busy.clear();
                }
                Event::Busy(what) => running.busy = what,
                Event::Done(result) => done = Some(result),
            }
        }
        let Some(result) = done else {
            return;
        };
        let steps = running.steps;
        self.assistant.running = None;
        self.assistant.scroll_to_end = true;
        self.assistant.dirty = true;
        let message = match result {
            Ok(message) => message,
            Err(error) => {
                self.assistant.entries.push(Entry::Error(error));
                self.assistant_offer_draft();
                return;
            }
        };
        let content = assistant_api::after_fallback(message["content"].clone());
        self.assistant
            .messages
            .push(json!({"role": "assistant", "content": content}));
        let blocks = content.as_array().cloned().unwrap_or_default();
        let text: String = blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("");
        if !text.trim().is_empty() {
            self.assistant.entries.push(Entry::Assistant(text));
        }
        match message["stop_reason"].as_str() {
            Some("tool_use") => {
                let calls = blocks.iter().filter(|b| b["type"] == "tool_use").cloned().collect();
                self.assistant_run_calls(ctx, calls, Vec::new(), steps);
            }
            Some("max_tokens") => self.assistant.entries.push(Entry::Error(
                crate::i18n::tr("Svaret ble for langt og ble kuttet. Be om en kortere versjon.").into(),
            )),
            Some("refusal") => self.assistant.entries.push(Entry::Error(
                crate::i18n::tr("Assistenten avslo denne forespørselen.").into(),
            )),
            _ => {}
        }
        if message["stop_reason"] != "tool_use" {
            // A call that was cut off still needs an answer before the conversation goes on.
            let cut: Vec<Value> = blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .map(|call| tool_result(call, Err("Not run: the reply was cut off before this call was complete.".into())))
                .collect();
            if !cut.is_empty() {
                self.assistant.messages.push(json!({"role": "user", "content": cut}));
            }
            self.assistant_offer_draft();
        }
    }

    /// Answers the calls of one reply in their order; stops at one that takes time.
    fn assistant_run_calls(&mut self, ctx: &egui::Context, mut calls: std::collections::VecDeque<Value>, mut results: Vec<Value>, steps: usize) {
        while let Some(call) = calls.front().cloned() {
            let name = call["name"].as_str().unwrap_or("").to_owned();
            let input = &call["input"];
            self.assistant.entries.push(Entry::Tool(Self::tool_line(&name, input)));
            self.assistant.scroll_to_end = true;
            let ready = self.assistant.read_project && input.get("__invalid_json").is_none();
            let waits = if ready && self.assistant.drafts() && draft::is_draft_tool(&name) {
                self.assistant_draft_call(&name, input).map(|r| Some(Wait::Draft(r)))
            } else if ready && name == "build_st" {
                self.assistant_start_build(input).map(|r| Some(Wait::Build(r)))
            } else if ready && name == "check_st" {
                self.assistant_check_bundle(input).map(|(bundle, local)| {
                    self.assistant.checker.get_or_insert_with(Default::default).request(bundle, ctx);
                    Some(Wait::Check(local))
                })
            } else {
                Ok(None)
            };
            let outcome = match waits {
                Ok(Some(wait)) => {
                    self.assistant.pending = Some(Pending { results, calls, wait, steps, started: std::time::Instant::now() });
                    ctx.request_repaint();
                    return;
                }
                Ok(None) => self.assistant_tool(ctx, &name, input),
                Err(error) => Err(error),
            };
            results.push(tool_result(&call, outcome));
            calls.pop_front();
        }
        self.assistant.messages.push(json!({"role": "user", "content": results}));
        if steps >= if self.assistant.drafts() { MAX_DRAFT_STEPS } else { MAX_STEPS } {
            // The tool results are kept: the next message goes on from them.
            self.assistant.entries.push(Entry::Error(
                crate::i18n::tr("Assistenten stoppet etter mange steg. Skriv «fortsett» for å la den jobbe videre.").into(),
            ));
            self.assistant_offer_draft();
            return;
        }
        self.assistant.request(ctx, steps + 1);
    }

    /// The call that waited is answered; the rest of the reply's calls follow.
    fn assistant_answer(&mut self, ctx: &egui::Context, outcome: Result<String, String>) {
        let Some(mut pending) = self.assistant.pending.take() else {
            return;
        };
        if let Some(call) = pending.calls.pop_front() {
            pending.results.push(tool_result(&call, outcome));
        }
        self.assistant_run_calls(ctx, pending.calls, pending.results, pending.steps);
    }

    fn apply_proposal(&mut self, index: usize) {
        let Some(proposal) = self.assistant.proposals.get(index) else {
            return;
        };
        if proposal.draft {
            return self.apply_draft(index);
        }
        let (owner, object, base, new_source, label) = (
            proposal.owner,
            proposal.object.clone(),
            proposal.base.clone(),
            proposal.new_source.clone(),
            proposal.label.clone(),
        );
        let message = crate::i18n::tr("Endringen fra assistenten er satt inn. Angre fjerner den.").to_string();
        let current = match &object {
            None => self.main_source(owner).to_string(),
            Some(name) => match self.assistant_object(owner, name) {
                Ok(i) => self.objects[i].source.clone(),
                Err(_) => String::new(),
            },
        };
        if current != base {
            self.project_message = crate::i18n::tr(
                "Kilden er endret siden forslaget. Be assistenten om et nytt forslag.",
            )
            .into();
            return;
        }
        match object {
            None => {
                self.select_device(owner);
                self.open(Tab::Main);
                self.editor
                    .apply_source_edit(self.source.clone(), new_source, 0..0, message);
            }
            Some(name) => {
                let Ok(i) = self.assistant_object(owner, &name) else {
                    return;
                };
                self.select_device(owner);
                self.open(Tab::Object(i));
                let object = &mut self.objects[i];
                object
                    .editor
                    .apply_source_edit(object.source.clone(), new_source, 0..0, message);
            }
        }
        self.assistant.proposals[index].state = ProposalState::Applied;
        self.assistant.dirty = true;
        self.assistant
            .notes
            .push(format!("the user applied your proposal for {label}"));
    }

    pub(super) fn assistant_ui(&mut self, ui: &mut egui::Ui) {
        self.assistant_poll(ui);
        let project = self.project_path.clone();
        self.assistant.sync_project(project.as_deref());
        if !self.assistant.settings_loaded {
            self.assistant.load_settings();
        }
        if !self.assistant.open {
            return;
        }
        let mut apply = None;
        let mut draft_choice = None;
        // Looked at when it matters, and not in every frame of a large project.
        let open = self.assistant.proposals.iter().rposition(|p| p.draft && p.state == ProposalState::Open);
        let behind = open.is_some_and(|at| {
            let id = egui::Id::unique("assistant-draft-behind");
            let time = ui.input(|i| i.time);
            match ui.data(|d| d.get_temp::<(usize, f64, bool)>(id)) {
                Some((was, looked, behind)) if was == at && time - looked < 1.0 => behind,
                _ => {
                    let behind = self.draft_is_behind(&self.assistant.proposals[at]);
                    ui.data_mut(|d| d.insert_temp(id, (at, time, behind)));
                    behind
                }
            }
        });
        let width = ui.content_rect().width();
        egui::Panel::right("assistant")
            .resizable(true)
            .default_size((width * 0.3).clamp(320.0, 440.0))
            .min_size(300.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.strong(crate::i18n::tr("Assistent"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("×").on_hover_text(crate::i18n::tr("Lukk")).clicked() {
                            self.assistant.open = false;
                        }
                        if ui
                            .small_button(crate::i18n::tr("Innstillinger"))
                            .clicked()
                        {
                            self.assistant.settings = !self.assistant.settings;
                            self.assistant.key_source = None;
                        }
                        if ui
                            .small_button(crate::i18n::tr("Ny samtale"))
                            .clicked()
                        {
                            self.assistant.new_conversation();
                        }
                    });
                });
                ui.separator();
                if self.assistant.settings {
                    self.assistant_settings_ui(ui);
                    ui.separator();
                }
                let input_height = 140.0;
                let height = (ui.available_height() - input_height).max(80.0);
                egui::ScrollArea::vertical()
                    .max_height(height)
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.assistant.resumed {
                            ui.weak(crate::i18n::tr("Samtalen fortsetter fra forrige økt. «Ny samtale» starter på nytt."));
                            ui.add_space(4.0);
                        }
                        if !self.assistant.save_error.is_empty() {
                            ui.colored_label(crate::theme::warning(), crate::i18n::format("Samtalen ble ikke lagret: {}", &[&self.assistant.save_error]));
                        }
                        if self.assistant.entries.is_empty() {
                            ui.weak(crate::i18n::tr(
                                "Spør om hva som helst i prosjektet: hvordan du mapper I/O, skriver en tidtaker i ST, hva en byggefeil betyr eller hva neste steg er. Assistenten leser hjelpen og prosjektet, og foreslår endringer du selv godtar.",
                            ));
                            ui.add_space(6.0);
                            match self.assistant.service {
                                Service::Claude => {
                                    ui.weak(crate::i18n::tr(
                                        "Spørsmålene og det assistenten leser, sendes til Anthropic (Claude). Passord og nøkler sendes aldri.",
                                    ));
                                }
                                Service::Ollama if assistant_api::ollama_is_local(&self.assistant.ollama_url) => {
                                    ui.weak(crate::i18n::tr(
                                        "Ollama kjører på denne maskinen: spørsmålene og det assistenten leser, forlater den ikke.",
                                    ));
                                }
                                Service::Ollama => {
                                    ui.weak(crate::i18n::format(
                                        "Spørsmålene og det assistenten leser, sendes til Ollama på {}. Passord og nøkler sendes aldri.",
                                        &[&self.assistant.ollama_url],
                                    ));
                                }
                            }
                        }
                        for (index, entry) in self.assistant.entries.iter().enumerate() {
                            match entry {
                                Entry::User(text) => {
                                    ui.add_space(4.0);
                                    egui::Frame::group(ui.style()).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(egui::RichText::new(text).strong());
                                    });
                                }
                                Entry::Assistant(text) => markdown_ui(ui, index, text),
                                Entry::Tool(line) => {
                                    ui.weak(format!("· {line}"));
                                }
                                Entry::Error(text) => {
                                    ui.colored_label(crate::theme::warning(), text);
                                }
                                Entry::Proposal(p) => {
                                    if let Some(proposal) = self.assistant.proposals.get(*p).filter(|p| p.draft) {
                                        let open = proposal.state == ProposalState::Open;
                                        let card = draft::card(ui, *p, proposal, open && behind, self.current_runtime().connected(), self.assistant.busy());
                                        if let Some(choice) = card {
                                            draft_choice = Some((*p, choice));
                                        }
                                    } else if let Some(proposal) = self.assistant.proposals.get(*p) {
                                        if let Some(choice) = proposal_ui(ui, *p, proposal) {
                                            apply = Some((*p, choice));
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(running) = &self.assistant.running {
                            if !running.live.is_empty() {
                                markdown_ui(ui, usize::MAX, &running.live);
                            }
                            ui.horizontal(|ui| {
                                ui.spinner();
                                let what = if running.busy == "thinking" {
                                    crate::i18n::tr("Tenker …").to_string()
                                } else if let Some(tool) = running.busy.strip_prefix("tool:") {
                                    crate::i18n::format("Bruker {} …", &[tool])
                                } else {
                                    crate::i18n::tr("Skriver …").to_string()
                                };
                                ui.weak(what);
                            });
                        }
                        if let Some(pending) = &self.assistant.pending {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.weak(match pending.wait {
                                    Wait::Draft(_) => crate::i18n::tr("Working on the draft …"),
                                    _ => crate::i18n::tr("Kontrollerer forslaget med Kontroller ST …"),
                                });
                            });
                        }
                        if self.assistant.scroll_to_end {
                            ui.scroll_to_cursor(Some(egui::Align::BOTTOM));
                            self.assistant.scroll_to_end = false;
                        }
                    });
                ui.separator();
                let input_id = ui.make_persistent_id("assistant-input");
                // Enter sends; Shift+Enter is a new line in the text field.
                let enter = ui.memory(|m| m.has_focus(input_id))
                    // consume_key compares modifiers logically and ignores Shift, so Shift+Enter
                    // would send too: check it first.
                    && ui.input_mut(|i| !i.modifiers.shift && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let response = ui.add(
                    egui::TextEdit::multiline(&mut self.assistant.input)
                        .id(input_id)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Skriv et spørsmål … (Enter sender, Shift+Enter gir ny linje)"))),
                );
                ui.horizontal(|ui| {
                    if self.assistant.busy() {
                        if ui.button(crate::i18n::tr("Stopp")).clicked() {
                            self.assistant.stop();
                            self.assistant_offer_draft();
                        }
                    } else if (ui
                        .add_enabled(!self.assistant.input.trim().is_empty(), egui::Button::new(crate::i18n::tr("Send")))
                        .clicked()
                        || enter)
                        && !self.assistant.input.trim().is_empty()
                    {
                        self.assistant.send(ui);
                        response.request_focus();
                    }
                    ui.weak(self.assistant.model_label());
                });
            });
        match draft_choice {
            Some((index, draft::Choice::Apply)) => self.apply_draft(index),
            Some((index, draft::Choice::Reject)) => self.reject_draft(index),
            Some((index, draft::Choice::Undo)) => self.undo_draft(index),
            None => {}
        }
        match apply {
            Some((index, true)) => self.apply_proposal(index),
            Some((index, false)) => {
                let proposal = &mut self.assistant.proposals[index];
                proposal.state = ProposalState::Rejected;
                self.assistant.dirty = true;
                let note = format!("the user rejected your proposal for {}", proposal.label);
                self.assistant.notes.push(note);
            }
            None => {}
        }
    }

    pub(crate) fn assistant_settings_ui(&mut self, ui: &mut egui::Ui) {
        let before = self.assistant.settings();
        self.assistant_service_ui(ui);
        if self.assistant.settings() != before {
            self.assistant.save_settings();
        }
    }

    fn assistant_service_ui(&mut self, ui: &mut egui::Ui) {
        let assistant = &mut self.assistant;
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Tjeneste"));
            egui::ComboBox::from_id_salt("assistant-service")
                .selected_text(match assistant.service {
                    Service::Claude => crate::i18n::tr("Claude (Anthropic)"),
                    Service::Ollama => crate::i18n::tr("Ollama (lokal modell)"),
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut assistant.service, Service::Claude, crate::i18n::tr("Claude (Anthropic)"));
                    ui.selectable_value(&mut assistant.service, Service::Ollama, crate::i18n::tr("Ollama (lokal modell)"));
                });
        });
        if assistant.service == Service::Ollama {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Adresse"));
                ui.add(crate::theme::field(&mut assistant.ollama_url).desired_width(212.0));
                if ui.small_button(crate::i18n::tr("Hent modeller")).clicked() {
                    assistant.ollama_models = None;
                    assistant.list_ollama_models(ui.ctx());
                }
            });
            if let Err(error) = assistant_api::ollama_base(&assistant.ollama_url) {
                ui.colored_label(crate::theme::warning(), error);
            }
            if let Some(receiver) = &assistant.ollama_listing {
                if let Ok(result) = receiver.try_recv() {
                    assistant.ollama_models = Some(result);
                    assistant.ollama_listing = None;
                }
            }
            if assistant.ollama_models.is_none() && assistant.ollama_listing.is_none() {
                assistant.list_ollama_models(ui.ctx());
            }
            match &assistant.ollama_models {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(crate::i18n::tr("Henter modellene fra Ollama …"));
                    });
                }
                Some(Err(error)) => {
                    ui.colored_label(crate::theme::warning(), error);
                }
                Some(Ok(models)) => {
                    let models = models.clone();
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Modell"));
                        egui::ComboBox::from_id_salt("assistant-ollama-model")
                            .selected_text(if assistant.ollama_model.is_empty() {
                                crate::i18n::tr("Velg …").to_string()
                            } else {
                                assistant.ollama_model.clone()
                            })
                            .show_ui(ui, |ui| {
                                for (name, tools) in &models {
                                    if *tools {
                                        ui.selectable_value(&mut assistant.ollama_model, name.clone(), name);
                                    } else {
                                        ui.add_enabled(
                                            false,
                                            egui::Button::selectable(false, crate::i18n::format("{} (uten verktøy)", &[name])),
                                        );
                                    }
                                }
                            });
                    });
                    if models.is_empty() {
                        ui.weak(crate::i18n::tr("Ollama har ingen modeller. Hent en med for eksempel «ollama pull qwen3:14b»."));
                    } else if !models.iter().any(|(_, tools)| *tools) {
                        ui.weak(crate::i18n::tr("Ingen av modellene støtter verktøy, som assistenten trenger."));
                    }
                }
            }
            ui.weak(crate::i18n::tr(
                "Modellen må støtte verktøy. Store modeller kan bruke litt tid på første svar.",
            ));
            ui.checkbox(
                &mut assistant.read_project,
                crate::i18n::tr("La assistenten lese prosjektet og meldingene"),
            )
            .on_hover_text(crate::i18n::tr(
                "Av: assistenten ser bare hjelpen og det du skriver.",
            ));
            return;
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Modell"));
            egui::ComboBox::from_id_salt("assistant-model")
                .selected_text(
                    assistant_api::MODELS
                        .iter()
                        .find(|(id, _)| *id == assistant.model)
                        .map_or(assistant.model.as_str(), |(_, l)| *l),
                )
                .show_ui(ui, |ui| {
                    for (id, label) in assistant_api::MODELS {
                        ui.selectable_value(&mut assistant.model, id.to_string(), label);
                    }
                });
        });
        ui.checkbox(
            &mut assistant.read_project,
            crate::i18n::tr("La assistenten lese prosjektet og meldingene"),
        )
        .on_hover_text(crate::i18n::tr(
            "Av: assistenten ser bare hjelpen og det du skriver.",
        ));
        let source = *assistant
            .key_source
            .get_or_insert_with(|| assistant_api::api_key().map(|(_, source)| source));
        match source {
            Some(KeySource::Environment) => {
                ui.weak(crate::i18n::tr("API-nøkkel: fra miljøvariabelen ANTHROPIC_API_KEY."));
            }
            Some(KeySource::Keyring) => {
                ui.horizontal(|ui| {
                    ui.weak(crate::i18n::tr("API-nøkkel: lagret i nøkkelringen."));
                    if ui.small_button(crate::i18n::tr("Fjern nøkkelen")).clicked() {
                        assistant.key_source = None;
                        assistant.key_message = match assistant_api::forget_key() {
                            Ok(()) => crate::i18n::tr("Nøkkelen er fjernet.").into(),
                            Err(e) => e,
                        };
                    }
                });
            }
            None => {
                ui.label(crate::i18n::tr("API-nøkkel fra Anthropic (console.anthropic.com):"));
                ui.horizontal(|ui| {
                    ui.add(
                        crate::theme::field(&mut assistant.key_input)
                            .password(true)
                            .desired_width(232.0),
                    );
                    if ui
                        .add_enabled(!assistant.key_input.trim().is_empty(), egui::Button::new(crate::i18n::tr("Lagre i nøkkelringen")))
                        .clicked()
                    {
                        assistant.key_source = None;
                        assistant.key_message = match assistant_api::save_key(&assistant.key_input) {
                            Ok(()) => crate::i18n::tr("Nøkkelen er lagret i systemets nøkkelring.").into(),
                            Err(e) => e,
                        };
                        assistant.key_input.clear();
                    }
                });
                ui.weak(crate::i18n::tr("Nøkkelen lagres bare i systemets nøkkelring, aldri i prosjektet."));
            }
        }
        if !assistant.key_message.is_empty() {
            ui.weak(&assistant.key_message);
        }
    }
}

/// A proposal with its diff and the Apply and Reject buttons: `Some(true)` when Apply was
/// clicked, `Some(false)` for Reject.
fn proposal_ui(ui: &mut egui::Ui, index: usize, proposal: &Proposal) -> Option<bool> {
    let mut choice = None;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.strong(crate::i18n::format("Forslag til endring i {}", &[&proposal.label]));
        if !proposal.summary.is_empty() {
            ui.label(&proposal.summary);
        }
        let diff = line_diff(&proposal.base, &proposal.new_source);
        let added = diff.iter().filter(|(k, _)| *k == '+').count();
        let removed = diff.iter().filter(|(k, _)| *k == '-').count();
        ui.weak(crate::i18n::format("{} linjer lagt til, {} fjernet", &[&added.to_string(), &removed.to_string()]));
        egui::CollapsingHeader::new(crate::i18n::tr("Vis endringen"))
            .id_salt(("assistant-diff", index))
            .default_open(added + removed <= 40)
            .show(ui, |ui| diff_ui(ui, (index, 0), &proposal.base, &proposal.new_source));
        match proposal.state {
            ProposalState::Open => {
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Bruk endringen")).clicked() {
                        choice = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Avvis")).clicked() {
                        choice = Some(false);
                    }
                });
            }
            ProposalState::Applied => {
                ui.weak(crate::i18n::tr("Satt inn i editoren. Angre (Ctrl+Z) fjerner den. Husk å lagre."));
            }
            _ => {
                ui.weak(crate::i18n::tr("Avvist."));
            }
        }
    });
    choice
}

/// The lines that differ, with a little around them.
fn diff_ui(ui: &mut egui::Ui, id: (usize, usize), before: &str, after: &str) {
    let diff = line_diff(before, after);
    egui::ScrollArea::vertical().id_salt(("assistant-diff-scroll", id)).max_height(260.0).show(ui, |ui| {
        // Unchanged lines only next to a change.
        let near = |i: usize| diff[i.saturating_sub(2)..(i + 3).min(diff.len())].iter().any(|(k, _)| *k != ' ');
        let mut skipped = false;
        for (i, (kind, line)) in diff.iter().enumerate() {
            if *kind == ' ' && !near(i) {
                if !skipped {
                    ui.weak("…");
                    skipped = true;
                }
                continue;
            }
            skipped = false;
            let text = egui::RichText::new(format!("{kind} {line}")).monospace();
            match kind {
                '+' => ui.colored_label(crate::theme::success(), text),
                '-' => ui.colored_label(crate::theme::warning(), text),
                _ => ui.label(text),
            };
        }
    });
}

/// How long the assistant waits for a trial build.
const BUILD_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(300);

/// What the assistant is told about a trial build.
fn build_report(result: Result<crate::build::Artifact, String>, target: Option<&str>) -> String {
    let target = target.map(|t| format!(" for {t}")).unwrap_or_default();
    match result {
        Ok(artifact) => {
            let mut text = format!(
                "Trial build succeeded{target}: {} variable(s) in the symbol table. Nothing was \
                 uploaded, and the user's own last build is unchanged.\n",
                artifact.variables.len()
            );
            let warnings: Vec<&str> = artifact
                .log
                .lines()
                .filter(|line| line.to_ascii_lowercase().contains("warning"))
                .take(20)
                .collect();
            if !warnings.is_empty() {
                text.push_str("Warnings from the compiler:\n");
                for line in warnings {
                    text.push_str(line.trim());
                    text.push('\n');
                }
            }
            text
        }
        Err(error) => format!("Trial build failed{target}. The compiler said:\n{error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_diff_marks_only_the_changed_lines() {
        let old = "A\nB\nC\nD\n";
        let new = "A\nB2\nC\nD\nE\n";
        let diff = line_diff(old, new);
        assert_eq!(
            diff,
            vec![(' ', "A"), ('+', "B2"), ('-', "B"), (' ', "C"), (' ', "D"), ('+', "E")]
        );
        assert!(line_diff("X", "X").iter().all(|(k, _)| *k == ' '));
    }

    #[test]
    fn the_tools_combine_help_and_project_and_respect_the_switch() {
        let mut assistant = Assistant::default();
        let names: Vec<String> = assistant.tools().into_iter().map(|t| t.0).collect();
        assert!(names.contains(&"read_help_page".to_string()));
        assert!(names.contains(&"write_diagram".to_string()) && names.contains(&"get_watch_values".to_string()));
        assert!(!names.contains(&"propose_st_change".to_string()) && !names.contains(&"new_project".to_string()));
        assert_eq!(names.len(), names.iter().collect::<std::collections::BTreeSet<_>>().len());
        assert!(assistant.system().contains("SFC, FBD and Ladder are diagrams"));
        assistant.service = Service::Ollama;
        let names: Vec<String> = assistant.tools().into_iter().map(|t| t.0).collect();
        assert!(names.contains(&"propose_st_change".to_string()) && !names.contains(&"write_diagram".to_string()));
        assistant.read_project = false;
        let names: Vec<String> = assistant.tools().into_iter().map(|t| t.0).collect();
        assert!(!names.contains(&"read_source".to_string()));
        assert!(system_prompt("nb").contains("`nb`"));
    }

    #[test]
    fn main_comes_with_the_globals_of_the_gvls() {
        assert_eq!(
            global_declarations(
                "{attribute 'qualified_only'}\nVAR_GLOBAL CONSTANT\n    R1_S1_DI1 AT %IX168.0 : BOOL; (* slot 1 *)\n    \
                 Limit : INT := 5; // max\nEND_VAR\nVAR_GLOBAL RETAIN Count : DINT; END_VAR\nVAR Local : BOOL; END_VAR"
            ),
            ["R1_S1_DI1 AT %IX168.0 : BOOL", "Limit : INT := 5", "Count : DINT"]
        );
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nR1_S3_DO1 := R1_S1_DI1;\nEND_PROGRAM\n".into();
        let mut gvl = objects::Object::new(None, "IO_R1".into(), objects::Kind::Gvl, objects::Language::St, "BOOL");
        gvl.source = "VAR_GLOBAL\n    R1_S1_DI1 AT %IX168.0 : BOOL;\n    R1_S3_DO1 AT %QX96.0 : BOOL;\nEND_VAR\n".into();
        studio.objects.push(gvl);
        let overview = studio.assistant_tool(&ctx, "get_project_overview", &json!({})).unwrap();
        assert!(overview.contains("2 global variables usable in Main"), "{overview}");
        let source = studio.assistant_tool(&ctx, "read_source", &json!({"name": "Main"})).unwrap();
        // The globals come first, as written with their comments; then Main.
        assert!(source.contains("GVL IO_R1:\n  R1_S1_DI1 AT %IX168.0 : BOOL;\n  R1_S3_DO1 AT %QX96.0 : BOOL;\n"), "{source}");
        assert!(source.ends_with(&format!("Main:\n{}", studio.source)), "{source}");
        assert!(source.find("GVL IO_R1").unwrap() < source.find("PROGRAM Main").unwrap());
    }

    #[test]
    fn find_symbol_tells_a_coupler_input_from_a_k_bus_input() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    S9_AI1 AT %IW8 : INT; (* slot 9 750-464 AI1 *)\n    Co2 : REAL;\nEND_VAR\nCo2 := INT_TO_REAL(R1_S9_AI1);\nEND_PROGRAM\n".into();
        let mut gvl = objects::Object::new(None, "IO_R1".into(), objects::Kind::Gvl, objects::Language::St, "BOOL");
        gvl.source = "VAR_GLOBAL\n    R1_S9_AI1 AT %IW502 : INT; (* slot 9 750-466 AI1 *)\nEND_VAR\n".into();
        studio.objects.push(gvl);
        let found = studio.assistant_tool(&ctx, "find_symbol", &json!({"name": "r1_s9_ai1"})).unwrap();
        assert!(found.starts_with("Declared:\n  IO_R1:2: R1_S9_AI1 AT %IW502 : INT; (* slot 9 750-466 AI1 *)"), "{found}");
        assert!(found.contains("Used (1):\n  Main:6: Co2 := INT_TO_REAL(R1_S9_AI1);"), "{found}");
        assert!(!found.contains("S9_AI1 AT %IW8"), "the K-bus input is another signal: {found}");
        let near = studio.assistant_tool(&ctx, "find_symbol", &json!({"name": "S9_AI"})).unwrap();
        assert!(near.contains("does not occur") && near.contains("R1_S9_AI1") && near.contains("S9_AI1"), "{near}");
        assert!(studio.assistant_tool(&ctx, "find_symbol", &json!({"name": "a b"})).is_err());
        assert!(declares("  A, Name AT %IX0.0 : BOOL;", "name") && !declares("Name := 5;", "Name"));
        assert_eq!(global_lines("VAR_GLOBAL\n  (* x : y *)\n  A : INT; // a\nEND_VAR\nVAR\n  B : INT;\nEND_VAR"), ["A : INT; // a"]);
    }

    #[test]
    fn tools_read_the_project_and_a_proposal_is_applied_through_the_editor() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\nEND_VAR\nEND_PROGRAM\n".into();
        let overview = studio.assistant_tool(&ctx, "get_project_overview", &json!({})).unwrap();
        assert!(overview.contains("Objects: Main (PROGRAM, ST)"), "{overview}");
        let source = studio.assistant_tool(&ctx, "read_source", &json!({"name": "main"})).unwrap();
        assert_eq!(source, studio.source);
        let help = studio.assistant_tool(&ctx, "read_help_page", &json!({"id": "TON"})).unwrap();
        assert!(help.starts_with("# TON"), "{help}");
        let watch = studio.assistant_tool(&ctx, "get_watch_values", &json!({})).unwrap();
        assert!(watch.starts_with("Not connected"), "{watch}");
        assert!(studio.assistant_tool(&ctx, "read_source", &json!({"name": "Nope"})).is_err());
        assert!(studio
            .assistant_tool(&ctx, "read_source", &json!({"__invalid_json": "{"}))
            .unwrap_err()
            .starts_with("INVALID_JSON"));

        let new_source = "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := TRUE;\nEND_PROGRAM\n";
        let reply = studio
            .assistant_tool(&ctx, "propose_st_change", &json!({"name": "Main", "new_source": new_source, "summary": "Lamp on"}))
            .unwrap();
        assert!(reply.contains("not applied yet"));
        // Nothing changes until the user applies it.
        assert!(!studio.source.contains("Lamp"));
        studio.apply_proposal(0);
        assert!(studio.assistant.proposals[0].state == ProposalState::Applied);
        assert_eq!(studio.assistant.notes.len(), 1);
        // The editor applies the pending edit (one undo step) the next time it is shown.
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                studio.editor.show(ui, &mut studio.source, studio.dialect);
            });
        });
        assert_eq!(studio.source, new_source);

        studio.assistant.read_project = false;
        assert!(studio.assistant_tool(&ctx, "get_messages", &json!({})).is_err());
    }

    fn sse(events: &[Value]) -> String {
        events
            .iter()
            .map(|e| format!("event: {}\ndata: {e}\n\n", e["type"].as_str().unwrap()))
            .collect()
    }

    /// A local HTTP server that answers each request with the next event stream and returns
    /// the requests it received (headers and body).
    fn mock_server(replies: Vec<String>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/messages", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut data = Vec::new();
                let mut buffer = [0u8; 8192];
                loop {
                    let n = stream.read(&mut buffer).unwrap();
                    data.extend_from_slice(&buffer[..n]);
                    let text = String::from_utf8_lossy(&data).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text[..end]
                            .lines()
                            .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap()))
                            .unwrap_or(0);
                        if data.len() >= end + 4 + length {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                requests.push(String::from_utf8_lossy(&data).to_string());
                let head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n";
                stream.write_all(head.as_bytes()).unwrap();
                stream.write_all(reply.as_bytes()).unwrap();
            }
            requests
        });
        (url, handle)
    }

    #[test]
    fn a_question_runs_the_tool_loop_against_the_api_and_shows_the_answer() {
        let first = sse(&[
            json!({"type":"message_start","message":{"id":"m1","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_source","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"name\":\"Main\"}"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
            json!({"type":"message_stop"}),
        ]);
        let second = sse(&[
            json!({"type":"message_start","message":{"id":"m2","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Main er tom."}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
            json!({"type":"message_stop"}),
        ]);
        let (url, server) = mock_server(vec![first, second]);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio.assistant.endpoint = url;
        studio.assistant.test_key = Some("test-key".into());
        studio.assistant.input = "Hva gjør Main?".into();
        studio.assistant.send(&ctx);
        let start = std::time::Instant::now();
        while studio.assistant.busy() && start.elapsed() < std::time::Duration::from_secs(20) {
            studio.assistant_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!studio.assistant.busy());
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("x-api-key: test-key"), "{}", requests[0]);
        assert!(requests[0].contains("anthropic-version: 2026-10-21"));
        assert!(requests[0].contains("anthropic-beta: server-side-fallback-2026-07-01"));
        let body: Value = serde_json::from_str(&requests[1][requests[1].find("\r\n\r\n").unwrap() + 4..]).unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["content"][0]["type"], "tool_use");
        assert_eq!(messages[2]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(messages[2]["content"][0]["content"], "PROGRAM Main\nEND_PROGRAM\n");
        assert_eq!(messages[2]["content"][0]["is_error"], false);
        let lines: Vec<String> = studio
            .assistant
            .entries
            .iter()
            .map(|e| match e {
                Entry::User(t) => format!("user:{t}"),
                Entry::Assistant(t) => format!("assistant:{t}"),
                Entry::Tool(t) => format!("tool:{t}"),
                Entry::Proposal(_) => "proposal".into(),
                Entry::Error(t) => format!("error:{t}"),
            })
            .collect();
        let tool = format!("tool:{}", Studio::tool_line("read_source", &json!({"name": "Main"})));
        assert_eq!(lines, ["user:Hva gjør Main?".to_string(), tool, "assistant:Main er tom.".to_string()]);
        // The conversation ends with the assistant's answer.
        assert_eq!(studio.assistant.messages.last().unwrap()["role"], "assistant");
    }

    #[test]
    fn the_check_bundle_holds_the_candidate_and_leaves_the_project_unchanged() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    X : FB_Helper;\nEND_VAR\nX();\nEND_PROGRAM\n".into();
        let mut helper = objects::Object::new(
            None,
            "FB_Helper".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        );
        helper.source = "FUNCTION_BLOCK FB_Helper\nVAR\nEND_VAR\nEND_FUNCTION_BLOCK\n".into();
        studio.objects.push(helper);
        let before = (studio.source.clone(), studio.objects[0].source.clone());

        let candidate = "FUNCTION_BLOCK FB_Helper\nVAR\n    Count : INT;\nEND_VAR\nCount := Count + 1;\nEND_FUNCTION_BLOCK\n";
        let (bundle, local) = studio
            .assistant_check_bundle(&json!({"name": "fb_helper", "new_source": candidate}))
            .unwrap();
        assert!(bundle.contains("Count := Count + 1;"), "{bundle}");
        assert!(bundle.contains("X();"), "the entry program is analyzed with it: {bundle}");
        assert_eq!(local, "Local structure check: no problems.\n");
        assert_eq!((studio.source.clone(), studio.objects[0].source.clone()), before);

        let broken = "PROGRAM Main\nIF X THEN\nEND_PROGRAM\n";
        let (bundle, local) = studio
            .assistant_check_bundle(&json!({"name": "Main", "new_source": broken}))
            .unwrap();
        assert!(bundle.contains("IF X THEN"));
        assert!(local.starts_with("error · Main line"), "{local}");
        assert_eq!(studio.source, before.0);
        assert!(studio
            .assistant_check_bundle(&json!({"name": "Nope", "new_source": "x"}))
            .is_err());
    }

    #[test]
    fn check_st_waits_for_the_check_and_sends_its_findings_back() {
        let first = sse(&[
            json!({"type":"message_start","message":{"id":"m1","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_c","name":"check_st","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"name\":\"Main\",\"new_source\":\"PROGRAM Main\\nIF X THEN\\nEND_PROGRAM\\n\"}"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        ]);
        let second = sse(&[
            json!({"type":"message_start","message":{"id":"m2","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"END_IF mangler."}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        ]);
        let (url, server) = mock_server(vec![first, second]);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio.assistant.endpoint = url;
        studio.assistant.test_key = Some("k".into());
        studio.assistant.input = "Sjekk dette".into();
        studio.assistant.send(&ctx);
        let start = std::time::Instant::now();
        while studio.assistant.busy() && start.elapsed() < std::time::Duration::from_secs(60) {
            studio.assistant_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(!studio.assistant.busy());
        let requests = server.join().unwrap();
        let body: Value = serde_json::from_str(&requests[1][requests[1].find("\r\n\r\n").unwrap() + 4..]).unwrap();
        let result = &body["messages"][2]["content"][0];
        assert_eq!(result["tool_use_id"], "toolu_c");
        let text = result["content"].as_str().unwrap();
        assert!(text.starts_with("error · Main line"), "{text}");
        assert!(text.contains("Check ST"), "{text}");
        // The project is unchanged; only a proposal would change it.
        assert_eq!(studio.source, "PROGRAM Main\nEND_PROGRAM\n");
    }

    #[test]
    fn a_trial_build_reports_success_warnings_and_errors() {
        let artifact = crate::build::Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: "unused.zip".into(),
            sha256: String::new(),
            md5: String::new(),
            variables: Vec::new(),
            log: "compiling\nMain.st:3: warning: unused variable X\ndone".into(),
            target: None,
            retained: None,
            services: Vec::new(),
        };
        let ok = build_report(Ok(artifact), Some("linux-arm"));
        assert!(ok.starts_with("Trial build succeeded for linux-arm"), "{ok}");
        assert!(ok.contains("unused variable X") && ok.contains("Nothing was uploaded"), "{ok}");
        let failed = build_report(Err("Main.st:4: error: END_IF expected".into()), None);
        assert!(failed.starts_with("Trial build failed.") && failed.contains("END_IF expected"), "{failed}");
    }

    #[test]
    fn build_st_without_a_runtime_package_says_so_and_changes_nothing() {
        let first = sse(&[
            json!({"type":"message_start","message":{"id":"m1","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"toolu_b","name":"build_st","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"name\":\"Main\",\"new_source\":\"PROGRAM Main\\nEND_PROGRAM\\n\"}"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        ]);
        let second = sse(&[
            json!({"type":"message_start","message":{"id":"m2","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Velg en runtime."}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        ]);
        let (url, server) = mock_server(vec![first, second]);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    A : BOOL;\nEND_VAR\nEND_PROGRAM\n".into();
        studio.assistant.endpoint = url;
        studio.assistant.test_key = Some("k".into());
        studio.assistant.input = "Bygg dette".into();
        studio.assistant.send(&ctx);
        let start = std::time::Instant::now();
        while studio.assistant.busy() && start.elapsed() < std::time::Duration::from_secs(60) {
            studio.assistant_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let requests = server.join().unwrap();
        let body: Value = serde_json::from_str(&requests[1][requests[1].find("\r\n\r\n").unwrap() + 4..]).unwrap();
        let result = &body["messages"][2]["content"][0];
        assert_eq!(result["tool_use_id"], "toolu_b");
        assert_eq!(result["is_error"], true);
        assert!(result["content"].as_str().unwrap().contains("PLC"), "{result}");
        assert_eq!(studio.source, "PROGRAM Main\nVAR\n    A : BOOL;\nEND_VAR\nEND_PROGRAM\n");
        let tools = project_tools();
        assert!(tools.iter().any(|(name, _, _)| name == "build_st"));
    }

    #[test]
    fn a_finished_trial_build_is_sent_back_as_the_tool_result() {
        let reply = sse(&[
            json!({"type":"message_start","message":{"id":"m2","role":"assistant","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Bygget gikk."}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"end_turn"}}),
        ]);
        let (url, server) = mock_server(vec![reply]);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.assistant.endpoint = url;
        studio.assistant.test_key = Some("k".into());
        studio.assistant.messages.push(json!({"role": "user", "content": "Bygg"}));
        studio.assistant.messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t", "name": "build_st", "input": {}}]}));
        let (sender, receiver) = mpsc::channel();
        studio.assistant.pending = Some(Pending {
            results: Vec::new(),
            calls: [json!({"type": "tool_use", "id": "t", "name": "build_st", "input": {}})].into(),
            wait: Wait::Build(receiver),
            steps: 1,
            started: std::time::Instant::now(),
        });
        studio.assistant_poll(&ctx);
        assert!(studio.assistant.pending.is_some(), "waits for the build");
        sender.send("Trial build succeeded: 3 variable(s)".into()).unwrap();
        let start = std::time::Instant::now();
        while studio.assistant.busy() && start.elapsed() < std::time::Duration::from_secs(60) {
            studio.assistant_poll(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let requests = server.join().unwrap();
        let body: Value = serde_json::from_str(&requests[0][requests[0].find("\r\n\r\n").unwrap() + 4..]).unwrap();
        let result = &body["messages"][2]["content"][0];
        assert_eq!(result["content"], "Trial build succeeded: 3 variable(s)");
    }

    #[test]
    #[ignore = "requires installed semantic service and PROCERION_TEST_ROOT; run in isolation"]
    fn real_check_st_finds_an_undeclared_variable_in_a_candidate() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := TRUE;\nEND_PROGRAM\n".into();
        let check = |studio: &mut Studio, candidate: &str| {
            let (bundle, _) = studio
                .assistant_check_bundle(&json!({"name": "Main", "new_source": candidate}))
                .unwrap();
            let previous = std::env::current_dir().unwrap();
            std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
            let mut client = crate::semantic::Client::default();
            client.request(bundle, &egui::Context::default());
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while client.busy && std::time::Instant::now() < deadline {
                client.poll();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            std::env::set_current_dir(previous).unwrap();
            let report = client.result.take().unwrap().unwrap();
            report
                .diagnostics
                .into_iter()
                .filter(|f| f.severity == "error")
                .map(|f| f.location.message)
                .collect::<Vec<_>>()
        };
        let errors = check(&mut studio, "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := Missing;\nEND_PROGRAM\n");
        assert!(errors.iter().any(|e| e.to_uppercase().contains("MISSING")), "{errors:?}");
        let errors = check(&mut studio, "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := NOT Lamp;\nEND_PROGRAM\n");
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn the_conversation_is_kept_per_project_file_between_sessions() {
        let dir = std::env::temp_dir().join(format!("procerion-assistant-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let fresh = || Assistant {
            store_dir: dir.clone(),
            ..Assistant::default()
        };
        let a_path = Path::new("C:/Prosjekter/Anlegg A.procerion");
        let b_path = Path::new("C:/Prosjekter/Anlegg B.procerion");

        let mut first = fresh();
        first.sync_project(Some(a_path));
        first.messages.push(json!({"role": "user", "content": "Hei"}));
        first.messages.push(json!({"role": "assistant", "content": [{"type": "text", "text": "Hei!"}]}));
        first.entries.push(Entry::User("Hei".into()));
        first.entries.push(Entry::Assistant("Hei!".into()));
        first.dirty = true;
        first.sync_project(Some(a_path));
        assert!(!first.dirty && first.save_error.is_empty(), "{}", first.save_error);
        let stored = std::fs::read_to_string(first.store_path(a_path)).unwrap();
        assert!(!stored.contains("api-key") && !stored.contains("x-api-key"));

        // A new session of the same project goes on with it.
        let mut second = fresh();
        second.sync_project(Some(a_path));
        assert_eq!(second.messages.len(), 2);
        assert_eq!(second.entries.len(), 2);
        assert!(second.resumed);

        // Save as: the conversation follows the new file name.
        second.sync_project(Some(b_path));
        assert_eq!(second.messages.len(), 2);
        assert!(second.store_path(b_path).is_file());

        // Another project opened: its own (here empty) conversation.
        let c_path = Path::new("C:/Prosjekter/Anlegg C.procerion");
        second.project_opened();
        second.sync_project(Some(c_path));
        assert!(second.messages.is_empty() && second.entries.is_empty() && !second.resumed);

        // An unsaved project keeps nothing on disk.
        second.project_opened();
        second.sync_project(None);
        assert!(second.messages.is_empty());

        // New conversation removes the stored one.
        let mut third = fresh();
        third.sync_project(Some(a_path));
        assert!(!third.messages.is_empty());
        third.new_conversation();
        assert!(!third.store_path(a_path).exists());

        // A damaged file is ignored.
        std::fs::write(third.store_path(b_path), "{ not json").unwrap();
        let mut fourth = fresh();
        fourth.sync_project(Some(b_path));
        assert!(fourth.messages.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ndjson(lines: &[Value]) -> String {
        lines.iter().map(|l| format!("{l}\n")).collect()
    }

    fn run_until_idle(studio: &mut Studio, ctx: &egui::Context, seconds: u64) {
        let start = std::time::Instant::now();
        while studio.assistant.busy() && start.elapsed() < std::time::Duration::from_secs(seconds) {
            studio.assistant_poll(ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn with_ollama_the_same_tool_loop_runs_against_api_chat() {
        let first = ndjson(&[
            json!({"message": {"role": "assistant", "content": "", "tool_calls": [{"id": "call_1", "function": {"index": 0, "name": "read_source", "arguments": {"name": "Main"}}}]}, "done": false}),
            json!({"message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "stop"}),
        ]);
        let second = ndjson(&[
            json!({"message": {"role": "assistant", "content": "Main er tom."}, "done": false}),
            json!({"message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "stop"}),
        ]);
        let (url, server) = mock_server(vec![first, second]);
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio.assistant.service = Service::Ollama;
        studio.assistant.ollama_url = url.trim_end_matches("/v1/messages").to_string();
        studio.assistant.ollama_model = "qwen3:14b".into();
        studio.assistant.input = "Hva gjør Main?".into();
        studio.assistant.send(&ctx);
        run_until_idle(&mut studio, &ctx, 20);
        assert!(!studio.assistant.busy());
        let requests = server.join().unwrap();
        assert!(requests[0].starts_with("POST /api/chat "), "{}", requests[0]);
        assert!(!requests[0].to_ascii_lowercase().contains("x-api-key"));
        let body: Value = serde_json::from_str(&requests[1][requests[1].find("\r\n\r\n").unwrap() + 4..]).unwrap();
        let messages = body["messages"].as_array().unwrap();
        assert_eq!(body["model"], "qwen3:14b");
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[3], json!({"role": "tool", "tool_name": "read_source", "content": "PROGRAM Main\nEND_PROGRAM\n"}));
        assert!(matches!(studio.assistant.entries.last(), Some(Entry::Assistant(t)) if t == "Main er tom."));
        assert_eq!(studio.assistant.model_label(), "Ollama · qwen3:14b");
    }

    #[test]
    fn ollama_needs_a_chosen_model() {
        let ctx = egui::Context::default();
        let mut assistant = Assistant {
            service: Service::Ollama,
            ..Assistant::default()
        };
        assistant.input = "Hei".into();
        assistant.send(&ctx);
        assert!(!assistant.busy());
        assert!(assistant.settings);
        assert!(matches!(assistant.entries.last(), Some(Entry::Error(_))));
    }

    #[test]
    fn the_settings_are_stored_without_a_key() {
        let dir = std::env::temp_dir().join(format!("procerion-assistant-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut first = Assistant {
            store_dir: dir.clone(),
            ..Assistant::default()
        };
        first.service = Service::Ollama;
        first.ollama_model = "qwen3:30b".into();
        first.read_project = false;
        first.save_settings();
        let text = std::fs::read_to_string(dir.join("settings.json")).unwrap();
        assert!(!text.to_lowercase().contains("key"), "{text}");
        let mut second = Assistant {
            store_dir: dir.clone(),
            ..Assistant::default()
        };
        second.load_settings();
        assert!(second.service == Service::Ollama);
        assert_eq!(second.ollama_model, "qwen3:30b");
        assert!(!second.read_project);
        assert_eq!(second.ollama_url, assistant_api::OLLAMA_DEFAULT);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    #[ignore = "requires a running Ollama with PROCERION_OLLAMA_MODEL (a model with tools)"]
    fn real_ollama_reads_main_with_a_tool_and_answers() {
        let model = std::env::var("PROCERION_OLLAMA_MODEL").unwrap();
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := TRUE;\nEND_PROGRAM\n".into();
        studio.assistant.service = Service::Ollama;
        studio.assistant.ollama_model = model;
        studio.assistant.input =
            "Use read_source to read Main, then tell me in one sentence which variable it sets.".into();
        studio.assistant.send(&ctx);
        run_until_idle(&mut studio, &ctx, 600);
        let lines: Vec<String> = studio
            .assistant
            .entries
            .iter()
            .map(|e| match e {
                Entry::User(t) => format!("user: {t}"),
                Entry::Assistant(t) => format!("assistant: {t}"),
                Entry::Tool(t) => format!("tool: {t}"),
                Entry::Proposal(_) => "proposal".into(),
                Entry::Error(t) => format!("error: {t}"),
            })
            .collect();
        println!("{}", lines.join("\n"));
        assert!(lines.iter().any(|l| l.starts_with("tool: ")), "{lines:?}");
        assert!(
            matches!(studio.assistant.entries.last(), Some(Entry::Assistant(t)) if t.to_uppercase().contains("LAMP")),
            "{lines:?}"
        );
    }

    #[test]
    #[ignore = "requires a running Ollama with PROCERION_OLLAMA_MODEL (a model with tools)"]
    fn real_ollama_knows_the_globals_of_a_gvl() {
        let model = std::env::var("PROCERION_OLLAMA_MODEL").unwrap();
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nR1_S3_DO1 := R1_S1_DI1;\nEND_PROGRAM\n".into();
        let mut gvl = objects::Object::new(None, "IO_R1".into(), objects::Kind::Gvl, objects::Language::St, "BOOL");
        gvl.source = "VAR_GLOBAL\n    R1_S1_DI1 AT %IX1032.0 : BOOL; (* slot 1 DI1 *)\n    \
                      R1_S3_DO1 AT %QX1024.0 : BOOL; (* slot 3 DO1 *)\nEND_VAR\n"
            .into();
        studio.objects.push(gvl);
        studio.assistant.service = Service::Ollama;
        studio.assistant.ollama_model = model;
        studio.assistant.input = "Which I/O address does the input that Main reads have?".into();
        studio.assistant.send(&ctx);
        run_until_idle(&mut studio, &ctx, 600);
        for entry in &studio.assistant.entries {
            if let Entry::Tool(t) = entry {
                println!("tool: {t}");
            }
        }
        let last = match studio.assistant.entries.last() {
            Some(Entry::Assistant(t)) => t.clone(),
            other => panic!("{:?}", other.map(|_| "not an answer")),
        };
        println!("{last}");
        assert!(last.contains("1032"), "{last}");
    }

    #[test]
    #[ignore = "requires a running Ollama with PROCERION_OLLAMA_MODEL (a model with tools)"]
    fn real_ollama_uses_the_coupler_input_the_user_names() {
        // The user's case: Main maps the controller's own K-bus (S9_AI1), a GVL maps the
        // coupler (R1_S9_AI1); the user asks for R1_S9_AI1 and must get it, not S9_AI1.
        let model = std::env::var("PROCERION_OLLAMA_MODEL").unwrap();
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        let mut main = String::from("PROGRAM Main\nVAR\n");
        for slot in 1..=12 {
            main.push_str(&format!("    S{slot}_AI1 AT %IW{} : INT; (* slot {slot} 750-464 AI1 *)\n", slot * 2));
        }
        main.push_str("    TEMP_REAL : REAL;\nEND_VAR\nTEMP_REAL := INT_TO_REAL(S9_AI1) / 10.0;\nEND_PROGRAM\n");
        studio.source = main;
        let mut gvl = objects::Object::new(None, "IO_R1".into(), objects::Kind::Gvl, objects::Language::St, "BOOL");
        gvl.source = "VAR_GLOBAL\n    R1_S8_AI1 AT %IW500 : INT; (* slot 8 750-466 AI1 *)\n    \
                      R1_S9_AI1 AT %IW502 : INT; (* slot 9 750-466 AI1 *)\nEND_VAR\n"
            .into();
        studio.objects.push(gvl);
        studio.assistant.service = Service::Ollama;
        studio.assistant.ollama_model = model;
        studio.assistant.input = "Jeg har en CO2-sensor på R1_S9_AI1. Legg inn CO2-nivået som en egen REAL-variabel i Main som heter CO2_SOVEROM.".into();
        studio.assistant.send(&ctx);
        // A local model on a CPU takes its time over several tool calls.
        run_until_idle(&mut studio, &ctx, 1800);
        for entry in &studio.assistant.entries {
            if let Entry::Tool(t) = entry {
                println!("tool: {t}");
            }
        }
        let proposed: Vec<String> = studio.assistant.proposals.iter().map(|p| p.new_source.clone()).collect();
        let last = studio.assistant.entries.iter().rev().find_map(|e| match e {
            Entry::Assistant(t) => Some(t.clone()),
            _ => None,
        }).unwrap_or_default();
        println!("{last}\n--- proposals: {proposed:?}");
        let text = format!("{last}\n{}", proposed.join("\n"));
        assert!(text.contains("R1_S9_AI1"), "{text}");
        assert!(!text.contains("CO2_SOVEROM := INT_TO_REAL(S9_AI1)") && !text.contains("CO2_SOVEROM := S9_AI1"), "took the K-bus input: {text}");
    }

    #[test]
    fn stopping_a_waiting_check_answers_the_tool_call() {
        let mut assistant = Assistant::default();
        assistant.messages.push(json!({"role": "assistant", "content": [{"type": "tool_use", "id": "t", "name": "check_st", "input": {}}]}));
        assistant.pending = Some(Pending {
            results: Vec::new(),
            calls: [json!({"type": "tool_use", "id": "t", "name": "check_st", "input": {}})].into(),
            wait: Wait::Check(String::new()),
            steps: 1,
            started: std::time::Instant::now(),
        });
        assistant.stop();
        assert!(!assistant.busy());
        let last = assistant.messages.last().unwrap();
        assert_eq!(last["content"][0]["tool_use_id"], "t");
        assert_eq!(last["content"][0]["is_error"], true);
    }

    #[test]
    fn thinking_is_left_out_once_when_the_tools_or_the_system_text_are_others() {
        let mut assistant = Assistant::default();
        let turn = |text: &str| json!({"role": "assistant", "content": [{"type": "thinking", "thinking": "", "signature": "s"}, {"type": "text", "text": text}]});
        assistant.messages = vec![json!({"role": "user", "content": "a"}), turn("b")];
        assistant.follow_prefix("system", &[]);
        assert_eq!(assistant.messages[1]["content"], json!([{"type": "text", "text": "b"}]));
        assistant.messages.push(turn("c"));
        assistant.follow_prefix("system", &[]);
        assert_eq!(assistant.messages[2], turn("c"), "the same tools: nothing sent before is changed");
        assistant.follow_prefix("system", &[("t".into(), String::new(), json!({}))]);
        assert_eq!(assistant.messages[2]["content"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_stale_proposal_is_not_applied() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nEND_PROGRAM\n".into();
        studio
            .assistant_tool(&ctx, "propose_st_change", &json!({"name": "Main", "new_source": "PROGRAM Main\n(* x *)\nEND_PROGRAM\n", "summary": ""}))
            .unwrap();
        studio.source.push_str("(* edited meanwhile *)\n");
        studio.apply_proposal(0);
        assert!(studio.assistant.proposals[0].state == ProposalState::Open);
        assert!(studio.assistant.notes.is_empty());
    }
}
