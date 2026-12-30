//! The Claude Messages API for the assistant panel: the request, the streamed reply (server-sent
//! events) and the API key. Raw HTTP, since there is no official Anthropic SDK for Rust.
//!
//! The API key comes from `ANTHROPIC_API_KEY` or the system keyring, never from a file or an
//! argument, and is never logged or shown: errors carry only the status and the API's message.
use serde_json::{json, Value};
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};

pub const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
pub const API_VERSION: &str = "2026-10-21";
/// Server-side refusal fallbacks (`fallbacks: "default"`).
pub const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
pub const KEY_VARIABLE: &str = "ANTHROPIC_API_KEY";
/// The models offered in the panel, as (id, label). The first is the default.
pub const MODELS: [(&str, &str); 5] = [
    ("claude-opus-5-6", "Claude Opus 5.6"),
    ("claude-sonnet-5-6", "Claude Sonnet 5.6"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ("claude-haiku-5-5", "Claude Haiku 5.5"),
];
const MAX_TOKENS: u32 = 64_000;
/// A reply larger than this is cut off with an error (a sane bound for one chat turn).
const MAX_REPLY_BYTES: usize = 8 * 1024 * 1024;

/// Where the key was found, for the settings line (never the key itself).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeySource {
    Environment,
    Keyring,
}

fn keyring_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("Procerion", "assistant|anthropic").map_err(|e| e.to_string())
}

/// The API key: the environment variable first, then the keyring.
pub fn api_key() -> Option<(String, KeySource)> {
    if let Some(key) = std::env::var(KEY_VARIABLE).ok().filter(|k| !k.trim().is_empty()) {
        return Some((key.trim().to_string(), KeySource::Environment));
    }
    keyring_entry()
        .ok()?
        .get_password()
        .ok()
        .filter(|k| !k.trim().is_empty())
        .map(|k| (k, KeySource::Keyring))
}

pub fn save_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("empty key".into());
    }
    keyring_entry()?.set_password(key).map_err(|e| e.to_string())
}

pub fn forget_key() -> Result<(), String> {
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// The request body. `tools` are (name, description, input schema).
pub fn request_body(model: &str, system: &str, tools: &[(String, String, Value)], messages: &[Value]) -> Value {
    let tools: Vec<Value> = tools
        .iter()
        .map(|(name, description, schema)| {
            json!({
                "name": name,
                "description": description,
                "input_schema": schema,
                // Large inputs (a whole ST source) stream as they are written; the panel
                // validates each input before running the tool.
                "eager_input_streaming": true
            })
        })
        .collect();
    json!({
        "model": model,
        "max_tokens": MAX_TOKENS,
        "stream": true,
        "system": [{"type": "text", "text": system}],
        "tools": tools,
        "messages": messages,
        "output_config": {"effort": "medium"},
        "fallbacks": "default",
        // Caches the system prompt, the tools and the conversation so far.
        "cache_control": {"type": "ephemeral"}
    })
}

/// What the worker reports to the panel.
#[derive(Debug)]
pub enum Event {
    /// Text as it arrives, for the live view.
    Text(String),
    /// The assistant is thinking or writing a tool call.
    Busy(String),
    /// The finished assistant message (`content`, `stop_reason` …) or an error text.
    Done(Result<Value, String>),
}

/// Builds one assistant message from the stream's events.
#[derive(Default)]
pub struct Accumulator {
    message: Value,
    blocks: Vec<Value>,
    /// The raw JSON of tool inputs and other streamed JSON, by block index.
    partial: Vec<String>,
    stop_reason: Option<String>,
    error: Option<String>,
}

impl Accumulator {
    /// Feeds one event; returns new text for the live view.
    pub fn feed(&mut self, event: &Value) -> Option<Event> {
        match event["type"].as_str()? {
            "message_start" => {
                self.message = event["message"].clone();
                None
            }
            "content_block_start" => {
                let index = event["index"].as_u64()? as usize;
                while self.blocks.len() <= index {
                    self.blocks.push(Value::Null);
                    self.partial.push(String::new());
                }
                let block = event["content_block"].clone();
                let busy = match block["type"].as_str() {
                    Some("thinking") | Some("redacted_thinking") => Some(Event::Busy("thinking".into())),
                    Some("tool_use") => Some(Event::Busy(format!(
                        "tool:{}",
                        block["name"].as_str().unwrap_or("")
                    ))),
                    _ => None,
                };
                self.blocks[index] = block;
                busy
            }
            "content_block_delta" => {
                let index = event["index"].as_u64()? as usize;
                let block = self.blocks.get_mut(index)?;
                let delta = &event["delta"];
                match delta["type"].as_str()? {
                    "text_delta" => {
                        let text = delta["text"].as_str()?;
                        append(block, "text", text);
                        Some(Event::Text(text.to_string()))
                    }
                    "thinking_delta" => {
                        append(block, "thinking", delta["thinking"].as_str()?);
                        None
                    }
                    "signature_delta" => {
                        block["signature"] = delta["signature"].clone();
                        None
                    }
                    "input_json_delta" => {
                        self.partial[index].push_str(delta["partial_json"].as_str()?);
                        None
                    }
                    "citations_delta" => {
                        if let Some(list) = block["citations"].as_array_mut() {
                            list.push(delta["citation"].clone());
                        } else {
                            block["citations"] = json!([delta["citation"].clone()]);
                        }
                        None
                    }
                    _ => None,
                }
            }
            "content_block_stop" => {
                let index = event["index"].as_u64()? as usize;
                let raw = std::mem::take(self.partial.get_mut(index)?);
                let block = self.blocks.get_mut(index)?;
                if block["type"] == "tool_use" {
                    // An unparsable input is kept as text; the panel reports it to the model.
                    block["input"] = if raw.trim().is_empty() {
                        json!({})
                    } else {
                        serde_json::from_str(&raw).unwrap_or_else(|_| json!({"__invalid_json": raw}))
                    };
                }
                None
            }
            "message_delta" => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    self.stop_reason = Some(reason.to_string());
                }
                if !event["delta"]["stop_details"].is_null() {
                    self.message["stop_details"] = event["delta"]["stop_details"].clone();
                }
                None
            }
            "error" => {
                self.error = Some(
                    event["error"]["message"]
                        .as_str()
                        .unwrap_or(crate::i18n::tr("Tjenesten meldte en feil."))
                        .to_string(),
                );
                None
            }
            _ => None,
        }
    }

    /// The complete message: the start event's fields with the finished content.
    pub fn finish(mut self) -> Result<Value, String> {
        if let Some(error) = self.error {
            return Err(error);
        }
        if self.message.is_null() {
            return Err(crate::i18n::tr("Svaret var tomt.").into());
        }
        self.message["content"] = Value::Array(self.blocks.into_iter().filter(|b| !b.is_null()).collect());
        self.message["stop_reason"] = self.stop_reason.map_or(Value::Null, Value::String);
        Ok(self.message)
    }
}

/// The content to go on from when another model took over after a refusal: the thinking and the
/// tool calls before the `fallback` block are the first model's, and are not to be answered.
pub fn after_fallback(content: Value) -> Value {
    let Value::Array(blocks) = content else {
        return content;
    };
    let at = blocks.iter().rposition(|b| b["type"] == "fallback").unwrap_or(0);
    Value::Array(
        blocks
            .into_iter()
            .enumerate()
            .filter(|(i, b)| *i >= at || !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking" | "tool_use")))
            .map(|(_, b)| b)
            .collect(),
    )
}

fn append(block: &mut Value, field: &str, text: &str) {
    let mut value = block[field].as_str().unwrap_or("").to_string();
    value.push_str(text);
    block[field] = Value::String(value);
}

/// The events of a server-sent event stream: the JSON of each `data:` line.
pub fn read_events(reader: impl BufRead, mut on_event: impl FnMut(Value) -> bool) -> Result<(), String> {
    let mut total = 0usize;
    for line in reader.lines() {
        let line = line.map_err(|e| crate::i18n::format("Tilkoblingen ble brutt: {}", &[&e.to_string()]))?;
        total += line.len();
        if total > MAX_REPLY_BYTES {
            return Err(crate::i18n::tr("Svaret var for stort.").into());
        }
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let Ok(event) = serde_json::from_str::<Value>(data.trim()) else {
            continue;
        };
        if !on_event(event) {
            break;
        }
    }
    Ok(())
}

/// A readable error for an HTTP status and the API's error body.
pub fn status_error(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(String::from))
        .unwrap_or_default();
    let what = match status {
        401 => crate::i18n::tr("API-nøkkelen ble avvist"),
        403 => crate::i18n::tr("API-nøkkelen har ikke tilgang til modellen"),
        404 => crate::i18n::tr("Fant ikke modellen"),
        413 => crate::i18n::tr("Samtalen er for stor"),
        429 => crate::i18n::tr("For mange forespørsler eller tom kreditt; vent litt"),
        500..=599 => crate::i18n::tr("Tjenesten er utilgjengelig eller overbelastet; prøv igjen"),
        _ => crate::i18n::tr("Forespørselen mislyktes"),
    };
    if message.is_empty() {
        format!("{what} (HTTP {status}).")
    } else {
        format!("{what} (HTTP {status}): {message}")
    }
}

/// Sends `body` and streams the reply to `events` on a worker thread. `cancel` stops reading.
pub fn start(endpoint: String, key: String, body: Value, cancel: Arc<AtomicBool>, events: mpsc::Sender<Event>, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let result = send(&endpoint, &key, &body, &cancel, &events, &repaint);
        let _ = events.send(Event::Done(result));
        repaint();
    });
}

fn send(endpoint: &str, key: &str, body: &Value, cancel: &AtomicBool, events: &mpsc::Sender<Event>, repaint: &dyn Fn()) -> Result<Value, String> {
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(15 * 60))
        .user_agent(concat!("procerion-studio/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| crate::i18n::format("Kunne ikke starte tilkoblingen: {}", &[&e.to_string()]))?;
    let response = client
        .post(endpoint)
        .header("x-api-key", key)
        .header("anthropic-version", API_VERSION)
        .header("anthropic-beta", FALLBACK_BETA)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .map_err(|e| crate::i18n::format("Kom ikke fram til tjenesten: {}", &[&e.without_url().to_string()]))?;
    let status = response.status().as_u16();
    if status != 200 {
        let text = response.text().unwrap_or_default();
        return Err(status_error(status, &text));
    }
    let mut accumulator = Accumulator::default();
    read_events(std::io::BufReader::new(response), |event| {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        if let Some(update) = accumulator.feed(&event) {
            let _ = events.send(update);
            repaint();
        }
        true
    })?;
    if cancel.load(Ordering::Relaxed) {
        return Err(crate::i18n::tr("Stoppet.").into());
    }
    accumulator.finish()
}

// ---------------------------------------------------------------------------------------------
// Ollama: a local model server (https://ollama.com), native `/api/chat` with tools, streamed as
// one JSON object per line. The conversation stays in the Messages API shape above; it is
// translated for each request and the reply is translated back, so the tool loop, proposals and
// stored conversations work the same with both services.

/// Where Ollama listens unless the user sets another address.
pub const OLLAMA_DEFAULT: &str = "http://127.0.0.1:11434";
/// The context window asked of Ollama (its own default is too small for the tools and pages).
pub const OLLAMA_CONTEXT: u32 = 16_384;

/// `http://` or `https://` address without a trailing slash, or an error text.
pub fn ollama_base(address: &str) -> Result<String, String> {
    let address = address.trim().trim_end_matches('/');
    if !(address.starts_with("http://") || address.starts_with("https://")) || address.len() < 10 {
        return Err(crate::i18n::tr("Adressen må starte med http:// eller https://").into());
    }
    Ok(address.to_string())
}

/// True when the address is this machine, so nothing leaves it.
pub fn ollama_is_local(address: &str) -> bool {
    let host = address
        .split("://")
        .nth(1)
        .unwrap_or("")
        .split(['/', ':'])
        .next()
        .unwrap_or("");
    matches!(host, "127.0.0.1" | "localhost" | "[::1]" | "::1")
}

/// The request body for Ollama, translated from the Messages API conversation.
pub fn ollama_body(model: &str, system: &str, tools: &[(String, String, Value)], messages: &[Value]) -> Value {
    let mut out = vec![json!({"role": "system", "content": system})];
    let mut names = std::collections::HashMap::new();
    for message in messages {
        let content = &message["content"];
        match message["role"].as_str() {
            Some("assistant") => {
                let mut text = String::new();
                let mut calls = Vec::new();
                for block in content.as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("text") => text.push_str(block["text"].as_str().unwrap_or("")),
                        Some("tool_use") => {
                            let id = block["id"].as_str().unwrap_or("").to_string();
                            let name = block["name"].as_str().unwrap_or("").to_string();
                            names.insert(id.clone(), name.clone());
                            calls.push(json!({"id": id, "function": {"name": name, "arguments": block["input"]}}));
                        }
                        // Thinking and other service-specific blocks stay out.
                        _ => {}
                    }
                }
                if let Some(plain) = content.as_str() {
                    text.push_str(plain);
                }
                let mut entry = json!({"role": "assistant", "content": text});
                if !calls.is_empty() {
                    entry["tool_calls"] = Value::Array(calls);
                }
                out.push(entry);
            }
            Some("user") => {
                if let Some(plain) = content.as_str() {
                    out.push(json!({"role": "user", "content": plain}));
                    continue;
                }
                for block in content.as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("tool_result") => {
                            let id = block["tool_use_id"].as_str().unwrap_or("");
                            let mut text = match &block["content"] {
                                Value::String(s) => s.clone(),
                                Value::Array(parts) => parts
                                    .iter()
                                    .filter_map(|p| p["text"].as_str())
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                                _ => String::new(),
                            };
                            if block["is_error"] == true {
                                text = format!("Error: {text}");
                            }
                            out.push(json!({
                                "role": "tool",
                                "tool_name": names.get(id).cloned().unwrap_or_default(),
                                "content": text
                            }));
                        }
                        Some("text") => out.push(json!({"role": "user", "content": block["text"]})),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let tools: Vec<Value> = tools
        .iter()
        .map(|(name, description, schema)| {
            json!({"type": "function", "function": {"name": name, "description": description, "parameters": schema}})
        })
        .collect();
    json!({
        "model": model,
        "messages": out,
        "tools": tools,
        "stream": true,
        "options": {"num_ctx": OLLAMA_CONTEXT}
    })
}

/// Builds one assistant message, in the Messages API shape, from Ollama's streamed lines.
#[derive(Default)]
pub struct OllamaAccumulator {
    text: String,
    calls: Vec<Value>,
    done_reason: Option<String>,
    error: Option<String>,
}

impl OllamaAccumulator {
    pub fn feed(&mut self, line: &Value) -> Option<Event> {
        if let Some(error) = line["error"].as_str() {
            self.error = Some(error.to_string());
            return None;
        }
        if line["done"] == true {
            self.done_reason = Some(line["done_reason"].as_str().unwrap_or("stop").to_string());
        }
        let message = &line["message"];
        let mut update = None;
        if message["thinking"].as_str().is_some_and(|t| !t.is_empty()) {
            update = Some(Event::Busy("thinking".into()));
        }
        if let Some(calls) = message["tool_calls"].as_array() {
            for call in calls {
                update = Some(Event::Busy(format!(
                    "tool:{}",
                    call["function"]["name"].as_str().unwrap_or("")
                )));
                self.calls.push(call.clone());
            }
        }
        if let Some(text) = message["content"].as_str().filter(|t| !t.is_empty()) {
            self.text.push_str(text);
            update = Some(Event::Text(text.to_string()));
        }
        update
    }

    pub fn finish(self) -> Result<Value, String> {
        if let Some(error) = self.error {
            return Err(error);
        }
        let Some(reason) = self.done_reason else {
            return Err(crate::i18n::tr("Svaret fra Ollama ble avbrutt.").into());
        };
        let mut content = Vec::new();
        if !self.text.trim().is_empty() {
            content.push(json!({"type": "text", "text": self.text}));
        }
        for (index, call) in self.calls.iter().enumerate() {
            // Ids reach the Messages API if the user switches service later: keep them simple.
            let id: String = call["id"]
                .as_str()
                .unwrap_or("")
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                .collect();
            let id = if id.is_empty() { format!("ollama_{index}") } else { id };
            let arguments = match &call["function"]["arguments"] {
                Value::String(text) => serde_json::from_str(text).unwrap_or_else(|_| json!({"__invalid_json": text})),
                Value::Null => json!({}),
                other => other.clone(),
            };
            content.push(json!({
                "type": "tool_use",
                "id": id,
                "name": call["function"]["name"],
                "input": arguments
            }));
        }
        let stop = if !self.calls.is_empty() {
            "tool_use"
        } else if reason == "length" {
            "max_tokens"
        } else {
            "end_turn"
        };
        Ok(json!({"role": "assistant", "content": content, "stop_reason": stop}))
    }
}

/// The installed models and whether each can use tools, from `/api/tags` and `/api/show`.
pub fn ollama_models(base: &str) -> Result<Vec<(String, bool)>, String> {
    let base = ollama_base(base)?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(3))
        .timeout(std::time::Duration::from_secs(20))
        .build()
        .map_err(|e| e.to_string())?;
    let unreachable = |e: reqwest::Error| {
        crate::i18n::format("Ollama svarer ikke på {}: {}", &[&base, &e.without_url().to_string()])
    };
    let text = client
        .get(format!("{base}/api/tags"))
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.text())
        .map_err(unreachable)?;
    let tags: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let mut models = Vec::new();
    for model in tags["models"].as_array().into_iter().flatten() {
        let Some(name) = model["name"].as_str() else {
            continue;
        };
        let tools = client
            .post(format!("{base}/api/show"))
            .body(json!({"model": name}).to_string())
            .send()
            .and_then(|r| r.text())
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|show| show["capabilities"].as_array().is_some_and(|c| c.iter().any(|c| c == "tools")));
        models.push((name.to_string(), tools));
    }
    models.sort();
    Ok(models)
}

/// Sends `body` to Ollama and streams the reply to `events` on a worker thread.
pub fn start_ollama(base: String, body: Value, cancel: Arc<AtomicBool>, events: mpsc::Sender<Event>, repaint: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let result = send_ollama(&base, &body, &cancel, &events, &repaint);
        let _ = events.send(Event::Done(result));
        repaint();
    });
}

fn send_ollama(base: &str, body: &Value, cancel: &AtomicBool, events: &mpsc::Sender<Event>, repaint: &dyn Fn()) -> Result<Value, String> {
    let base = ollama_base(base)?;
    let client = reqwest::blocking::Client::builder()
        .connect_timeout(std::time::Duration::from_secs(10))
        // A large local model can take long to load and answer.
        .timeout(std::time::Duration::from_secs(30 * 60))
        .build()
        .map_err(|e| crate::i18n::format("Kunne ikke starte tilkoblingen: {}", &[&e.to_string()]))?;
    let response = client
        .post(format!("{base}/api/chat"))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .map_err(|e| {
            crate::i18n::format("Ollama svarer ikke på {}: {}", &[&base, &e.without_url().to_string()])
        })?;
    let status = response.status().as_u16();
    if status != 200 {
        let text = response.text().unwrap_or_default();
        let message = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v["error"].as_str().map(String::from))
            .unwrap_or(text);
        return Err(crate::i18n::format("Ollama svarte med feil (HTTP {}): {}", &[&status.to_string(), &message]));
    }
    let mut accumulator = OllamaAccumulator::default();
    let mut total = 0usize;
    for line in std::io::BufReader::new(response).lines() {
        if cancel.load(Ordering::Relaxed) {
            return Err(crate::i18n::tr("Stoppet.").into());
        }
        let line = line.map_err(|e| crate::i18n::format("Tilkoblingen ble brutt: {}", &[&e.to_string()]))?;
        total += line.len();
        if total > MAX_REPLY_BYTES {
            return Err(crate::i18n::tr("Svaret var for stort.").into());
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue;
        };
        if let Some(update) = accumulator.feed(&value) {
            let _ = events.send(update);
            repaint();
        }
    }
    accumulator.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STREAM: &str = r#"event: message_start
data: {"type":"message_start","message":{"id":"msg_1","type":"message","role":"assistant","model":"claude-opus-5-5","content":[],"stop_reason":null,"usage":{"input_tokens":10,"output_tokens":1}}}

event: content_block_start
data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig=="}}

event: content_block_stop
data: {"type":"content_block_stop","index":0}

event: content_block_start
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Jeg ser "}}

event: content_block_delta
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"på Main."}}

event: content_block_stop
data: {"type":"content_block_stop","index":1}

event: content_block_start
data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_source","input":{}}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"name\": \"Ma"}}

event: content_block_delta
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"in\"}"}}

event: content_block_stop
data: {"type":"content_block_stop","index":2}

event: message_delta
data: {"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":40}}

event: message_stop
data: {"type":"message_stop"}
"#;

    #[test]
    fn a_streamed_reply_becomes_one_message_with_thinking_text_and_tool_use() {
        let mut accumulator = Accumulator::default();
        let mut text = String::new();
        read_events(STREAM.as_bytes(), |event| {
            if let Some(Event::Text(t)) = accumulator.feed(&event) {
                text.push_str(&t);
            }
            true
        })
        .unwrap();
        assert_eq!(text, "Jeg ser på Main.");
        let message = accumulator.finish().unwrap();
        assert_eq!(message["stop_reason"], "tool_use");
        let content = message["content"].as_array().unwrap();
        assert_eq!(content.len(), 3);
        // Thinking blocks go back unchanged, with their signature.
        assert_eq!(content[0], json!({"type":"thinking","thinking":"","signature":"sig=="}));
        assert_eq!(content[1]["text"], "Jeg ser på Main.");
        assert_eq!(content[2]["input"], json!({"name": "Main"}));
    }

    #[test]
    fn an_invalid_tool_input_is_kept_for_the_panel_to_report() {
        let mut accumulator = Accumulator::default();
        for event in [
            json!({"type":"message_start","message":{"id":"m","content":[]}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"t","name":"x","input":{}}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"input_json_delta","partial_json":"{\"name\": \"Ma"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"message_delta","delta":{"stop_reason":"max_tokens"}}),
        ] {
            accumulator.feed(&event);
        }
        let message = accumulator.finish().unwrap();
        assert_eq!(message["stop_reason"], "max_tokens");
        assert!(message["content"][0]["input"]["__invalid_json"].is_string());
    }

    #[test]
    fn the_request_streams_with_tools_fallbacks_caching_and_no_secret() {
        let tools = vec![("read_source".to_string(), "Read".to_string(), json!({"type": "object"}))];
        let body = request_body("claude-opus-5-5", "System", &tools, &[json!({"role": "user", "content": "Hei"})]);
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["stream"], true);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["cache_control"]["type"], "ephemeral");
        assert_eq!(body["output_config"]["effort"], "medium");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
        assert_eq!(body["tools"][0]["eager_input_streaming"], true);
        // No thinking switch (always adaptive on these models) and no sampling parameters.
        assert!(body.get("thinking").is_none() && body.get("temperature").is_none());
        let text = body.to_string();
        assert!(!text.contains("x-api-key") && !text.contains(KEY_VARIABLE));
    }

    #[test]
    fn the_conversation_is_translated_for_ollama() {
        let tools = vec![("read_source".to_string(), "Read".to_string(), json!({"type": "object"}))];
        let messages = vec![
            json!({"role": "user", "content": "Hva er i Main?"}),
            json!({"role": "assistant", "content": [
                {"type": "thinking", "thinking": "", "signature": "s"},
                {"type": "text", "text": "Jeg leser."},
                {"type": "tool_use", "id": "toolu_1", "name": "read_source", "input": {"name": "Main"}}
            ]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": "PROGRAM Main END_PROGRAM", "is_error": false}
            ]}),
            json!({"role": "assistant", "content": [
                {"type": "tool_use", "id": "toolu_2", "name": "read_source", "input": {"name": "X"}}
            ]}),
            json!({"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": "toolu_2", "content": "No object", "is_error": true}
            ]}),
        ];
        let body = ollama_body("qwen3:14b", "System", &tools, &messages);
        assert_eq!(body["model"], "qwen3:14b");
        assert_eq!(body["stream"], true);
        assert_eq!(body["options"]["num_ctx"], OLLAMA_CONTEXT);
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["parameters"]["type"], "object");
        let m = body["messages"].as_array().unwrap();
        assert_eq!(m[0], json!({"role": "system", "content": "System"}));
        assert_eq!(m[1], json!({"role": "user", "content": "Hva er i Main?"}));
        assert_eq!(m[2]["content"], "Jeg leser.");
        assert_eq!(m[2]["tool_calls"][0]["function"], json!({"name": "read_source", "arguments": {"name": "Main"}}));
        assert_eq!(m[3], json!({"role": "tool", "tool_name": "read_source", "content": "PROGRAM Main END_PROGRAM"}));
        assert_eq!(m[5]["content"], "Error: No object");
        assert!(!body.to_string().contains("signature"));
    }

    #[test]
    fn ollama_lines_become_one_message_like_the_messages_api() {
        // The lines Ollama 0.40.16 sent for a tool call (qwen3:14b).
        let lines = [
            r#"{"model":"qwen3:14b","message":{"role":"assistant","content":"","tool_calls":[{"id":"call_ggtaukhc","function":{"index":0,"name":"read_source","arguments":{"name":"Main"}}}]},"done":false}"#,
            r#"{"model":"qwen3:14b","message":{"role":"assistant","content":""},"done":true,"done_reason":"stop"}"#,
        ];
        let mut accumulator = OllamaAccumulator::default();
        for line in lines {
            accumulator.feed(&serde_json::from_str(line).unwrap());
        }
        let message = accumulator.finish().unwrap();
        assert_eq!(message["stop_reason"], "tool_use");
        assert_eq!(
            message["content"][0],
            json!({"type": "tool_use", "id": "call_ggtaukhc", "name": "read_source", "input": {"name": "Main"}})
        );

        let mut text = OllamaAccumulator::default();
        let mut live = String::new();
        for line in [
            json!({"message": {"role": "assistant", "content": "", "thinking": "hmm"}, "done": false}),
            json!({"message": {"role": "assistant", "content": "Main "}, "done": false}),
            json!({"message": {"role": "assistant", "content": "er tom."}, "done": false}),
            json!({"message": {"role": "assistant", "content": ""}, "done": true, "done_reason": "length"}),
        ] {
            if let Some(Event::Text(t)) = text.feed(&line) {
                live.push_str(&t);
            }
        }
        assert_eq!(live, "Main er tom.");
        let message = text.finish().unwrap();
        assert_eq!(message["stop_reason"], "max_tokens");
        assert_eq!(message["content"], json!([{"type": "text", "text": "Main er tom."}]));

        let mut failed = OllamaAccumulator::default();
        failed.feed(&json!({"error": "model 'x' not found"}));
        assert_eq!(failed.finish().unwrap_err(), "model 'x' not found");
        assert!(OllamaAccumulator::default().finish().is_err());
    }

    #[test]
    fn ollama_addresses_are_checked_and_local_ones_recognised() {
        assert_eq!(ollama_base("http://127.0.0.1:11434/").unwrap(), "http://127.0.0.1:11434");
        assert!(ollama_base("127.0.0.1:11434").is_err());
        assert!(ollama_is_local("http://localhost:11434"));
        assert!(ollama_is_local("http://127.0.0.1:11434"));
        assert!(!ollama_is_local("http://192.168.1.20:11434"));
    }

    #[test]
    fn errors_name_the_status_without_the_request() {
        let text = status_error(401, r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#);
        assert!(text.ends_with("(HTTP 401): invalid x-api-key"), "{text}");
        assert!(status_error(529, "overloaded").ends_with("(HTTP 529)."));
        let mut accumulator = Accumulator::default();
        accumulator.feed(&json!({"type":"message_start","message":{"id":"m"}}));
        accumulator.feed(&json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}));
        assert_eq!(accumulator.finish().unwrap_err(), "Overloaded");
    }
}
