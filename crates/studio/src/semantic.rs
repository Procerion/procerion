//! Persistent out-of-process syntax/type analysis. This is not an LSP client.
use eframe::egui;
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
#[derive(Clone, Deserialize)]
pub struct Finding {
    #[serde(flatten)]
    pub location: crate::build_diagnostics::Diagnostic,
    pub severity: String,
    pub suggestion: String,
}
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub struct Parameter {
    pub name: String,
    pub datatype: String,
    pub direction: String,
    #[serde(default)]
    pub location: Option<crate::build_diagnostics::Diagnostic>,
}
#[derive(Clone, Deserialize, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    pub kind: String,
    pub scope: String,
    pub datatype: String,
    #[serde(default)]
    pub signature: String,
    #[serde(default)]
    pub alias_of: String,
    #[serde(default)]
    pub array_element: String,
    #[serde(default)]
    pub array_bounds: Option<[i64; 2]>,
    #[serde(default)]
    pub parameters: Vec<Parameter>,
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub member_location: Option<crate::build_diagnostics::Diagnostic>,
    pub location: crate::build_diagnostics::Diagnostic,
}
impl Symbol {
    pub fn member_type<'a>(symbols: &'a [Symbol], datatype: &str) -> Option<&'a Symbol> {
        let mut name = datatype.trim();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..16 {
            if !seen.insert(name.to_ascii_uppercase()) {
                return None;
            }
            let matches: Vec<_> = symbols
                .iter()
                .filter(|symbol| {
                    matches!(symbol.kind.as_str(), "type" | "functionBlock")
                        && symbol.name.eq_ignore_ascii_case(name)
                })
                .collect();
            let [symbol] = matches.as_slice() else {
                return None;
            };
            if symbol.kind == "type" && !symbol.alias_of.is_empty() {
                name = symbol.alias_of.trim();
                continue;
            }
            return (symbol.kind == "functionBlock" || symbol.signature == "STRUCT")
                .then_some(*symbol);
        }
        None
    }
    pub fn integer_type(symbols: &[Symbol], datatype: &str) -> bool {
        let mut name = datatype.trim();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..16 {
            if !seen.insert(name.to_ascii_uppercase()) {
                return false;
            }
            if matches!(
                name.to_ascii_uppercase().as_str(),
                "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
            ) {
                return true;
            }
            let aliases: Vec<_> = symbols
                .iter()
                .filter(|s| s.kind == "type" && s.name.eq_ignore_ascii_case(name))
                .collect();
            let [alias] = aliases.as_slice() else {
                return false;
            };
            if alias.alias_of.is_empty() {
                return false;
            }
            name = alias.alias_of.trim();
        }
        false
    }
    pub fn array_type(symbols: &[Symbol], datatype: &str) -> Option<st_language::ArrayType> {
        if let Some(array) = st_language::ArrayType::parse(datatype) {
            return Some(array);
        }
        let shape = |symbol: &Symbol| {
            let [low, high] = symbol.array_bounds?;
            st_language::ArrayType::parse(&format!(
                "ARRAY[{low}..{high}] OF {}",
                symbol.array_element
            ))
        };
        let mut name = datatype.trim();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..16 {
            if !seen.insert(name.to_ascii_uppercase()) {
                return None;
            }
            let types: Vec<_> = symbols
                .iter()
                .filter(|s| s.kind == "type" && s.name.eq_ignore_ascii_case(name))
                .collect();
            match types.as_slice() {
                [ty] if !ty.alias_of.is_empty() => name = ty.alias_of.trim(),
                [ty] => return shape(ty),
                [] => {
                    // Inline globals share compiler-generated datatype names. All
                    // reported shapes for that name must agree before using one.
                    let shapes: Vec<_> = symbols
                        .iter()
                        .filter(|s| {
                            matches!(s.kind.as_str(), "variable" | "constant")
                                && s.datatype.eq_ignore_ascii_case(name)
                        })
                        .filter_map(shape)
                        .collect();
                    let first = shapes.first()?;
                    return shapes
                        .iter()
                        .all(|other| other == first)
                        .then(|| first.clone());
                }
                _ => return None,
            }
        }
        None
    }
    pub fn member(block: &Symbol, parameter: &Parameter) -> Self {
        Self {
            name: parameter.name.clone(),
            kind: "member".into(),
            scope: block.name.clone(),
            datatype: parameter.datatype.clone(),
            signature: parameter.direction.clone(),
            alias_of: String::new(),
            array_element: String::new(),
            array_bounds: None,
            parameters: Vec::new(),
            external: block.external,
            member_location: parameter.location.clone(),
            location: block.location.clone(),
        }
    }
}
#[derive(Deserialize)]
pub struct Definition {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub access: String,
    pub object: Option<usize>,
    pub line: usize,
    pub column: usize,
    pub end_column: usize,
    pub target: crate::build_diagnostics::Diagnostic,
}
#[derive(Default, Deserialize)]
pub struct Report {
    pub engine: String,
    pub diagnostics: Vec<Finding>,
    pub total: usize,
    #[serde(default)]
    pub symbols: Vec<Symbol>,
    #[serde(default)]
    pub symbol_total: usize,
    #[serde(default)]
    pub definitions: Vec<Definition>,
}
impl Report {
    pub fn port_for_symbol(&self, symbol: &Symbol) -> Option<Symbol> {
        if symbol.kind != "variable" {
            return None;
        }
        self.symbols
            .iter()
            .filter(|block| {
                block.kind == "functionBlock"
                    && !block.external
                    && block.name.eq_ignore_ascii_case(&symbol.scope)
                    && block.location.object == symbol.location.object
                    && block.location.source == symbol.location.source
            })
            .find_map(|block| {
                block
                    .parameters
                    .iter()
                    .find(|parameter| parameter.name.eq_ignore_ascii_case(&symbol.name))
                    .map(|parameter| Symbol::member(block, parameter))
            })
    }
    pub fn references<'a>(&'a self, symbol: &Symbol) -> Vec<&'a Definition> {
        let location = symbol.member_location.as_ref().unwrap_or(&symbol.location);
        self.definitions
            .iter()
            .filter(|d| {
                (d.kind == "member") == (symbol.kind == "member")
                    && d.name.eq_ignore_ascii_case(&symbol.name)
                    && d.target.object == location.object
                    && d.target.source == location.source
                    && d.target.line == location.line
                    && d.target.column == location.column
            })
            .collect()
    }

    pub fn symbol_at(&self, object: Option<usize>, line: usize, column: usize) -> Option<Symbol> {
        if let Some(port) = self
            .symbols
            .iter()
            .filter(|block| {
                (block.kind == "functionBlock"
                    || (block.kind == "type" && block.signature == "STRUCT"))
                    && !block.external
            })
            .find_map(|block| {
                block
                    .parameters
                    .iter()
                    .find(|parameter| {
                        parameter.location.as_ref().is_some_and(|location| {
                            location.object == object
                                && location.line == line
                                && location.column <= column
                                && column <= location.column + parameter.name.chars().count()
                        })
                    })
                    .map(|parameter| Symbol::member(block, parameter))
            })
        {
            return Some(port);
        }
        let definition = self.definitions.iter().find(|d| {
            d.object == object && d.line == line && d.column <= column && column <= d.end_column
        });
        let Some(definition) = definition else {
            // Only accept the exact name at the compiler's declaration start.
            // Shared spans in multi-name declarations must not resolve another name.
            return self
                .symbols
                .iter()
                .find(|symbol| {
                    let location = &symbol.location;
                    if symbol.external
                        || !matches!(symbol.kind.as_str(), "variable" | "enumValue")
                        || location.object != object
                        || location.line != line
                        || column < location.column
                        || column > location.column + symbol.name.chars().count()
                    {
                        return false;
                    }
                    let tail: String = location
                        .code_line
                        .chars()
                        .skip(location.column.saturating_sub(1))
                        .collect();
                    let identifier: String = tail
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    identifier.eq_ignore_ascii_case(&symbol.name)
                })
                .cloned();
        };
        if definition.kind == "member" {
            return self
                .symbols
                .iter()
                .filter(|block| {
                    (block.kind == "functionBlock"
                        || (block.kind == "type" && block.signature == "STRUCT"))
                        && !block.external
                })
                .find_map(|block| {
                    block
                        .parameters
                        .iter()
                        .find(|parameter| {
                            parameter.name.eq_ignore_ascii_case(&definition.name)
                                && parameter.location.as_ref().is_some_and(|location| {
                                    location.object == definition.target.object
                                        && location.source == definition.target.source
                                        && location.line == definition.target.line
                                        && location.column == definition.target.column
                                })
                        })
                        .map(|parameter| Symbol::member(block, parameter))
                });
        }
        self.symbols
            .iter()
            .find(|symbol| {
                symbol.name.eq_ignore_ascii_case(&definition.name)
                    && symbol.location.object == definition.target.object
                    && symbol.location.source == definition.target.source
                    && symbol.location.line == definition.target.line
                    && symbol.location.column == definition.target.column
            })
            .cloned()
    }

    pub fn definition(
        &self,
        object: Option<usize>,
        line: usize,
        column: usize,
    ) -> Option<crate::build_diagnostics::Diagnostic> {
        self.definitions
            .iter()
            .find(|d| {
                d.object == object && d.line == line && d.column <= column && column <= d.end_column
            })
            .map(|d| d.target.clone())
    }
}
#[derive(Deserialize)]
struct Reply {
    id: Option<u64>,
    error: Option<String>,
    #[serde(flatten)]
    report: Option<Report>,
}
struct Request {
    id: u64,
    source: String,
    ctx: egui::Context,
}
#[derive(Default)]
struct ProcessControl {
    child: Option<Child>,
    closing: bool,
}
/// The tool cache, as an absolute path: the language service runs from it.
fn toolchains() -> std::path::PathBuf {
    let folder = plc_studio::state::path("toolchains");
    std::path::absolute(&folder).unwrap_or(folder)
}
/// The newest STruC++ in the tool cache.
fn compiler() -> Option<std::path::PathBuf> {
    ["strucpp-0.8.1", "strucpp-0.7.0"]
        .iter()
        .map(|v| toolchains().join(v).join("node_modules/strucpp"))
        .find(|root| root.join("dist/index.js").is_file())
}
/// Whether the first build has prepared what the ST check runs on.
pub fn compiler_installed() -> bool {
    compiler().is_some()
}
struct Session {
    control: Arc<Mutex<ProcessControl>>,
    input: ChildStdin,
    output: mpsc::Receiver<Result<String, String>>,
}
impl Drop for Session {
    fn drop(&mut self) {
        if let Some(mut child) = self.control.lock().unwrap().child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
impl Session {
    fn start(control: Arc<Mutex<ProcessControl>>) -> Result<Self, String> {
        // The Procerion runtime builds with 0.8.1, OpenPLC with 0.7.0; check with the newer one
        // when it is installed.
        let (Some(root), Some(node)) = (compiler(), plc_runtime_client::node::find(&toolchains())) else {
            return Err(crate::i18n::tr("The ST check is ready after the first build: Studio fetches the compiler then.").into());
        };
        let mut command = Command::new(node);
        command
            .args(["scripts/st-language-service.mjs"])
            .arg(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("Cannot start ST analysis service: {e}"))?;
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        {
            let mut state = control.lock().unwrap();
            if state.closing {
                let _ = child.kill();
                let _ = child.wait();
                return Err("ST analysis service is closing".into());
            }
            state.child = Some(child);
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines() {
                if tx.send(line.map_err(|e| e.to_string())).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            control,
            input,
            output: rx,
        })
    }
    fn analyze(&mut self, request: &Request) -> Result<Report, String> {
        let message =
            serde_json::json!({"id":request.id,"method":"analyze","source":request.source});
        writeln!(self.input, "{message}").map_err(|e| e.to_string())?;
        self.input.flush().map_err(|e| e.to_string())?;
        let line = self
            .output
            .recv_timeout(Duration::from_secs(20))
            .map_err(|e| format!("ST analysis service did not respond: {e}"))??;
        let reply: Reply = serde_json::from_str(&line)
            .map_err(|e| format!("Invalid ST analysis response: {e}"))?;
        if reply.id != Some(request.id) {
            return Err("ST analysis response belongs to another request".into());
        }
        if let Some(error) = reply.error {
            return Err(error);
        }
        reply
            .report
            .ok_or_else(|| "ST analysis response is missing diagnostics".into())
    }
}
pub struct Info {
    pub owner: Option<u64>,
    pub device: bool,
    pub source: String,
    pub symbol: Symbol,
    pub references: Vec<crate::build_diagnostics::Diagnostic>,
    pub filter: String,
    pub selected: Option<usize>,
    pub assignments_only: bool,
}
pub const ASSIGNMENT_TARGET: &str = "Assignment target";
fn reference_label(reference: &crate::build_diagnostics::Diagnostic) -> String {
    let category = if reference.message.is_empty() {
        String::new()
    } else {
        format!(" [{}]", reference.message)
    };
    format!(
        "{}:{}:{}{}  {}",
        reference.source,
        reference.line,
        reference.column,
        category,
        reference.code_line.trim()
    )
}
impl Info {
    pub fn current(&self, source: &str, owner: Option<u64>) -> bool {
        self.owner == owner && self.source == source
    }
    fn step(&mut self, forward: bool) -> Option<crate::build_diagnostics::Diagnostic> {
        let rows: Vec<usize> = self
            .visible_references()
            .into_iter()
            .filter_map(|reference| {
                self.references
                    .iter()
                    .position(|row| std::ptr::eq(row, reference))
            })
            .collect();
        let current = self
            .selected
            .and_then(|selected| rows.iter().position(|row| *row == selected));
        let next = match current {
            Some(index) if forward => *rows.get(index + 1)?,
            Some(index) => *rows.get(index.checked_sub(1)?)?,
            None if forward => *rows.first()?,
            None => *rows.last()?,
        };
        self.selected = Some(next);
        Some(self.references[next].clone())
    }
    fn visible_references(&self) -> Vec<&crate::build_diagnostics::Diagnostic> {
        let query = self.filter.trim().to_lowercase();
        self.references
            .iter()
            .filter(|reference| {
                if self.assignments_only && reference.message != ASSIGNMENT_TARGET {
                    return false;
                }
                format!(
                    "{}:{}:{} {}",
                    reference.source, reference.line, reference.column, reference.code_line
                )
                .to_lowercase()
                .contains(&query)
            })
            .collect()
    }
    fn reference_text(&self) -> String {
        self.visible_references()
            .iter()
            .map(|reference| reference_label(reference))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
pub fn info_window(
    info: &mut Option<Info>,
    ctx: &egui::Context,
    current: &str,
    owner: Option<u64>,
) -> Option<crate::build_diagnostics::Diagnostic> {
    let value = info.as_mut()?;
    let mut open = true;
    let mut target = None;
    egui::Window::new(crate::i18n::tr("Symbolinformasjon"))
        .id(egui::Id::unique("semantic-symbol-information"))
        .open(&mut open)
        .default_width(400.)
        .show(ctx, |ui| {
            crate::theme::note(ui, crate::i18n::tr("STruC++ semantic model"));
            crate::theme::note(ui, crate::i18n::tr(if value.device {
                "Omfang: valgt enhet · ST og kartlagte FBD-referanser"
            } else {
                "Omfang: Check ST · analysert program og avhengigheter"
            }));
            let symbol = &value.symbol;
            ui.strong(&symbol.name);
            ui.monospace(format!("{} : {}", symbol.name, symbol.datatype));
            if !symbol.signature.is_empty() {
                ui.monospace(&symbol.signature);
            }
            ui.label(crate::i18n::format("{} · scope {}", &[&symbol.kind.to_string(), &symbol.scope.to_string()]));
            if symbol.kind == "member" {
                ui.label(crate::i18n::format("Block type: {} · {}", &[&symbol.scope.to_string(), &symbol.location.source.to_string()]));
                if let Some(location) = &symbol.member_location {
                    ui.label(crate::i18n::format("Declaration: {}:{}:{}", &[&location.source.to_string(), &location.line.to_string(), &location.column.to_string()]));
                }
            } else {
                ui.label(format!(
                    "{}:{}:{}",
                    symbol.location.source, symbol.location.line, symbol.location.column
                ));
            }
            let stale = !value.current(current, owner);
            if stale {
                ui.colored_label(
                    crate::theme::accent(),
                    crate::i18n::tr(if value.device {
                        "Kilde eller enhet er endret. Analyser enhetssymboler og åpne referansene på nytt."
                    } else {
                        "Kilde eller enhet er endret. Kjør Check ST og åpne referansene på nytt."
                    }),
                );
            }
            if ui
                .add_enabled(
                    !stale
                        && !symbol.external
                        && (symbol.kind != "member" || symbol.member_location.is_some()),
                    egui::Button::new(crate::i18n::tr("Gå til deklarasjon")),
                )
                .clicked()
            {
                target = Some(
                    symbol
                        .member_location
                        .as_ref()
                        .unwrap_or(&symbol.location)
                        .clone(),
                );
            }
            crate::theme::note(ui, crate::i18n::tr("Analyzed declaration, not a runtime value."));
            ui.separator();
            if symbol.kind == "member" && (symbol.external || symbol.member_location.is_none()) {
                crate::theme::note(ui, crate::i18n::tr("Reference search for external library members is not available."));
                return;
            }
            ui.strong(crate::i18n::tr("Referanser"));
            crate::theme::note(ui, if symbol.kind == "member" {
                "Port uses inside the block and across its instances in the analyzed context."
            } else {
                "Simple variable uses in the current analyzed context. Not a project-wide search."
            });
            ui.add(
                crate::theme::field(&mut value.filter)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Filtrer referanser"))),
            );
            ui.checkbox(
                &mut value.assignments_only,
                crate::i18n::tr("Bare tilordningsmål"),
            )
            .on_hover_text(
                crate::i18n::tr("Direct assignment targets only. Calls and I/O effects are not classified."),
            );
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{} / {}",
                    value.visible_references().len(),
                    value.references.len()
                ));
                if ui
                    .add_enabled(
                        !stale && !value.visible_references().is_empty(),
                        egui::Button::new(crate::i18n::tr("Kopier treff")),
                    )
                    .clicked()
                {
                    ui.ctx().copy_text(value.reference_text());
                }
            });
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(!stale, egui::Button::new(crate::i18n::tr("Forrige treff")))
                    .clicked()
                {
                    target = value.step(false);
                }
                if ui
                    .add_enabled(!stale, egui::Button::new(crate::i18n::tr("Neste treff")))
                    .clicked()
                {
                    target = value.step(true);
                }
            });
            if value.visible_references().is_empty() {
                ui.label(crate::i18n::tr("Ingen synlige referanser"));
            }
            let mut selected = None;
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for reference in value.visible_references() {
                        if ui
                            .add_enabled(
                                !stale,
                                egui::Button::new(reference_label(reference)).selected(
                                    value.selected.is_some_and(|index| {
                                        std::ptr::eq(&value.references[index], reference)
                                    }),
                                ),
                            )
                            .clicked()
                        {
                            target = Some(reference.clone());
                            selected = value
                                .references
                                .iter()
                                .position(|row| std::ptr::eq(row, reference));
                        }
                    }
                });
            if let Some(index) = selected {
                value.selected = Some(index);
            }
        });
    if !open {
        *info = None;
    }
    target
}
/// Debounce one current revision; never queue checks or retry unchanged failures.
#[derive(Default)]
pub struct AutoCheck {
    pub enabled: bool,
    observed: String,
    deadline: Option<std::time::Instant>,
}
impl AutoCheck {
    pub fn live() -> Self {
        Self {
            enabled: true,
            ..Self::default()
        }
    }
    pub fn reset(&mut self) {
        self.observed.clear();
        self.deadline = None;
    }
    pub fn ready(
        &mut self,
        source: &str,
        checked: &str,
        busy: bool,
        now: std::time::Instant,
    ) -> bool {
        if !self.enabled {
            self.reset();
            return false;
        }
        if self.observed != source {
            self.observed = source.into();
            self.deadline = if source != checked {
                Some(now + Duration::from_millis(750))
            } else {
                None
            };
        }
        if self.deadline.is_some_and(|deadline| now >= deadline) && !busy {
            self.deadline = None;
            return source != checked;
        }
        false
    }
    pub fn repaint_after(&self, now: std::time::Instant) -> Option<Duration> {
        self.deadline
            .filter(|deadline| *deadline > now)
            .map(|deadline| deadline.duration_since(now))
    }
}
#[derive(Default)]
pub struct DiagnosticFilter {
    query: String,
    errors_only: bool,
}
impl DiagnosticFilter {
    pub fn visible<'a>(&self, report: &'a Report) -> Vec<&'a Finding> {
        let query = self.query.trim().to_lowercase();
        report
            .diagnostics
            .iter()
            .filter(|finding| {
                (!self.errors_only || finding.severity == "error")
                    && (query.is_empty()
                        || [
                            &finding.location.source,
                            &finding.location.message,
                            &finding.location.code_line,
                            &finding.suggestion,
                        ]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&query)))
            })
            .collect()
    }
}
pub struct Client {
    tx: Option<mpsc::Sender<Request>>,
    control: Arc<Mutex<ProcessControl>>,
    worker: Option<std::thread::JoinHandle<()>>,
    rx: mpsc::Receiver<Result<Report, String>>,
    next_id: u64,
    pub busy: bool,
    pub source: String,
    pub result_source: String,
    pub result: Option<Result<Report, String>>,
    pub filter: DiagnosticFilter,
    pub revision: u64,
}
impl Default for Client {
    fn default() -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let (results, rx) = mpsc::channel();
        let control = Arc::new(Mutex::new(ProcessControl::default()));
        let worker_control = control.clone();
        let worker = std::thread::spawn(move || {
            let mut session: Option<Session> = None;
            while let Ok(request) = requests.recv() {
                let result = (|| {
                    if session.is_none() {
                        session = Some(Session::start(worker_control.clone())?);
                    }
                    session.as_mut().unwrap().analyze(&request)
                })();
                if result.is_err() {
                    session = None;
                }
                if results.send(result).is_err() {
                    break;
                }
                request.ctx.request_repaint();
            }
        });
        Self {
            tx: Some(tx),
            control,
            worker: Some(worker),
            rx,
            next_id: 0,
            busy: false,
            source: String::new(),
            result_source: String::new(),
            result: None,
            filter: DiagnosticFilter::default(),
            revision: 0,
        }
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.tx.take();
        {
            let mut state = self.control.lock().unwrap();
            state.closing = true;
            if let Some(mut child) = state.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Client {
    pub fn request(&mut self, source: String, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if source.trim().is_empty() {
            self.result = Some(Err(
                "No analyzable source. Check the entry program and any FBD generation errors."
                    .into(),
            ));
            return;
        }
        if source.len() > 1_000_000 {
            self.result = Some(Err("ST source exceeds 1 MB limit".into()));
            return;
        }
        ctx.request_repaint();
        self.next_id += 1;
        self.source = source.clone();
        self.busy = true;
        if self
            .tx
            .as_ref()
            .unwrap()
            .send(Request {
                id: self.next_id,
                source,
                ctx: ctx.clone(),
            })
            .is_err()
        {
            self.busy = false;
            self.result = Some(Err("ST analysis worker is unavailable".into()));
        }
    }
    pub fn poll(&mut self) {
        if let Ok(result) = self.rx.try_recv() {
            self.revision = self.revision.wrapping_add(1);
            self.result_source = self.source.clone();
            self.result = Some(result);
            self.busy = false;
        }
    }
    pub fn diagnostic_report(&self, current: &str) -> Option<String> {
        if self.busy || current.is_empty() || self.result_source != current {
            return None;
        }
        let report = self.result.as_ref()?.as_ref().ok()?;
        let visible = self.filter.visible(report);
        let mut text = format!(
            "{}\nVisible diagnostics: {} of {} reported ({} loaded)\n",
            report.engine,
            visible.len(),
            report.total,
            report.diagnostics.len()
        );
        for finding in visible {
            let issue = &finding.location;
            text.push_str(&format!(
                "\n{} {}:{}:{}: {}\n    {}\n",
                finding.severity,
                issue.source,
                issue.line,
                issue.column,
                issue.message,
                issue.code_line
            ));
            if !finding.suggestion.is_empty() {
                text.push_str(&format!("    {}\n", finding.suggestion));
            }
        }
        Some(text)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        current: &str,
    ) -> Option<crate::build_diagnostics::Diagnostic> {
        let mut target = None;
        if self.busy {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::tr("Checking syntax and types…"));
            });
        }
        let stale = self.result_source != current;
        if stale && self.result.is_some() {
            ui.colored_label(
                crate::theme::accent(),
                crate::i18n::tr("Source changed. Results are outdated until the next check."),
            );
        }
        if matches!(&self.result, Some(Ok(_))) {
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::tr("Filtrer analyseresultater"));
                ui.add(crate::theme::field(&mut self.filter.query).desired_width(202.));
                ui.checkbox(
                    &mut self.filter.errors_only,
                    crate::i18n::tr("Bare analysefeil"),
                );
                let text = self.diagnostic_report(current);
                if ui
                    .add_enabled(
                        text.is_some(),
                        egui::Button::new(crate::i18n::tr("Kopier synlige analyseresultater")),
                    )
                    .clicked()
                {
                    ui.ctx().copy_text(text.unwrap());
                }
            });
        }
        match &self.result {
            None if !self.busy => {
                ui.label(crate::i18n::tr("Run Check ST to analyze the current application without building or uploading."));
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
            }
            Some(Ok(report)) => {
                let errors = report
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == "error")
                    .count();
                let warnings = report
                    .diagnostics
                    .iter()
                    .filter(|d| d.severity == "warning")
                    .count();
                ui.label(crate::i18n::format("{} · {} error(s) · {} warning(s)", &[&report.engine.to_string(), &errors.to_string(), &warnings.to_string()]));
                if report.total > 200 {
                    crate::theme::note(ui, crate::i18n::format("Showing first 200 of {} diagnostics", &[&report.total.to_string()]));
                }
                let visible = self.filter.visible(report);
                crate::theme::note(ui, crate::i18n::format(
                    "Synlige analyseresultater: {} / {}",
                    &[
                        &visible.len().to_string(),
                        &report.diagnostics.len().to_string(),
                    ],
                ));
                if visible.is_empty() {
                    ui.weak(crate::i18n::tr(
                        "Ingen analyseresultater samsvarer med filteret.",
                    ));
                }
                crate::theme::table_row(
                    ui,
                    &[crate::i18n::tr("Level"), crate::i18n::tr("Description"), crate::i18n::tr("Source")],
                    &[1., 5., 3.],
                    0,
                    false,
                    true,
                );
                egui::ScrollArea::vertical()
                    .id_salt("semantic-diagnostics")
                    .show(ui, |ui| {
                        for (index, finding) in visible.iter().enumerate() {
                            let issue = &finding.location;
                            let source =
                                format!("{}:{}:{}", issue.source, issue.line, issue.column);
                            let response = ui
                                .add_enabled_ui(!stale, |ui| {
                                    crate::theme::table_row(
                                        ui,
                                        &[&finding.severity, &issue.message, &source],
                                        &[1., 5., 3.],
                                        index,
                                        false,
                                        false,
                                    )
                                })
                                .inner
                                .on_hover_text(format!(
                                    "{}\n{}\n{}",
                                    issue.message, issue.code_line, finding.suggestion
                                ));
                            if response.clicked() && !stale {
                                target = Some(issue.clone());
                            }
                        }
                    });
            }
            _ => {}
        }
        target
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn analysis_filter_and_copy_share_visible_rows_and_snapshot_guards() {
        let mut client = Client::default();
        client.result_source = "snapshot".into();
        client.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test engine", "total":350, "diagnostics":[
                {"source":"Motor", "object":1,"line":3,"column":5,"message":"Invalid BOOL assignment", "code_line":"Motor:=1;", "severity":"error", "suggestion":"Use TRUE"},
                {"source":"Motor", "object":1,"line":4,"column":1,"message":"Unused flag", "code_line":"Flag:BOOL;", "severity":"warning", "suggestion":"Remove unused flag"},
                {"source":"Signals", "object":2,"line":2,"column":1,"message":"Unknown name", "code_line":"M\u{00e5}ling:=Value;", "severity":"error", "suggestion":"Check spelling"}
            ]
        })).unwrap()));
        client.filter.query = "mOtOr".into();
        client.filter.errors_only = true;
        let text = client.diagnostic_report("snapshot").unwrap();
        assert!(text.contains("Visible diagnostics: 1 of 350 reported (3 loaded)"));
        assert!(text.contains("error Motor:3:5: Invalid BOOL assignment"));
        assert!(text.contains("Use TRUE"));
        assert!(!text.contains("Unused flag"));
        client.filter.query = " M\u{00c5}LING ".into();
        assert!(client
            .diagnostic_report("snapshot")
            .unwrap()
            .contains("Signals:2:1"));
        client.filter.query = "spelling".into();
        assert!(client
            .diagnostic_report("snapshot")
            .unwrap()
            .contains("Unknown name"));
        client.filter.query = "[no regex]".into();
        assert!(client
            .diagnostic_report("snapshot")
            .unwrap()
            .contains("Visible diagnostics: 0"));
        assert!(client.diagnostic_report("changed source").is_none());
        client.busy = true;
        assert!(client.diagnostic_report("snapshot").is_none());
    }

    #[test]
    fn reference_filter_and_copy_use_only_visible_rows() {
        let location = |name: &str, line, code: &str| crate::build_diagnostics::Diagnostic {
            source: name.into(),
            object: None,
            line,
            column: 3,
            message: String::new(),
            code_line: code.into(),
        };
        let mut info = Info {
            owner: None,
            device: false,
            source: String::new(),
            filter: String::new(),
            selected: None,
            assignments_only: false,
            symbol: Symbol {
                name: "SHARED".into(),
                kind: "variable".into(),
                scope: "GLOBAL".into(),
                datatype: "BOOL".into(),
                signature: String::new(),
                alias_of: String::new(),
                array_element: String::new(),
                array_bounds: None,
                parameters: Vec::new(),
                external: false,
                member_location: None,
                location: location("Globals", 1, "Shared:BOOL;"),
            },
            references: vec![
                location("Main", 12, "  Shared := TRUE;  "),
                location("Måling", 7, "Result := Shared;"),
            ],
        };
        assert_eq!(info.visible_references().len(), 2);
        assert_eq!(info.step(true).unwrap().line, 12);
        assert_eq!(info.selected, Some(0));
        assert_eq!(info.step(true).unwrap().line, 7);
        assert!(info.step(true).is_none());
        assert_eq!(info.selected, Some(1));
        assert_eq!(info.step(false).unwrap().line, 12);
        assert!(info.step(false).is_none());
        info.filter = " MÅLING ".into();
        assert_eq!(info.reference_text(), "Måling:7:3  Result := Shared;");
        info.filter = "true".into();
        assert_eq!(info.reference_text(), "Main:12:3  Shared := TRUE;");
        info.filter = ":12:".into();
        assert_eq!(info.visible_references().len(), 1);
        info.filter = "missing".into();
        assert!(info.visible_references().is_empty());
        assert!(info.reference_text().is_empty());
        assert!(info.step(true).is_none());
        info.filter = "Result".into();
        assert_eq!(info.step(true).unwrap().line, 7);
        assert!(info.step(false).is_none());
        info.filter.clear();
        info.references[0].message = ASSIGNMENT_TARGET.into();
        info.references[1].message = "Other use".into();
        info.assignments_only = true;
        assert_eq!(info.visible_references().len(), 1);
        assert!(info.reference_text().contains("[Assignment target]"));
        assert!(!info.reference_text().contains("Result := Shared"));
        assert_eq!(info.step(true).unwrap().line, 12);
        info.assignments_only = false;
        assert_eq!(info.visible_references().len(), 2);
    }

    #[test]
    fn port_declarations_and_inspector_symbols_resolve_each_name_independently() {
        let first = serde_json::json!({"source":"Drive","object":2,"line":3,"column":1,
            "message":"Member declaration","code_line":"First, Second:BOOL;"});
        let second = serde_json::json!({"source":"Drive","object":2,"line":3,"column":8,
            "message":"Member declaration","code_line":"First, Second:BOOL;"});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"DRIVE","kind":"functionBlock","scope":"GLOBAL","datatype":"functionBlock",
                "location":{"source":"Drive","object":2,"line":1,"column":1,"message":"","code_line":"FUNCTION_BLOCK Drive"},
                "parameters":[{"name":"FIRST","datatype":"BOOL","direction":"VAR_OUTPUT","location":first},
                    {"name":"SECOND","datatype":"BOOL","direction":"VAR_OUTPUT","location":second}]}],
            "definitions":[{"name":"SECOND","kind":"member","object":null,"line":10,"column":7,"end_column":13,"target":second}]
        })).unwrap();
        let port = report.symbol_at(Some(2), 3, 9).unwrap();
        assert_eq!(port.name, "SECOND");
        assert_eq!(port.kind, "member");
        assert_eq!(report.references(&port).len(), 1);
        let used_port = report.symbol_at(None, 10, 9).unwrap();
        assert_eq!(used_port.kind, "member");
        assert_eq!(used_port.name, "SECOND");
        assert_eq!(report.references(&used_port).len(), 1);
        assert_eq!(report.symbol_at(Some(2), 3, 2).unwrap().name, "FIRST");
        assert!(report.symbol_at(Some(2), 3, 7).is_none());
        let mut exported: Symbol =
            serde_json::from_value(serde_json::json!({"name":"SECOND","kind":"variable",
            "scope":"DRIVE","datatype":"BOOL","location":first}))
            .unwrap();
        let port = report.port_for_symbol(&exported).unwrap();
        assert_eq!(port.member_location.unwrap().column, 8);
        exported.name = "PRIVATE_STATE".into();
        assert!(report.port_for_symbol(&exported).is_none());
    }

    #[test]
    fn member_references_match_port_identity_and_exclude_bare_names_and_other_blocks() {
        let location = serde_json::json!({"source":"Drive","object":2,"line":3,"column":1,
            "message":"Member declaration","code_line":"Ready:BOOL;"});
        let member: Symbol =
            serde_json::from_value(serde_json::json!({"name":"READY","kind":"member",
            "scope":"DRIVE","datatype":"BOOL","location":location,"member_location":location}))
            .unwrap();
        let other = serde_json::json!({"source":"Other","object":3,"line":3,"column":1,
            "message":"Member declaration","code_line":"Ready:BOOL;"});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "definitions":[
                {"name":"READY","kind":"member","object":null,"line":4,"column":10,"end_column":15,"target":location},
                {"name":"READY","kind":"member","object":1,"line":6,"column":10,"end_column":15,"target":location},
                {"name":"READY","kind":"member","object":null,"line":8,"column":10,"end_column":15,"target":other},
                {"name":"READY","object":2,"line":5,"column":1,"end_column":6,"target":location}]
        })).unwrap();
        let uses = report.references(&member);
        assert_eq!(uses.len(), 2);
        assert_eq!(uses[0].line, 4);
        assert_eq!(uses[1].object, Some(1));
        assert!(report.symbol_at(None, 4, 12).is_none());
        assert_eq!(report.definition(None, 4, 12).unwrap().object, Some(2));
    }

    #[test]
    fn semantic_symbol_info_matches_scope_and_declaration_identity() {
        let report:Report=serde_json::from_value(serde_json::json!({
            "engine":"test","diagnostics":[],"total":0,
            "symbols":[
                {"name":"SHARED","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"Globals","object":2,"line":1,"column":12,"message":"Declaration","code_line":"VAR_GLOBAL Shared:BOOL; END_VAR"}},
                {"name":"SHARED","kind":"variable","scope":"MAIN","datatype":"INT","location":{"source":"Main","object":null,"line":1,"column":1,"message":"Declaration","code_line":"Shared:INT;"}}
            ],
            "definitions":[{"name":"SHARED","object":null,"line":4,"column":1,"end_column":7,
                "target":{"source":"Globals","object":2,"line":1,"column":12,"message":"Declaration","code_line":"VAR_GLOBAL Shared:BOOL; END_VAR"}}]
        })).unwrap();
        let symbol = report.symbol_at(None, 4, 4).unwrap();
        assert_eq!(symbol.datatype, "BOOL");
        assert_eq!(symbol.scope, "GLOBAL");
        let uses = report.references(&symbol);
        assert_eq!(uses.len(), 1);
        assert_eq!(uses[0].line, 4);
        assert!(report.references(&report.symbols[1]).is_empty());
        assert_eq!(symbol.location.object, Some(2));
        assert!(report.symbol_at(Some(1), 4, 4).is_none());
        assert_eq!(report.symbol_at(Some(2), 1, 12).unwrap().scope, "GLOBAL");
        assert_eq!(report.symbol_at(Some(2), 1, 18).unwrap().scope, "GLOBAL");
        assert_eq!(report.symbol_at(None, 1, 3).unwrap().scope, "MAIN");
        assert!(report.symbol_at(Some(2), 1, 19).is_none());
        assert!(report.symbol_at(Some(2), 1, 11).is_none());
        assert!(report.symbol_at(Some(2), 2, 12).is_none());
    }

    #[test]
    fn declaration_lookup_rejects_shared_span_for_another_name() {
        let mut report: Report = serde_json::from_value(serde_json::json!({
            "engine":"test", "diagnostics":[], "total":0,
            "symbols":[{"name":"SECOND","kind":"variable","scope":"GLOBAL","datatype":"BOOL",
                "location":{"source":"GVL","object":2,"line":2,"column":1,
                    "message":"Declaration","code_line":"First, Second : BOOL;"}}]
        }))
        .unwrap();
        assert!(report.symbol_at(Some(2), 2, 2).is_none());
        assert!(report.symbol_at(Some(2), 2, 9).is_none());
        report.symbols[0].name = "FIRST".into();
        assert!(report.symbol_at(Some(2), 2, 2).is_some());
        assert!(report.symbol_at(Some(2), 2, 9).is_none());
    }

    #[test]
    fn semantic_definitions_match_document_and_character_position() {
        let report: Report=serde_json::from_value(serde_json::json!({
            "engine":"test","diagnostics":[],"total":0,
            "definitions":[{"object":1,"line":4,"column":3,"end_column":9,
                "target":{"source":"GVL","object":2,"line":1,"column":12,"message":"Declaration","code_line":"VAR_GLOBAL Shared:BOOL; END_VAR"}}]
        })).unwrap();
        assert!(report.definition(Some(1), 4, 3).is_some());
        assert!(report.definition(Some(1), 4, 9).is_some());
        assert!(report.definition(None, 4, 3).is_none());
        assert!(report.definition(Some(1), 5, 3).is_none());
        assert!(report.definition(Some(1), 4, 10).is_none());
    }

    #[test]
    fn automatic_checks_debounce_edits_and_wait_for_current_analysis() {
        let at = std::time::Instant::now();
        let mut auto = AutoCheck {
            enabled: true,
            ..Default::default()
        };
        assert!(!auto.ready("A", "", false, at));
        assert!(!auto.ready("B", "", false, at + Duration::from_millis(500)));
        assert!(!auto.ready("B", "", false, at + Duration::from_millis(1000)));
        assert!(!auto.ready("B", "", true, at + Duration::from_millis(1300)));
        assert!(auto.ready("B", "", false, at + Duration::from_millis(1400)));
        assert!(!auto.ready("B", "", false, at + Duration::from_secs(5)));
        assert!(!auto.ready("C", "C", false, at + Duration::from_secs(6)));
        assert!(!auto.ready("C", "C", false, at + Duration::from_secs(8)));
        auto.enabled = false;
        assert!(!auto.ready("D", "C", false, at + Duration::from_secs(9)));
        auto.enabled = true;
        assert!(!auto.ready("D", "C", false, at + Duration::from_secs(10)));
        assert!(auto.ready("D", "C", false, at + Duration::from_secs(11)));
    }

    #[test]
    #[ignore = "requires Node, installed STruC++ and PROCERION_TEST_ROOT; run in isolation"]
    fn external_client_reuses_process_and_stops_it_on_drop() {
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut client = Client::default();
        let ctx = egui::Context::default();
        let bad = "PROGRAM Main VAR Flag:BOOL; END_VAR Flag:='wrong'; END_PROGRAM";
        client.request(bad.into(), &ctx);
        let wait = |client: &mut Client| {
            let deadline = std::time::Instant::now() + Duration::from_secs(12);
            while client.busy && std::time::Instant::now() < deadline {
                client.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!client.busy, "analysis timed out");
        };
        wait(&mut client);
        assert!(client
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.severity == "error"));
        let process = client.control.lock().unwrap().child.as_ref().unwrap().id();
        client.request(
            "PROGRAM Main VAR Flag:BOOL; END_VAR Flag:=TRUE; END_PROGRAM".into(),
            &ctx,
        );
        assert_eq!(client.result_source, bad);
        assert!(client
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.severity == "error"));
        wait(&mut client);
        assert_eq!(client.result_source, client.source);
        assert!(client
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .symbols
            .iter()
            .any(|s| s.name == "FLAG"));

        assert!(!client
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .diagnostics
            .iter()
            .any(|d| d.severity == "error"));
        assert_eq!(
            client.control.lock().unwrap().child.as_ref().unwrap().id(),
            process
        );
        client.request(
            "PROGRAM Main VAR Delay:TON; END_VAR Delay(IN:=TRUE,PT:=T#1s); END_PROGRAM".into(),
            &ctx,
        );
        wait(&mut client);
        let report = client.result.as_ref().unwrap().as_ref().unwrap();
        assert!(report
            .symbols
            .iter()
            .any(|symbol| symbol.name == "TON" && symbol.external));
        let source = "PROGRAM Main VAR Delay:TON; END_VAR Delay(";
        let help = crate::signature_help::at(
            source,
            source.len(),
            st_language::Dialect::Portable,
            &report.symbols,
        )
        .unwrap();
        assert!(help.signature.contains("TON("));
        assert!(help.arguments.iter().any(|hint| hint.insert == "PT := "));
        assert!(help.arguments.iter().any(|hint| hint.insert == "ET => "));
        let control = client.control.clone();
        drop(client);
        assert!(control.lock().unwrap().child.is_none());
        std::env::set_current_dir(previous).unwrap();
    }

    #[test]
    fn analysis_protocol_accepts_reports_and_service_errors() {
        let reply: Reply =
            serde_json::from_str(r#"{"id":1,"engine":"STruC++ 0.7.0","diagnostics":[],"total":0}"#)
                .unwrap();
        assert_eq!(reply.id, Some(1));
        assert!(reply.report.unwrap().diagnostics.is_empty());
        let reply: Reply =
            serde_json::from_str(r#"{"id":2,"error":"Compiler unavailable"}"#).unwrap();
        assert_eq!(reply.error.as_deref(), Some("Compiler unavailable"));
    }
}

#[cfg(test)]
mod member_alias_tests {
    use super::*;
    fn symbol(name: &str, alias: &str, signature: &str) -> Symbol {
        serde_json::from_value(serde_json::json!({"name":name,"kind":"type","scope":"GLOBAL","datatype":name,"alias_of":alias,"signature":signature,"location":{"source":"Types","object":0,"line":1,"column":1,"message":"","code_line":""}})).unwrap()
    }
    #[test]
    fn member_alias_chains_are_bounded_and_require_unique_struct_targets() {
        let symbols = vec![
            symbol("Data", "", "STRUCT"),
            symbol("Alias", "Data", ""),
            symbol("Chain", "Alias", ""),
        ];
        assert_eq!(Symbol::member_type(&symbols, "chain").unwrap().name, "Data");
        for symbols in [
            vec![symbol("A", "A", "")],
            vec![symbol("A", "B", ""), symbol("B", "A", "")],
            vec![symbol("A", "Missing", "")],
            vec![
                symbol("A", "Data", ""),
                symbol("Data", "", "STRUCT"),
                symbol("Data", "", "STRUCT"),
            ],
            vec![symbol("A", "", "ARRAY")],
        ] {
            assert!(Symbol::member_type(&symbols, "A").is_none());
        }
    }
}
