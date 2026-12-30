//! Model Context Protocol server for Procerion Logic Studio.
//!
//! The Studio help, so an assistant explains with the same text and examples as the help window
//! in Studio (`procerion-help`), and with `--project <file>` the saved project, read as it is on
//! disk (`project`). Everything is read-only: no network, no writes, no credentials. Later parts
//! (checks, Watch) follow the ROADMAP and keep the same rule: the assistant never changes anything
//! on its own.
//!
//! Studio's own server (`procerion-cli mcp`) is this one with more [`Tools`]: those can change the
//! project it is started with.
//!
//! Tools: `search_help`, `read_help_page`, `get_example`, `list_help_topics`, `list_templates`,
//! `read_template` (the project templates and example programs, `learning`), and with a project
//! `project_overview`, `read_object`, `list_io`, `find_symbol`.
//! Resources: `procerion-help://<language>/<ID>` (Markdown) and
//! `procerion-help://examples/<NAME>` (Structured Text).
use serde_json::{json, Value};

mod learning;
pub mod project;

pub const USAGE: &str = "procerion-mcp: Model Context Protocol server for Procerion Logic Studio.

Speaks MCP (JSON-RPC 2.0, one message per line) on stdin/stdout. Read-only: it offers the
Studio help pages and examples in English, Norwegian, German and French, and with a project
file its objects, sources, I/O and symbols as last saved.

Options:
  --project <file>   a Procerion project file (.procerion) to read; read again on every call

Example client configuration:
  { \"mcpServers\": { \"procerion\": { \"command\": \"procerion-mcp\",
      \"args\": [\"--project\", \"C:\\\\Projects\\\\Plant.procerion\"] } } }";

/// Newest first; the client's version is used when it is one of these.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const SCHEME: &str = "procerion-help://";

/// Tools that come in addition to the help.
pub trait Tools {
    /// What the tools are for, after the server's own instructions.
    fn instructions(&self) -> String;
    /// The tools as `tools/list` gives them.
    fn list(&self) -> Vec<Value>;
    /// Runs tool `name`: `None` when there is no such tool, else the text or an error text.
    fn call(&mut self, name: &str, arguments: &Value) -> Option<Result<String, String>>;
}

#[derive(Default)]
pub struct Server {
    protocol: Option<String>,
    project: Option<project::Project>,
    more: Option<Box<dyn Tools>>,
}

/// A JSON-RPC error reply.
pub fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

impl Server {
    /// A server that also reads the project file at `path`.
    pub fn with_project(path: impl Into<std::path::PathBuf>) -> Self {
        Self { project: Some(project::Project::new(path)), ..Self::default() }
    }

    /// The help with `more` tools.
    pub fn with_tools(more: Box<dyn Tools>) -> Self {
        Self { more: Some(more), ..Self::default() }
    }

    /// Handles one line of input: a message or a batch. Notifications get no reply.
    pub fn handle_text(&mut self, text: &str) -> Option<Value> {
        match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(batch)) if !batch.is_empty() => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => self.handle(&message),
            Err(_) => Some(error_reply(Value::Null, -32700, "Parse error")),
        }
    }

    /// Handles one message.
    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response from the client (this server sends no requests) or garbage.
            return message
                .get("id")
                .filter(|_| message.get("result").is_none() && message.get("error").is_none())
                .map(|id| error_reply(id.clone(), -32600, "Invalid request"));
        };
        let id = message.get("id")?.clone();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": self.tools()})),
            "tools/call" => self.call(&params),
            "resources/list" => Ok(json!({"resources": resources()})),
            "resources/templates/list" => Ok(json!({"resourceTemplates": [{
                "uriTemplate": format!("{SCHEME}{{language}}/{{id}}"),
                "name": "help-page",
                "title": "Procerion help page",
                "description": "A help page by id (for example TIMERS) in en, nb, de or fr.",
                "mimeType": "text/markdown"
            }]})),
            "resources/read" => read_resource(&params),
            "prompts/list" => Ok(json!({"prompts": []})),
            _ => Err((-32601, format!("Method not found: {method}"))),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, text)) => error_reply(id, code, &text),
        })
    }

    fn initialize(&mut self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let version = PROTOCOL_VERSIONS
            .iter()
            .find(|v| Some(**v) == asked)
            .unwrap_or(&PROTOCOL_VERSIONS[0]);
        self.protocol = Some(version.to_string());
        json!({
            "protocolVersion": version,
            "capabilities": {"tools": {}, "resources": {}},
            "serverInfo": {
                "name": "procerion-mcp",
                "title": "Procerion Logic Studio",
                "version": env!("CARGO_PKG_VERSION")
            },
            "instructions": self.instructions()
        })
    }

    fn instructions(&self) -> String {
        let mut text = String::from(
            "Help for Procerion Logic Studio: IEC 61131-3 Structured Text (POUs, declarations, \
             statements), the standard functions and function blocks, and how to use Studio \
             (device view and I/O, KNX, HMI, Watch and force, Git). Use search_help or \
             list_help_topics, then read_help_page. The examples are complete programs that build \
             with Studio's compiler (STruC++); prefer them over guesses. Answer in the user's \
             language: pages exist in en, nb, de and fr. A beginner starts best from a project \n             template: list_templates, then read_template for its README and sources.",
        );
        if let Some(more) = &self.more {
            text += " ";
            text += &more.instructions();
            return text;
        }
        text += " Read-only.";
        if self.project.is_some() {
            text += " The user's project is available: start with project_overview, read objects \
                with read_object, see the I/O with list_io and where a variable is used with \
                find_symbol. It is the saved file; you cannot change it, so show changes for the \
                user to make in Studio.";
        }
        text
    }

    fn tools(&self) -> Value {
        let mut list = tools();
        if self.project.is_some() {
            if let (Some(list), Some(extra)) = (list.as_array_mut(), project::tools().as_array()) {
                list.extend(extra.iter().cloned());
            }
        }
        if let (Some(list), Some(more)) = (list.as_array_mut(), &self.more) {
            list.extend(more.list());
        }
        list
    }

    fn call(&mut self, params: &Value) -> Reply {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, "Missing tool name".to_string()))?;
        let empty = json!({});
        let arguments = params.get("arguments").unwrap_or(&empty);
        // The added tools first: their arguments have their own meaning.
        let output = self
            .more
            .as_mut()
            .and_then(|m| m.call(name, arguments))
            .or_else(|| call_help_tool(name, arguments))
            .or_else(|| self.project.as_ref().and_then(|p| p.call(name, arguments)))
            .ok_or_else(|| (-32602, format!("Unknown tool: {name}")))?;
        Ok(match output {
            Ok(text) => json!({"content": [{"type": "text", "text": text}]}),
            Err(text) => tool_error(&text),
        })
    }
}

fn language_schema() -> Value {
    json!({
        "type": "string",
        "enum": procerion_help::LANGUAGES,
        "description": "Language of the text: en (default), nb (Norwegian), de or fr."
    })
}

fn tools() -> Value {
    let read_only = json!({"readOnlyHint": true, "openWorldHint": false});
    json!([
        {
            "name": "search_help",
            "title": "Search the help",
            "description": "Find help pages whose title, keywords or text contain every word of \
                the query, best matches first. Returns id, title and a one-line summary.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Words to look for, for example \"timer\" or \"CASE\"."},
                    "language": language_schema()
                },
                "required": ["query"]
            },
            "annotations": read_only
        },
        {
            "name": "read_help_page",
            "title": "Read a help page",
            "description": "The whole help page as Markdown, with its examples as complete \
                Structured Text programs. Accepts a page id (TIMERS) or a keyword the page \
                explains (TON, FUNCTION_BLOCK, INT_TO_REAL).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "Page id or keyword."},
                    "language": language_schema()
                },
                "required": ["id"]
            },
            "annotations": read_only
        },
        {
            "name": "get_example",
            "title": "Get an example",
            "description": "One example: the complete program, the statements Studio inserts at \
                the cursor, the declarations they need and the values meant to be filled in.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Example name, for example TON or CASE."}
                },
                "required": ["name"]
            },
            "annotations": read_only
        },
        {
            "name": "list_help_topics",
            "title": "List the help topics",
            "description": "Every help page by category, with id and title, and the example names.",
            "inputSchema": {
                "type": "object",
                "properties": {"language": language_schema()}
            },
            "annotations": read_only
        }
    ])
    .as_array()
    .cloned()
    .map(|mut list| {
        list.extend(learning::tools());
        Value::Array(list)
    })
    .unwrap_or_default()
}

type Reply = Result<Value, (i64, String)>;

/// The help tools as (name, description, JSON schema of the input), for another assistant
/// front end such as the chat in Studio, which calls them with `call_help_tool`.
pub fn help_tools() -> Vec<(String, String, Value)> {
    tools()
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            (
                t["name"].as_str().unwrap_or_default().to_string(),
                t["description"].as_str().unwrap_or_default().to_string(),
                t["inputSchema"].clone(),
            )
        })
        .collect()
}

/// Runs help tool `name`: `None` when there is no such tool, else the text or an error text
/// for the assistant.
pub fn call_help_tool(name: &str, arguments: &Value) -> Option<Result<String, String>> {
    let text = |key: &str| arguments.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let language = match text("language") {
        "" => "en",
        l => match procerion_help::LANGUAGES.iter().find(|x| **x == l) {
            Some(l) => l,
            None => return Some(Err(format!("Unknown language {l}. Use en, nb, de or fr."))),
        },
    };
    Some(match name {
        "search_help" => search(text("query"), language),
        "read_help_page" => match lookup(text("id"), language) {
            Some(page) => Ok(render(&page)),
            None => Err(format!(
                "No help page for \"{}\". Try search_help or list_help_topics.",
                text("id")
            )),
        },
        "get_example" => example_text(text("name")),
        "list_help_topics" => Ok(topics(language)),
        other => return learning::call(other, arguments),
    })
}

fn tool_error(text: &str) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": true})
}

/// A page by id (any case) or by a keyword it explains.
fn lookup(word: &str, language: &str) -> Option<procerion_help::Page> {
    procerion_help::ids()
        .into_iter()
        .find(|id| id.eq_ignore_ascii_case(word))
        .and_then(|id| procerion_help::page(id, language))
        .or_else(|| procerion_help::find(word, language))
}

fn search(query: &str, language: &str) -> Result<String, String> {
    if query.is_empty() {
        return Err("Give a query, or use list_help_topics.".into());
    }
    let hits = procerion_help::search(query, language);
    if hits.is_empty() {
        return Ok(format!("No help page matches \"{query}\"."));
    }
    Ok(hits
        .iter()
        .take(20)
        .map(|p| format!("- {} · {}: {}", p.id, p.title, p.summary))
        .collect::<Vec<_>>()
        .join("\n"))
}

fn topics(language: &str) -> String {
    let mut out = String::new();
    let mut category = String::new();
    for page in procerion_help::pages(language) {
        if page.category != category {
            category = page.category.clone();
            out.push_str(&format!(
                "\n## {}\n",
                procerion_help::category_name(&category, language)
            ));
        }
        out.push_str(&format!("- {} · {}\n", page.id, page.title));
    }
    out.push_str("\n## Examples\n");
    out.push_str(&procerion_help::example_names().join(", "));
    out.trim_start().to_string()
}

/// Links as "title (page ID)", examples as complete programs.
fn render(page: &procerion_help::Page) -> String {
    let mut out = format!("# {}\n\n", page.title);
    if let Some(origin) = procerion_help::origin(page.id) {
        out.push_str(&format!("(From the extension {origin}.)\n\n"));
    }
    for line in page.body.lines() {
        if let Some(name) = line
            .trim()
            .strip_prefix("{{example ")
            .and_then(|n| n.strip_suffix("}}"))
        {
            if let Some(example) = procerion_help::example(name.trim()) {
                out.push_str(&format!(
                    "Example {} (a complete program):\n\n```iecst\n{}```\n",
                    example.name,
                    procerion_help::strip_markers(example.source)
                ));
            }
            continue;
        }
        let mut text = String::new();
        for span in procerion_help::spans(line) {
            match span {
                procerion_help::Span::Text(t) => text.push_str(&t),
                procerion_help::Span::Code(c) => text.push_str(&format!("`{c}`")),
                procerion_help::Span::Link(id, label) => {
                    let label = if label == id {
                        procerion_help::page(&id, page.language).map_or(id.clone(), |p| p.title)
                    } else {
                        label
                    };
                    text.push_str(&format!("{label} (page {id})"));
                }
            }
        }
        out.push_str(&text);
        out.push('\n');
    }
    out
}

fn example_text(name: &str) -> Result<String, String> {
    let example = procerion_help::example_names()
        .into_iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .and_then(procerion_help::example)
        .ok_or_else(|| format!("No example \"{name}\". list_help_topics lists them."))?;
    let mut out = format!(
        "Example {}: complete program (builds as it stands):\n\n```iecst\n{}```\n",
        example.name,
        procerion_help::strip_markers(example.source)
    );
    if example.source.contains("(* @insert *)") {
        out.push_str(&format!(
            "\nStatements Studio inserts at the cursor:\n\n```iecst\n{}\n```\n",
            example.code
        ));
    }
    if let Some(declarations) = &example.declarations {
        out.push_str(&format!(
            "\nDeclarations they need (added to the VAR block if missing):\n\n```iecst\n{declarations}\n```\n"
        ));
    }
    if !example.fields.is_empty() {
        out.push_str(&format!(
            "\nValues meant to be filled in: {}\n",
            example.fields.join(", ")
        ));
    }
    Ok(out)
}

fn resources() -> Value {
    let mut list: Vec<Value> = procerion_help::pages("en")
        .into_iter()
        .map(|p| {
            json!({
                "uri": format!("{SCHEME}en/{}", p.id),
                "name": p.id,
                "title": p.title,
                "description": p.summary,
                "mimeType": "text/markdown"
            })
        })
        .collect();
    list.extend(procerion_help::example_names().into_iter().map(|name| {
        json!({
            "uri": format!("{SCHEME}examples/{name}"),
            "name": format!("example-{name}"),
            "title": format!("Example {name}"),
            "mimeType": "text/plain"
        })
    }));
    Value::Array(list)
}

fn read_resource(params: &Value) -> Reply {
    let uri = params
        .get("uri")
        .and_then(Value::as_str)
        .ok_or((-32602, "Missing uri".to_string()))?;
    let not_found = || (-32002, format!("Resource not found: {uri}"));
    let rest = uri.strip_prefix(SCHEME).ok_or_else(not_found)?;
    let (first, name) = rest.split_once('/').ok_or_else(not_found)?;
    let (text, mime) = if first == "examples" {
        let example = procerion_help::example_names()
            .into_iter()
            .find(|n| *n == name)
            .and_then(procerion_help::example)
            .ok_or_else(not_found)?;
        (procerion_help::strip_markers(example.source), "text/plain")
    } else {
        let language = procerion_help::LANGUAGES
            .iter()
            .find(|l| **l == first)
            .ok_or_else(not_found)?;
        let id = procerion_help::ids()
            .into_iter()
            .find(|id| *id == name)
            .ok_or_else(not_found)?;
        let page = procerion_help::page(id, language).ok_or_else(not_found)?;
        (render(&page), "text/markdown")
    };
    Ok(json!({"contents": [{"uri": uri, "mimeType": mime, "text": text}]}))
}

/// Answers one message per line on standard input until it ends. A line over `max_line` bytes is
/// answered with an error and skipped.
pub fn serve(mut server: Server, max_line: usize) {
    use std::io::{BufRead, Read, Write};
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let stdout = std::io::stdout();
    let mut line = Vec::new();
    loop {
        line.clear();
        match input
            .by_ref()
            .take(max_line as u64 + 1)
            .read_until(b'\n', &mut line)
        {
            Ok(0) => break,
            Ok(_) => {}
            Err(error) => {
                eprintln!("{error}");
                break;
            }
        }
        let reply = if line.len() > max_line && !line.ends_with(b"\n") {
            // Skip the rest of the oversized line without keeping it.
            while let Ok(buffer) = input.fill_buf() {
                if buffer.is_empty() {
                    break;
                }
                match buffer.iter().position(|b| *b == b'\n') {
                    Some(end) => {
                        input.consume(end + 1);
                        break;
                    }
                    None => {
                        let length = buffer.len();
                        input.consume(length);
                    }
                }
            }
            Some(error_reply(
                Value::Null,
                -32600,
                "Message too large",
            ))
        } else {
            let text = String::from_utf8_lossy(&line);
            if text.trim().is_empty() {
                continue;
            }
            server.handle_text(&text)
        };
        if let Some(reply) = reply {
            let mut out = stdout.lock();
            if writeln!(out, "{reply}").and_then(|_| out.flush()).is_err() {
                break;
            }
        }
    }
}
