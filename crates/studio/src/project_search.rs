//! Literal and opt-in regex search across snapshot-checked project editor sources.
use super::*;
use std::{ops::Range, sync::Arc};
const REGEX_EXAMPLES: &[(&str, &str, &str)] = &[
    (
        "Numbered signals",
        r"(?:Motor|Pump)[0-9]+",
        "Finds Motor1, Pump20 and similar numbered names.",
    ),
    (
        "Names ending in Alarm",
        r"\b\w*Alarm\b",
        "Finds Alarm, MotorAlarm and PumpAlarm.",
    ),
    (
        "Assignments",
        r"\b\w+\s*:=",
        "Finds a variable name followed by an assignment operator.",
    ),
];
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum SourceFilter {
    #[default]
    All,
    St,
    Declarations,
    Execute,
}
impl SourceFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => crate::i18n::tr("All source types"),
            Self::St => "ST sources",
            Self::Declarations => crate::i18n::tr("Declarations"),
            Self::Execute => "Execute blocks",
        }
    }
    fn accepts(self, target: &Target) -> bool {
        match self {
            Self::All => true,
            Self::St => matches!(
                target,
                Target::Main(_)
                    | Target::Object {
                        declarations: false,
                        ..
                    }
            ),
            Self::Declarations => matches!(
                target,
                Target::Object {
                    declarations: true,
                    ..
                }
            ),
            Self::Execute => matches!(target, Target::Execute { .. }),
        }
    }
}
#[derive(Clone)]
enum Target {
    Main(Option<u64>),
    Execute {
        index: usize,
        owner: Option<u64>,
        name: String,
        network: u64,
        network_name: String,
        block: u64,
        block_name: String,
    },
    Object {
        index: usize,
        owner: Option<u64>,
        name: String,
        declarations: bool,
    },
}
#[derive(Clone)]
struct Document {
    target: Target,
    owner: Option<u64>,
    label: String,
    source: Arc<str>,
}
#[derive(Clone)]
struct Hit {
    document: usize,
    range: Range<usize>,
    line: usize,
    column: usize,
    preview: String,
    highlight: Range<usize>,
}
pub(super) struct Request {
    pub snapshot: String,
    pub name: String,
    pub declarations_only: bool,
}
#[derive(Default)]
pub(super) struct Search {
    open: bool,
    focus: bool,
    query: String,
    file_filter: String,
    source_filter: SourceFilter,
    sensitive: bool,
    regex: bool,
    whole: bool,
    code_only: bool,
    declarations_only: bool,
    active_only: bool,
    owner: Option<u64>,
    documents: Vec<Document>,
    hits: Vec<Hit>,
    truncated: bool,
    ignored_empty: bool,
    message: String,
    selected: usize,
    reveal: bool,
    history: Vec<String>,
    navigation_ready: bool,
    copied_results: bool,
}
fn preview(line: &str, column: usize, length: usize) -> (String, Range<usize>) {
    let chars: Vec<_> = line.chars().collect();
    let at = column.saturating_sub(1).min(chars.len());
    let start = at.saturating_sub(60);
    let matched = (at + length).min(chars.len());
    let end = (start + 180).max(matched + 30).min(chars.len());
    let prefix = usize::from(start > 0);
    let mut text = String::new();
    if start > 0 {
        text.push('…');
    }
    text.extend(&chars[start..end]);
    if end < chars.len() {
        text.push('…');
    }
    (text, at - start + prefix..matched - start + prefix)
}
fn local_literal(document: &Document, hit: &Hit) -> Option<String> {
    if matches!(document.target, Target::Execute { .. })
        || hit.range.is_empty()
        || hit.range.len() > 256
        || hit.range.end > document.source.chars().count()
    {
        return None;
    }
    let text = document
        .source
        .chars()
        .skip(hit.range.start)
        .take(hit.range.len())
        .collect::<String>();
    (!text.contains(['\n', '\r'])).then_some(text)
}
impl Hit {
    fn context(&self, document: &Document) -> String {
        let first = self.line.saturating_sub(3);
        let mut context = format!("{} · {}:{}\n", document.label, self.line, self.column);
        for (index, line) in document.source.lines().enumerate().skip(first).take(5) {
            let text = if index + 1 == self.line {
                preview(line, self.column, self.range.len()).0
            } else {
                preview(line, 1, 0).0
            };
            context.push_str(&format!(
                "{} {:>4}  {}\n",
                if index + 1 == self.line { ">" } else { " " },
                index + 1,
                text
            ));
        }
        context
    }
    fn label(&self, ui: &egui::Ui) -> egui::text::LayoutJob {
        let mut job = egui::text::LayoutJob::default();
        let plain = egui::TextFormat {
            font_id: egui::FontId::monospace(14.),
            color: ui.visuals().text_color(),
            ..Default::default()
        };
        job.append(
            &format!("{}:{}  ", self.line, self.column),
            0.,
            plain.clone(),
        );
        let parts = [
            self.preview
                .chars()
                .take(self.highlight.start)
                .collect::<String>(),
            self.preview
                .chars()
                .skip(self.highlight.start)
                .take(self.highlight.len())
                .collect::<String>(),
            self.preview
                .chars()
                .skip(self.highlight.end)
                .collect::<String>(),
        ];
        job.append(&parts[0], 0., plain.clone());
        job.append(
            &parts[1],
            0.,
            egui::TextFormat {
                color: theme::accent(),
                background: theme::accent().linear_multiply(0.15),
                ..plain.clone()
            },
        );
        job.append(&parts[2], 0., plain);
        job
    }
}
impl Search {
    fn results_text(&self, stale: &[bool], selected_device: &str) -> String {
        let mut options = vec![
            if self.regex { "Regex" } else { "Literal" },
            if self.sensitive {
                crate::i18n::tr("Match case")
            } else {
                "Case-insensitive"
            },
        ];
        if self.whole {
            options.push(crate::i18n::tr("Whole word"));
        }
        let mut text = format!(
            "Search: {}\n{}\nOptions: {}\n{}{} matches\n",
            self.query,
            self.scope_label(selected_device),
            options.join(", "),
            self.hits.len(),
            if self.truncated { "+ (first 2000)" } else { "" }
        );
        let mut previous = None;
        for hit in &self.hits {
            let document = &self.documents[hit.document];
            if previous != Some(hit.document) {
                text.push_str(&format!(
                    "\n{}{}\n",
                    document.label,
                    match stale.get(hit.document) {
                        Some(true) => " · Source changed; refresh before navigation",
                        Some(false) => "",
                        None => " · Source status unavailable; refresh before navigation",
                    }
                ));
                previous = Some(hit.document);
            }
            text.push_str(&format!("  {}:{}  {}\n", hit.line, hit.column, hit.preview));
        }
        text
    }
    fn has_filters(&self) -> bool {
        self.code_only
            || self.declarations_only
            || self.active_only
            || !self.file_filter.is_empty()
            || self.source_filter != SourceFilter::All
    }
    fn clear_filters(&mut self) {
        self.code_only = false;
        self.declarations_only = false;
        self.active_only = false;
        self.file_filter.clear();
        self.source_filter = SourceFilter::All;
        self.refresh();
    }
    fn scope_label(&self, selected_device: &str) -> String {
        let mut parts = vec![
            if self.active_only {
                selected_device.to_owned()
            } else {
                "All devices".into()
            },
            self.source_filter.label().into(),
        ];
        if self.code_only {
            parts.push(crate::i18n::tr("Code only").into());
        }
        if self.declarations_only {
            parts.push(crate::i18n::tr("Declaration names only").into());
        }
        if !self.file_filter.is_empty() {
            parts.push(format!("Name contains: {}", self.file_filter));
        }
        format!("Search area: {}", parts.join(" · "))
    }
    fn remember_query(&mut self) {
        if self.query.is_empty() {
            return;
        }
        self.history.retain(|query| query != &self.query);
        self.history.insert(0, self.query.clone());
        self.history.truncate(10);
    }
    fn use_regex_example(&mut self, index: usize) {
        if let Some((_, pattern, _)) = REGEX_EXAMPLES.get(index) {
            self.query = (*pattern).into();
            self.regex = true;
            self.whole = false;
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        self.copied_results = false;
        self.hits.clear();
        self.truncated = false;
        self.ignored_empty = false;
        self.message.clear();
        self.selected = 0;
        self.navigation_ready = false;
        self.reveal = true;
        let needle: Vec<_> = self.query.chars().collect();
        if needle.is_empty() {
            return;
        }
        let pattern = if self.regex {
            match regex::RegexBuilder::new(&self.query)
                .case_insensitive(!self.sensitive)
                .multi_line(true)
                .crlf(true)
                .size_limit(2 * 1024 * 1024)
                .dfa_size_limit(2 * 1024 * 1024)
                .build()
            {
                Ok(pattern) => Some(pattern),
                Err(error) => {
                    self.message = format!(
                        "Invalid regular expression: {}",
                        error.to_string().chars().take(500).collect::<String>()
                    );
                    return;
                }
            }
        } else {
            None
        };
        for (document, doc) in self.documents.iter().enumerate().filter(|(_, doc)| {
            (!self.active_only || doc.owner == self.owner)
                && self.source_filter.accepts(&doc.target)
                && doc
                    .label
                    .to_lowercase()
                    .contains(&self.file_filter.to_lowercase())
        }) {
            if self.declarations_only && matches!(doc.target, Target::Execute { .. }) {
                continue;
            }
            let chars: Vec<_> = doc.source.chars().collect();
            if pattern.is_none() && needle.len() > chars.len() {
                continue;
            }
            let excluded: Vec<bool> = if self.code_only {
                st_language::lex(&doc.source, st_language::Dialect::Portable)
                    .into_iter()
                    .flat_map(|token| {
                        std::iter::repeat_n(
                            matches!(
                                token.kind,
                                st_language::Kind::Comment | st_language::Kind::String
                            ),
                            doc.source[token.bytes].chars().count(),
                        )
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let declarations = if self.declarations_only {
                crate::st_outline::declaration_ranges(&doc.source, st_language::Dialect::Portable)
            } else {
                Vec::new()
            };
            let lines: Vec<_> = doc.source.lines().collect();
            let mut starts = vec![0];
            starts.extend(
                chars
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| **c == '\n')
                    .map(|(i, _)| i + 1),
            );
            let mut byte_offsets = if pattern.is_some() {
                doc.source
                    .char_indices()
                    .map(|(byte, _)| byte)
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if pattern.is_some() {
                byte_offsets.push(doc.source.len());
            }
            let empty = std::cell::Cell::new(false);
            let ranges: Box<dyn Iterator<Item = Range<usize>> + '_> =
                if let Some(pattern) = &pattern {
                    Box::new(pattern.find_iter(&doc.source).filter_map(|matched| {
                        if matched.is_empty() {
                            empty.set(true);
                            return None;
                        }
                        Some(
                            byte_offsets.binary_search(&matched.start()).ok()?
                                ..byte_offsets.binary_search(&matched.end()).ok()?,
                        )
                    }))
                } else {
                    Box::new(chars.windows(needle.len()).enumerate().filter_map(
                        |(start, window)| {
                            window
                                .iter()
                                .zip(&needle)
                                .all(|(a, b)| {
                                    if self.sensitive {
                                        a == b
                                    } else {
                                        a.to_lowercase().eq(b.to_lowercase())
                                    }
                                })
                                .then_some(start..start + needle.len())
                        },
                    ))
                };
            for range in ranges {
                let start = range.start;
                let end = range.end;
                if self.code_only && excluded[start..end].iter().any(|excluded| *excluded) {
                    continue;
                }
                if self.declarations_only {
                    let after = declarations.partition_point(|decl| decl.start <= start);
                    if after == 0 || end > declarations[after - 1].end {
                        continue;
                    }
                }
                let word = |c: &char| c.is_alphanumeric() || *c == '_';
                if self.whole
                    && (start > 0 && word(&chars[start - 1])
                        || end < chars.len() && word(&chars[end]))
                {
                    continue;
                }
                if self.hits.len() == 2000 {
                    self.truncated = true;
                    self.ignored_empty |= empty.get();
                    return;
                }
                let line = starts.partition_point(|&position| position <= start) - 1;
                let (preview, highlight) = preview(
                    lines.get(line).unwrap_or(&""),
                    start - starts[line] + 1,
                    end - start,
                );
                self.hits.push(Hit {
                    document,
                    range: start..end,
                    line: line + 1,
                    column: start - starts[line] + 1,
                    preview,
                    highlight,
                });
            }
            self.ignored_empty |= empty.get();
        }
    }
}
impl Studio {
    pub(super) fn can_navigate_project_search(&self) -> bool {
        self.project_search.navigation_ready
            && !self.project_search.open
            && !self.project_search.hits.is_empty()
    }
    pub(super) fn navigate_project_search(&mut self, previous: bool) {
        if !self.can_navigate_project_search() {
            return;
        }
        let search = &self.project_search;
        let count = search.hits.len();
        let index = if previous {
            (search.selected + count - 1) % count
        } else {
            (search.selected + 1) % count
        };
        let hit = search.hits[index].clone();
        let document = search.documents[hit.document].clone();
        if self.reveal_project_search_hit(&document, &hit) {
            self.project_search.selected = index;
        } else {
            self.project_search.open = true;
            self.project_search.focus = false;
            self.project_search.selected = index;
            self.project_search.reveal = true;
            self.project_search.navigation_ready = false;
            self.project_search.message =
                "Source changed since the search. Refresh sources before opening this result."
                    .into();
        }
    }
    pub(super) fn project_search_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.can_navigate_project_search() {
            return;
        }
        let previous = ctx.input_mut(|input| {
            input.consume_key(egui::Modifiers::ALT | egui::Modifiers::SHIFT, egui::Key::F3)
        });
        let next = ctx.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::F3));
        if previous || next {
            self.navigate_project_search(previous);
        }
    }
    fn project_search_documents(&self) -> Vec<Document> {
        let mut documents = Vec::new();
        let label = |owner: Option<u64>| {
            owner
                .and_then(|id| {
                    self.instances
                        .iter()
                        .find(|d| d.id == id)
                        .map(|d| d.name.as_str())
                })
                .unwrap_or("Local project")
        };
        for owner in std::iter::once(None).chain(self.instances.iter().map(|d| Some(d.id))) {
            let source = self.main_source(owner);
            if !source.is_empty() {
                documents.push(Document {
                    target: Target::Main(owner),
                    owner,
                    label: format!("{} / Main (ST)", label(owner)),
                    source: Arc::from(source),
                });
            }
        }
        for (index, object) in self.objects.iter().enumerate() {
            let declarations = matches!(
                object.language,
                objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
            );
            if !declarations && object.language != objects::Language::St {
                continue;
            }
            documents.push(Document {
                target: Target::Object {
                    index,
                    owner: object.owner,
                    name: object.name.clone(),
                    declarations,
                },
                owner: object.owner,
                label: format!(
                    "{} / {}{}",
                    label(object.owner),
                    object.name,
                    if declarations {
                        crate::i18n::tr(" · Declarations")
                    } else {
                        " (ST)"
                    }
                ),
                source: Arc::from(if declarations {
                    object.declarations.as_str()
                } else {
                    object.source.as_str()
                }),
            });
            if object.language == objects::Language::Fbd {
                for network in &object.fbd.document.networks {
                    for block in network
                        .graph
                        .blocks
                        .iter()
                        .filter(|block| block.kind == crate::fbd::BlockKind::Execute)
                    {
                        documents.push(Document {
                            target: Target::Execute {
                                index,
                                owner: object.owner,
                                name: object.name.clone(),
                                network: network.id,
                                network_name: network.name.clone(),
                                block: block.id,
                                block_name: block.name.clone(),
                            },
                            owner: object.owner,
                            label: format!(
                                "{} / {} · {} · {} (Execute)",
                                label(object.owner),
                                object.name,
                                network.name,
                                block.name
                            ),
                            source: Arc::from(block.execute_code.as_str()),
                        });
                    }
                }
            }
        }
        documents
    }
    pub(super) fn search_project_text(&mut self, query: &str) {
        self.begin_project_search();
        self.project_search.query = query.chars().take(256).collect();
        self.project_search.regex = false;
        self.project_search.refresh();
    }
    pub(super) fn begin_project_search(&mut self) {
        let selected = match self.active {
            Tab::Main => self
                .editor
                .project_search_selection(self.main_source(self.active_device)),
            Tab::Object(index) => self.objects.get(index).and_then(|object| {
                let source = match object.language {
                    objects::Language::St => &object.source,
                    objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc => &object.declarations,
                    _ => return None,
                };
                object.editor.project_search_selection(source)
            }),
            _ => None,
        };
        if let Some(selected) = selected {
            self.project_search.query = selected;
        }
        self.project_search.documents = self.project_search_documents();
        self.project_search.owner = self.active_device;
        self.project_search.open = true;
        self.project_search.focus = true;
        self.project_search.refresh();
    }
    fn project_search_document_current(&self, document: &Document) -> bool {
        if document
            .owner
            .is_some_and(|id| !self.instances.iter().any(|d| d.id == id))
        {
            return false;
        }
        match &document.target {
            Target::Execute {
                index,
                owner,
                name,
                network,
                network_name,
                block,
                block_name,
            } => self
                .objects
                .get(*index)
                .filter(|object| {
                    object.owner == *owner
                        && object.name == *name
                        && object.language == objects::Language::Fbd
                })
                .and_then(|object| {
                    object
                        .fbd
                        .document
                        .networks
                        .iter()
                        .find(|item| item.id == *network && item.name == *network_name)
                })
                .and_then(|network| {
                    network.graph.blocks.iter().find(|item| {
                        item.id == *block
                            && item.name == *block_name
                            && item.kind == crate::fbd::BlockKind::Execute
                    })
                })
                .is_some_and(|block| block.execute_code == document.source.as_ref()),
            Target::Main(owner) => self.main_source(*owner) == document.source.as_ref(),
            Target::Object {
                index,
                owner,
                name,
                declarations,
            } => {
                let Some(object) = self
                    .objects
                    .get(*index)
                    .filter(|object| object.owner == *owner && object.name == *name)
                else {
                    return false;
                };
                if *declarations
                    != matches!(
                        object.language,
                        objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
                    )
                    || !*declarations && object.language != objects::Language::St
                {
                    return false;
                }
                let current = if *declarations {
                    &object.declarations
                } else {
                    &object.source
                };
                current == document.source.as_ref()
            }
        }
    }
    fn reveal_project_search_hit(&mut self, document: &Document, hit: &Hit) -> bool {
        if !self.project_search_document_current(document) {
            return false;
        }
        match &document.target {
            Target::Execute {
                index,
                owner,
                network,
                block,
                ..
            } => {
                self.select_device(*owner);
                if !self.objects[*index]
                    .fbd
                    .reveal_execute(*network, *block, hit.range.clone())
                {
                    return false;
                }
                self.open(Tab::Object(*index));
            }
            Target::Main(owner) => {
                self.select_device(*owner);
                self.editor.reveal(hit.range.clone());
                self.open(Tab::Main);
            }
            Target::Object {
                index,
                owner,
                declarations,
                ..
            } => {
                self.select_device(*owner);
                let object = &mut self.objects[*index];
                object.editor.reveal(hit.range.clone());
                if *declarations {
                    object.open_declarations();
                }
                self.open(Tab::Object(*index));
            }
        }
        true
    }
    fn open_project_match_find_replace(&mut self, document: &Document, hit: &Hit) -> bool {
        if !self.project_search_document_current(document) {
            return false;
        }
        let Some(literal) = local_literal(document, hit) else {
            return false;
        };
        if !self.reveal_project_search_hit(document, hit) {
            return false;
        }
        let sensitive = self.project_search.sensitive;
        let whole = self.project_search.whole;
        let code_only = self.project_search.code_only;
        match &document.target {
            Target::Main(owner) => {
                let source = self.main_source(*owner).to_owned();
                self.editor.find_literal(
                    &source,
                    &literal,
                    sensitive,
                    whole,
                    code_only,
                    hit.range.clone(),
                )
            }
            Target::Object {
                index,
                declarations,
                ..
            } => {
                let object = &mut self.objects[*index];
                let source = if *declarations {
                    &object.declarations
                } else {
                    &object.source
                };
                object.editor.find_literal(
                    source,
                    &literal,
                    sensitive,
                    whole,
                    code_only,
                    hit.range.clone(),
                )
            }
            Target::Execute { .. } => false,
        }
    }
    pub(super) fn project_search_requests(&mut self) {
        let request = match self.active {
            Tab::Main => self
                .editor
                .project_search_request
                .take()
                .filter(|request| request.snapshot == self.source),
            Tab::Object(index) => self
                .objects
                .get_mut(index)
                .filter(|object| object.owner == self.active_device)
                .and_then(|object| {
                    let request = object.editor.project_search_request.take()?;
                    let source = match object.language {
                        objects::Language::St => &object.source,
                        objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc => &object.declarations,
                        _ => return None,
                    };
                    (request.snapshot == *source).then_some(request)
                }),
            _ => None,
        };
        if let Some(request) = request {
            self.begin_project_search();
            self.project_search.query = request.name;
            self.project_search.regex = false;
            self.project_search.whole = true;
            self.project_search.code_only = true;
            self.project_search.declarations_only = request.declarations_only;
            self.project_search.sensitive = false;
            self.project_search.active_only = false;
            self.project_search.file_filter.clear();
            self.project_search.source_filter = SourceFilter::All;
            self.project_search.refresh();
        }
    }
    pub(super) fn project_search_dialog(&mut self, ctx: &egui::Context) {
        if !self.project_search.open {
            return;
        }
        let stale: Vec<_> = self
            .project_search
            .documents
            .iter()
            .map(|document| !self.project_search_document_current(document))
            .collect();
        let stale_count = stale.iter().filter(|&&changed| changed).count();
        let selected_device_label = self
            .project_search
            .owner
            .map(|id| {
                self.instances
                    .iter()
                    .find(|device| device.id == id)
                    .map(|device| device.name.clone())
                    .unwrap_or_else(|| "Unavailable device".into())
            })
            .unwrap_or_else(|| "Local project".into());
        let mut chosen = None;
        let mut local_replace = None;
        let mut refresh = false;
        let mut close = false;
        egui::Modal::new(egui::Id::unique("project-source-search")).show(ctx,|ui| {
            ui.set_width(900_f32.min((ctx.content_rect().width()-60.).max(180.)));
            egui::ScrollArea::vertical().id_salt("project-search-body").min_scrolled_height((ctx.content_rect().height()-100.).clamp(80.,700.)).max_height((ctx.content_rect().height()-80.).max(80.)).show(ui, |ui| {
            ui.heading(crate::i18n::tr("Search in Project"));
            if stale_count > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.colored_label(crate::theme::warning(),
                        crate::i18n::format("{} sources changed. Their results are disabled until refreshed.", &[&stale_count.to_string()]));
                    refresh |= ui.button(crate::i18n::tr("Refresh sources")).clicked();
                });
            }
            ui.weak(crate::i18n::tr("Search ST sources, FBD/LD declarations and FBD Execute code. Code only excludes comments and strings."));
            let search=&mut self.project_search;
            if !search.hits.is_empty() {
                if ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown)) {search.selected=(search.selected+1)%search.hits.len();search.reveal=true;}
                if ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp)) {search.selected=(search.selected+search.hits.len()-1)%search.hits.len();search.reveal=true;}
            }
            let response=ui.add(crate::theme::field(&mut search.query).hint_text(crate::theme::hint(crate::i18n::tr("Search project sources…"))).char_limit(256).desired_width(f32::INFINITY));
            if std::mem::take(&mut search.focus) {response.request_focus();}
            let mut changed=response.changed();
            if !search.history.is_empty() {
                egui::ComboBox::from_id_salt("project-search-history").selected_text(crate::i18n::tr("Recent searches")).show_ui(ui, |ui| {
                    for query in &search.history {
                        if ui.selectable_label(search.query == *query, query).clicked() {
                            search.query = query.clone(); changed = true;
                        }
                    }
                });
            }
            ui.horizontal_wrapped(|ui| {
                changed|=ui.checkbox(&mut search.sensitive,crate::i18n::tr("Match case")).changed();changed|=ui.checkbox(&mut search.regex,"Regex").on_hover_text(crate::i18n::tr("Regular expressions. ^ and $ match line boundaries. Empty matches are ignored.")).changed();changed|=ui.checkbox(&mut search.whole,crate::i18n::tr("Whole word")).changed();changed|=ui.checkbox(&mut search.code_only,crate::i18n::tr("Code only")).on_hover_text(crate::i18n::tr("Exclude comments and string literals.")).changed();changed|=ui.checkbox(&mut search.declarations_only,crate::i18n::tr("Declaration names only")).on_hover_text(crate::i18n::tr("Source-only name locations: variables, types, STRUCT fields, enum values and POUs. Excludes uses, datatype references, comments and strings. Does not require Check ST; not semantic reference analysis.")).changed();changed|=ui.checkbox(&mut search.active_only,crate::i18n::tr("Selected device only")).changed();
                egui::ComboBox::from_id_salt("project-search-source-type").selected_text(search.source_filter.label()).show_ui(ui,|ui| {
                    for kind in [SourceFilter::All,SourceFilter::St,SourceFilter::Declarations,SourceFilter::Execute] {
                        changed|=ui.selectable_value(&mut search.source_filter,kind,kind.label()).changed();
                    }
                });
                ui.label(crate::i18n::tr("Source / device filter"));changed|=ui.add(crate::theme::field(&mut search.file_filter).desired_width(212.).char_limit(128)).changed();
                if ui.add_enabled(search.has_filters(),egui::Button::new(crate::i18n::tr("Clear filters"))).on_hover_text(crate::i18n::tr("Search all source types and devices, including comments and strings. Keeps the query, Regex, Match case and Whole word options.")).clicked() {
                    search.clear_filters(); changed=false;
                }
            });
            if search.regex {
                procerion_ui::menu::button(ui, crate::i18n::tr("Regex examples"), |ui| {
                    for (index, (name, pattern, help)) in REGEX_EXAMPLES.iter().enumerate() {
                        if ui.button(*name).on_hover_ui(|ui| { ui.monospace(*pattern); ui.label(*help); }).clicked() {
                            search.use_regex_example(index);
                            procerion_ui::menu::close(ui);
                        }
                    }
                });
            }
            if changed {search.refresh();}
            ui.weak(search.scope_label(&selected_device_label));
            if !search.message.is_empty(){ui.colored_label(crate::theme::error(),&search.message);}
            let matching_sources = search.hits.iter().map(|hit| hit.document).collect::<std::collections::BTreeSet<_>>().len();
            ui.horizontal_wrapped(|ui| {
                ui.label(crate::i18n::format("{}{} matches in {} sources", &[&(search.hits.len()).to_string(), (if search.truncated {"+"}else{""}), &matching_sources.to_string()]));
                if ui.add_enabled(!search.hits.is_empty(),egui::Button::new(crate::i18n::tr("Copy results"))).on_hover_text(crate::i18n::tr("Copy filtered results with locations, search options and changed-source markers.")).clicked() {
                    ui.ctx().copy_text(search.results_text(&stale,&selected_device_label));
                    search.copied_results=true;
                }
                if search.copied_results {ui.weak(crate::i18n::tr("Results copied"));}
                let can_replace=search.hits.get(search.selected).is_some_and(|hit|!stale[hit.document] && local_literal(&search.documents[hit.document],hit).is_some());
                if ui.add_enabled(can_replace,egui::Button::new(crate::i18n::tr("Find / Replace in source…"))).on_hover_text(crate::i18n::tr("Open the selected matched text in local literal Find/Replace. Project source/declaration filters do not apply there.")).on_disabled_hover_text(crate::i18n::tr("Select a current, single-line match in ST source or declarations, up to 256 characters. Execute fields use a separate editor.")).clicked() {local_replace=Some(search.selected);}
            });
            if search.ignored_empty { ui.weak(crate::i18n::tr("Zero-length matches were skipped. Use a pattern that matches text to get navigable results.")); }
            if search.hits.is_empty() && search.message.is_empty() && !search.ignored_empty {
                ui.weak(if search.query.is_empty() { crate::i18n::tr("Enter text to search project sources.") } else { "No matches. Try a different query or relax the filters." });
            }
            if search.truncated {ui.weak(crate::i18n::tr("Showing the first 2000 matches. Refine your search to narrow the results."));}
            ui.weak(crate::i18n::tr("↑ / ↓ select a result · Enter opens it · Escape closes search"));
            ui.weak(crate::i18n::tr("After opening: Alt+F3 / Alt+Shift+F3 navigate project matches."));
            let reveal=std::mem::take(&mut search.reveal);
            egui::ScrollArea::vertical().id_salt("project-search-results").min_scrolled_height((ctx.content_rect().height()*0.45).max(80.)).max_height((ctx.content_rect().height()*0.45).max(80.)).show(ui,|ui| {
                let mut previous=None;
                for (index,hit) in search.hits.iter().enumerate() {
                    if previous!=Some(hit.document) {ui.separator();ui.strong(format!("{}{}", search.documents[hit.document].label, if stale[hit.document] { " · Source changed" } else { "" }));previous=Some(hit.document);}
                    let response=ui.add_enabled(!stale[hit.document], egui::Button::new(hit.label(ui)).min_size(egui::vec2(ui.available_width(),24.)).selected(index==search.selected).wrap_mode(egui::TextWrapMode::Truncate));
                    let response=response.on_disabled_hover_text(crate::i18n::tr("Source changed since the search. Refresh sources to update these results.")).on_hover_ui(|ui| {
                        ui.set_max_width(700.);
                        ui.monospace(hit.context(&search.documents[hit.document]));
                        ui.weak(crate::i18n::tr("Click to open this source location."));
                    });
                    if reveal && index==search.selected {ui.scroll_to_rect(response.rect,Some(egui::Align::Center));}
                    if response.clicked() {search.selected=index;chosen=Some(index);}
                }
            });
            ui.separator();ui.horizontal(|ui| {refresh|=ui.button(crate::i18n::tr("Refresh sources")).clicked();close=ui.button(crate::i18n::tr("Close")).clicked();});
            if ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,egui::Key::Escape)){close=true;}
            if ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,egui::Key::Enter)) && !search.hits.is_empty(){chosen=Some(search.selected);}
            });
        });
        if let Some(index) = local_replace {
            let hit = self.project_search.hits[index].clone();
            let document = self.project_search.documents[hit.document].clone();
            if self.open_project_match_find_replace(&document, &hit) {
                self.project_search.remember_query();
                self.project_search.navigation_ready = true;
                self.project_search.open = false;
                chosen = None;
            } else {
                self.project_search.message =
                    "Source changed or this match cannot open local Find/Replace. Refresh sources."
                        .into();
            }
        }
        if let Some(index) = chosen {
            let hit = self.project_search.hits[index].clone();
            let document = self.project_search.documents[hit.document].clone();
            if self.reveal_project_search_hit(&document, &hit) {
                self.project_search.remember_query();
                self.project_search.navigation_ready = true;
                self.project_search.open = false;
            } else {
                self.project_search.message =
                    "Source changed since the search. Refresh sources before opening this result."
                        .into();
            }
        }
        if refresh {
            self.project_search.documents = self.project_search_documents();
            self.project_search.refresh();
        }
        if close {
            self.project_search.open = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn declaration_search_reaches_variables_types_fields_and_enums_beyond_outline_limit() {
        let mut source = String::from("// ø\r\nTYPE\n");
        for i in 0..2100 {
            source.push_str(&format!("Alias{i}:INT;\n"));
        }
        source.push_str("LateType:STRUCT\n");
        for i in 0..2100 {
            source.push_str(&format!("Field{i}:BOOL;\n"));
        }
        source.push_str("LateField:BOOL; END_STRUCT\nMode:(");
        for i in 0..2100 {
            source.push_str(&format!("Choice{i},"));
        }
        source.push_str("LateEnum); END_TYPE\nPROGRAM Main VAR\n");
        for i in 0..2100 {
            source.push_str(&format!("Variable{i}:INT;\n"));
        }
        source.push_str("LateVariable:BOOL; END_VAR LateVariable := TRUE; END_PROGRAM");
        let mut search = Search {
            declarations_only: true,
            whole: true,
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Large source".into(),
                source: Arc::from(source.as_str()),
            }],
            ..Default::default()
        };
        for name in ["LateType", "LateField", "LateEnum", "LateVariable"] {
            search.query = name.into();
            search.refresh();
            assert_eq!(search.hits.len(), 1, "missing {name}");
            assert!(!search.truncated);
            let hit = &search.hits[0];
            assert_eq!(
                source
                    .chars()
                    .skip(hit.range.start)
                    .take(hit.range.len())
                    .collect::<String>(),
                name
            );
        }
        search.query = "Variable".into();
        search.whole = false;
        search.refresh();
        assert_eq!(search.hits.len(), 2000);
        assert!(search.truncated);
    }
    fn execute_search_fixture() -> Studio {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main\nEND_PROGRAM".into();
        let mut object = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        object.fbd.document.networks[0].graph = crate::fbd::Graph::default();
        let block = &mut object.fbd.document.networks[0].graph.blocks[1];
        block.kind = crate::fbd::BlockKind::Execute;
        block.name = "Calculate".into();
        block.execute_code =
            "(* Måling 😀 *)\nPumpCount := PumpCount + 1;\n// PumpCount\nLabel := 'PumpCount';"
                .into();
        studio.objects.push(object);
        studio
    }
    #[test]
    fn project_match_opens_local_replace_for_st_and_declarations_without_editing_sources() {
        let mut studio = execute_search_fixture();
        studio.source = "PROGRAM Main VAR PumpCount:INT; END_VAR PumpCount:=1; END_PROGRAM".into();
        studio.objects[0].declarations = "VAR PumpCount:INT; END_VAR".into();
        studio.search_project_text("PumpCount");
        let before = studio.source.clone();
        let declarations = studio.objects[0].declarations.clone();
        for target in [0, 1] {
            let hit = studio
                .project_search
                .hits
                .iter()
                .find(|hit| {
                    if target == 0 {
                        matches!(
                            studio.project_search.documents[hit.document].target,
                            Target::Main(_)
                        )
                    } else {
                        matches!(
                            studio.project_search.documents[hit.document].target,
                            Target::Object {
                                declarations: true,
                                ..
                            }
                        )
                    }
                })
                .unwrap()
                .clone();
            let document = studio.project_search.documents[hit.document].clone();
            assert!(studio.open_project_match_find_replace(&document, &hit));
        }
        assert_eq!(studio.source, before);
        assert_eq!(studio.objects[0].declarations, declarations);
        let hit = studio
            .project_search
            .hits
            .iter()
            .find(|hit| {
                matches!(
                    studio.project_search.documents[hit.document].target,
                    Target::Execute { .. }
                )
            })
            .unwrap()
            .clone();
        let document = studio.project_search.documents[hit.document].clone();
        assert!(!studio.open_project_match_find_replace(&document, &hit));
        let hit = studio.project_search.hits[0].clone();
        let document = studio.project_search.documents[hit.document].clone();
        studio.source.push_str(" // changed");
        assert!(!studio.open_project_match_find_replace(&document, &hit));
    }
    #[test]
    fn local_replace_uses_actual_regex_match_and_rejects_multiline_matches() {
        let mut studio = execute_search_fixture();
        studio.source = "PROGRAM Main VAR PumpCount:INT; END_VAR END_PROGRAM".into();
        studio.search_project_text("PumpC[a-z]+");
        studio.project_search.regex = true;
        studio.project_search.refresh();
        let hit = studio.project_search.hits[0].clone();
        let document = studio.project_search.documents[hit.document].clone();
        assert_eq!(local_literal(&document, &hit).as_deref(), Some("PumpCount"));
        assert!(studio.open_project_match_find_replace(&document, &hit));
        let mut multiline = document.clone();
        multiline.source = Arc::from("a\nb");
        let mut hit = hit;
        hit.range = 0..3;
        assert!(local_literal(&multiline, &hit).is_none());
    }
    #[test]
    fn copied_search_results_include_locations_scope_options_and_changed_sources() {
        let mut studio = execute_search_fixture();
        studio.source = "PROGRAM Main VAR PumpCount:INT; END_VAR PumpCount:=1; END_PROGRAM".into();
        studio.search_project_text("PumpCount");
        studio.project_search.code_only = true;
        studio.project_search.whole = true;
        studio.project_search.refresh();
        let mut stale = vec![false; studio.project_search.documents.len()];
        let execute = studio
            .project_search
            .documents
            .iter()
            .position(|document| matches!(document.target, Target::Execute { .. }))
            .unwrap();
        stale[execute] = true;
        let text = studio.project_search.results_text(&stale, "Local project");
        assert!(text.contains("Search: PumpCount"));
        assert!(text.contains("All devices · All source types · Code only"));
        assert!(text.contains("Whole word"));
        assert!(text.contains("Main (ST)"));
        assert!(text.contains("Calculate (Execute) · Source changed"));
        assert!(text.contains("2:1  PumpCount := PumpCount + 1;"));
        assert!(!text.contains("// PumpCount"));
        let count = studio.project_search.hits.len();
        assert_eq!(count, 4);
        assert!(text.contains("4 matches"));
        assert_eq!(studio.project_search.hits.len(), count);
        studio.project_search.copied_results = true;
        studio.project_search.refresh();
        assert!(!studio.project_search.copied_results);
    }
    #[test]
    fn copied_search_results_explain_truncation_and_unknown_source_freshness() {
        let mut studio = execute_search_fixture();
        studio.search_project_text("PumpCount");
        studio.project_search.source_filter = SourceFilter::Execute;
        studio.project_search.refresh();
        studio.project_search.truncated = true;
        let text = studio.project_search.results_text(&[], "Local project");
        assert!(text.contains("Execute blocks"));
        assert!(text.contains("first 2000"));
        assert!(text.contains("Source status unavailable; refresh before navigation"));
    }
    #[test]
    fn clearing_filters_restores_results_without_changing_query_modes_or_history() {
        let mut studio = execute_search_fixture();
        studio.begin_project_search();
        let search = &mut studio.project_search;
        search.query = "PumpC[a-z]+".into();
        search.regex = true;
        search.sensitive = true;
        search.whole = true;
        search.code_only = true;
        search.declarations_only = true;
        search.active_only = true;
        search.owner = Some(99);
        search.file_filter = "Missing".into();
        search.source_filter = SourceFilter::Execute;
        search.history = vec!["Previous".into()];
        search.refresh();
        assert!(search.hits.is_empty());
        assert!(search.has_filters());
        let documents = search.documents.len();
        search.clear_filters();
        assert_eq!(search.hits.len(), 4);
        assert!(!search.has_filters());
        assert_eq!(search.query, "PumpC[a-z]+");
        assert!(search.regex && search.sensitive && search.whole);
        assert_eq!(search.history, vec!["Previous"]);
        assert_eq!(search.documents.len(), documents);
    }
    #[test]
    fn search_scope_explains_selected_device_source_type_and_text_filters() {
        let mut search = Search::default();
        assert_eq!(
            search.scope_label("WAGO test"),
            "Search area: All devices · All source types"
        );
        search.active_only = true;
        search.source_filter = SourceFilter::Execute;
        search.code_only = true;
        search.file_filter = "Calculate".into();
        let label = search.scope_label("WAGO test");
        assert!(label.contains("WAGO test · Execute blocks"));
        assert!(label.contains("Code only"));
        assert!(label.contains("Name contains: Calculate"));
        assert!(!label.contains("All devices"));
        search.clear_filters();
        assert_eq!(
            search.scope_label("WAGO test"),
            "Search area: All devices · All source types"
        );
    }
    #[test]
    fn source_type_filters_distinguish_st_declarations_and_execute_bodies() {
        let mut studio = execute_search_fixture();
        studio.source = "PROGRAM Main VAR PumpCount:INT; END_VAR PumpCount:=1; END_PROGRAM".into();
        studio.objects[0].declarations = "VAR PumpCount:INT; END_VAR".into();
        studio.search_project_text("PumpCount");
        for (kind, count) in [
            (SourceFilter::All, 7),
            (SourceFilter::St, 2),
            (SourceFilter::Declarations, 1),
            (SourceFilter::Execute, 4),
        ] {
            studio.project_search.source_filter = kind;
            studio.project_search.refresh();
            assert_eq!(studio.project_search.hits.len(), count, "{}", kind.label());
            assert!(studio
                .project_search
                .hits
                .iter()
                .all(|hit| kind.accepts(&studio.project_search.documents[hit.document].target)));
        }
        studio.project_search.source_filter = SourceFilter::Execute;
        studio.project_search.code_only = true;
        studio.project_search.refresh();
        assert_eq!(studio.project_search.hits.len(), 2);
        studio.project_search.declarations_only = true;
        studio.project_search.refresh();
        assert!(studio.project_search.hits.is_empty());
    }
    #[test]
    fn project_search_navigates_between_st_and_execute_after_block_reordering() {
        let mut studio = execute_search_fixture();
        studio.source = "PROGRAM Main VAR PumpCount:INT; END_VAR PumpCount:=1; END_PROGRAM".into();
        studio.search_project_text("PumpCount");
        let hit = studio
            .project_search
            .hits
            .iter()
            .find(|hit| {
                matches!(
                    studio.project_search.documents[hit.document].target,
                    Target::Execute { .. }
                )
            })
            .unwrap()
            .clone();
        let doc = studio.project_search.documents[hit.document].clone();
        studio.objects[0].fbd.document.networks[0]
            .graph
            .blocks
            .swap(0, 1);
        assert!(studio.project_search_document_current(&doc));
        assert!(studio.reveal_project_search_hit(&doc, &hit));
        studio.project_search.open = false;
        studio.project_search.navigation_ready = true;
        studio.project_search.selected = 0;
        studio.navigate_project_search(true);
        assert!(matches!(studio.active, Tab::Object(0)));
        studio.navigate_project_search(false);
        assert!(matches!(studio.active, Tab::Main));
        assert_eq!(studio.project_search.selected, 0);
    }
    #[test]
    fn execute_code_search_filters_and_navigates_to_the_original_block() {
        let mut studio = execute_search_fixture();
        studio.search_project_text("PumpCount");
        assert_eq!(studio.project_search.hits.len(), 4);
        studio.project_search.code_only = true;
        studio.project_search.whole = true;
        studio.project_search.refresh();
        assert_eq!(studio.project_search.hits.len(), 2);
        let hit = studio.project_search.hits[0].clone();
        let doc = studio.project_search.documents[hit.document].clone();
        assert!(doc.label.contains("Calculate (Execute)"));
        assert_eq!(
            doc.source
                .chars()
                .skip(hit.range.start)
                .take(hit.range.len())
                .collect::<String>(),
            "PumpCount"
        );
        assert!(studio.reveal_project_search_hit(&doc, &hit));
        assert!(matches!(studio.active, Tab::Object(0)));
        let network = &studio.objects[0].fbd.document.networks[0];
        assert_eq!(
            studio.objects[0].fbd.selected_block(),
            Some((network.id, network.graph.blocks[1].id))
        );
        studio.project_search.declarations_only = true;
        studio.project_search.refresh();
        assert!(studio.project_search.hits.is_empty());
    }
    #[test]
    fn execute_search_rejects_changed_code_names_kind_owner_and_removed_targets() {
        for change in 0..7 {
            let mut studio = execute_search_fixture();
            studio.search_project_text("PumpCount");
            let hit = studio.project_search.hits[0].clone();
            let doc = studio.project_search.documents[hit.document].clone();
            match change {
                0 => studio.objects[0].fbd.document.networks[0].graph.blocks[1]
                    .execute_code
                    .push_str(" // edit"),
                1 => studio.objects[0].name = "Renamed".into(),
                2 => studio.objects[0].fbd.document.networks[0].name = "Renamed".into(),
                3 => {
                    studio.objects[0].fbd.document.networks[0].graph.blocks[1].name =
                        "Renamed".into()
                }
                4 => {
                    studio.objects[0].fbd.document.networks[0].graph.blocks[1].kind =
                        crate::fbd::BlockKind::And
                }
                5 => studio.objects[0].owner = Some(99),
                _ => {
                    studio.objects.clear();
                }
            }
            assert!(!studio.project_search_document_current(&doc), "{change}");
            assert!(!studio.reveal_project_search_hit(&doc, &hit), "{change}");
        }
    }
    #[test]
    fn execute_search_regex_and_file_filters_reuse_existing_search_rules() {
        let mut studio = execute_search_fixture();
        studio.search_project_text("PumpCount");
        studio.project_search.regex = true;
        studio.project_search.query = "PumpC[a-z]+".into();
        studio.project_search.file_filter = "Calculate".into();
        studio.project_search.refresh();
        assert_eq!(studio.project_search.hits.len(), 4);
        studio.project_search.file_filter = "MissingBlock".into();
        studio.project_search.refresh();
        assert!(studio.project_search.hits.is_empty());
    }
    #[test]
    fn current_search_sources_detect_edits_renames_removal_and_refresh() {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main VAR Signal:BOOL; END_VAR END_PROGRAM".into();
        studio.objects.push(objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        studio.begin_project_search();
        let main = studio
            .project_search
            .documents
            .iter()
            .find(|d| matches!(d.target, Target::Main(None)))
            .unwrap()
            .clone();
        let diagram = studio
            .project_search
            .documents
            .iter()
            .find(|d| matches!(d.target, Target::Object { index: 0, .. }))
            .unwrap()
            .clone();
        assert!(studio.project_search_document_current(&main));
        assert!(studio.project_search_document_current(&diagram));
        studio.source.push_str("\n// edit");
        assert!(!studio.project_search_document_current(&main));
        assert!(studio.project_search_document_current(&diagram));
        studio.objects[0].name = "Renamed".into();
        assert!(!studio.project_search_document_current(&diagram));
        studio.begin_project_search();
        assert!(studio
            .project_search
            .documents
            .iter()
            .all(|d| studio.project_search_document_current(d)));
        studio.objects.clear();
        assert!(studio
            .project_search
            .documents
            .iter()
            .any(|d| !studio.project_search_document_current(d)));
    }
    #[test]
    fn declaration_name_request_sets_filters_and_rejects_stale_snapshot() {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.active = Tab::Main;
        studio.objects.clear();
        studio.source = "PROGRAM Main VAR Lamp:BOOL; END_VAR Lamp := TRUE; END_PROGRAM".into();
        studio.editor.project_search_request = Some(Request {
            snapshot: studio.source.clone(),
            name: "Lamp".into(),
            declarations_only: true,
        });
        studio.project_search_requests();
        assert!(studio.project_search.open && studio.project_search.declarations_only);
        assert!(studio.project_search.whole && studio.project_search.code_only);
        assert_eq!(studio.project_search.hits.len(), 1);
        assert_eq!(studio.project_search.hits[0].range, 17..21);
        studio.project_search.open = false;
        studio.editor.project_search_request = Some(Request {
            snapshot: "stale".into(),
            name: "Other".into(),
            declarations_only: false,
        });
        studio.project_search_requests();
        assert!(!studio.project_search.open);
        assert_eq!(studio.project_search.query, "Lamp");
        assert!(studio.project_search.declarations_only);
    }
    #[test]
    fn declaration_search_spans_sources_and_excludes_uses_types_comments_and_strings() {
        let sources = [
            ("Main", "// ø Signal\r\nPROGRAM Main VAR Signal, Other:BOOL; END_VAR Signal := TRUE; END_PROGRAM"),
            ("GVL", "VAR_GLOBAL Signal:BOOL; Message:STRING := 'Signal'; END_VAR"),
            ("Types", "TYPE Signal:STRUCT SignalField:BOOL; END_STRUCT Mode:(SignalMode,IdleMode); END_TYPE"),
            ("FBD declarations", "VAR Signal:Signal; END_VAR // Signal"),
        ];
        let mut search = Search {
            query: "Signal".into(),
            declarations_only: true,
            documents: sources
                .into_iter()
                .map(|(label, source)| Document {
                    target: Target::Main(None),
                    owner: None,
                    label: label.into(),
                    source: Arc::from(source),
                })
                .collect(),
            ..Default::default()
        };
        search.refresh();
        assert_eq!(
            search.hits.iter().map(|h| h.document).collect::<Vec<_>>(),
            vec![0, 1, 2, 2, 2, 3]
        );
        assert_eq!((search.hits[0].line, search.hits[0].column), (2, 18));
        for hit in &search.hits {
            assert_eq!(
                search.documents[hit.document]
                    .source
                    .chars()
                    .skip(hit.range.start)
                    .take(hit.range.len())
                    .collect::<String>(),
                "Signal"
            );
        }
        search.whole = true;
        search.refresh();
        assert_eq!(search.hits.len(), 4);
        search.regex = true;
        search.query = "Signal(?:Field|Mode)?".into();
        search.refresh();
        assert_eq!(search.hits.len(), 6);
        search.query = "Signal.*BOOL".into();
        search.refresh();
        assert!(search.hits.is_empty());
    }
    #[test]
    fn regex_examples_are_valid_and_preserve_code_filter() {
        let source = "Motor1 := TRUE; Pump20 := FALSE; MotorAlarm := TRUE; // Pump30";
        let mut search = Search {
            code_only: true,
            whole: true,
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from(source),
            }],
            ..Default::default()
        };
        for (index, expected) in [(0, 2), (1, 1), (2, 3)] {
            search.use_regex_example(index);
            assert!(search.regex && search.code_only && !search.whole);
            assert!(search.message.is_empty());
            assert_eq!(search.hits.len(), expected);
        }
    }
    #[test]
    fn zero_length_notice_is_reported_and_cleared_on_next_search() {
        let mut search = Search {
            regex: true,
            query: "^|Lamp".into(),
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from(" Lamp := TRUE;\n"),
            }],
            ..Default::default()
        };
        search.refresh();
        assert!(search.ignored_empty);
        assert_eq!(search.hits.len(), 1);
        search.query = "Lamp".into();
        search.refresh();
        assert!(!search.ignored_empty);
        assert_eq!(search.hits.len(), 1);
        search.query = "[".into();
        search.refresh();
        assert!(!search.ignored_empty);
        assert!(search.message.starts_with("Invalid regular expression:"));
    }
    #[test]
    fn regex_search_preserves_unicode_positions_and_applies_existing_filters() {
        let source = "// Måling1\r\nMåling1 := TRUE;\r\nMåling20 := FALSE;\r\nOtherMåling3 := TRUE;\r\nText := 'Måling4';";
        let mut search = Search {
            query: "Måling[0-9]+".into(),
            regex: true,
            code_only: true,
            whole: true,
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from(source),
            }],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 2);
        assert_eq!((search.hits[0].line, search.hits[0].column), (2, 1));
        for (hit, expected) in search.hits.iter().zip(["Måling1", "Måling20"]) {
            assert_eq!(
                source
                    .chars()
                    .skip(hit.range.start)
                    .take(hit.range.len())
                    .collect::<String>(),
                expected
            );
        }
        search.query = "^Måling[0-9]+ := (TRUE|FALSE);$".into();
        search.refresh();
        assert_eq!(search.hits.len(), 2);
        search.query = "^".into();
        search.refresh();
        assert!(search.hits.is_empty());
        search.query = "[".into();
        search.refresh();
        assert!(search.hits.is_empty());
        assert!(search.message.starts_with("Invalid regular expression:"));
        search.query = "måling[0-9]+".into();
        search.sensitive = true;
        search.refresh();
        assert!(search.hits.is_empty());
        assert!(search.message.is_empty());
    }
    #[test]
    fn literal_search_does_not_interpret_regex_punctuation() {
        let mut search = Search {
            query: "Lamp[1]".into(),
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from("Lamp[1] := Lamp1;"),
            }],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].range, 0..7);
        search.regex = true;
        search.refresh();
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].range, 11..16);
    }
    #[test]
    fn symbol_name_request_enables_precise_text_filters_and_rejects_stale_source() {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.active = Tab::Main;
        studio.objects.clear();
        studio.source = "Lamp := TRUE; LampExtra := FALSE; // Lamp\nMessage := 'Lamp';".into();
        studio.project_search.declarations_only = true;
        studio.project_search.source_filter = SourceFilter::Execute;
        studio.editor.project_search_request = Some(Request {
            snapshot: studio.source.clone(),
            name: "Lamp".into(),
            declarations_only: false,
        });
        studio.project_search_requests();
        assert!(studio.project_search.open);
        assert!(studio.project_search.whole && studio.project_search.code_only);
        assert!(!studio.project_search.declarations_only);
        assert!(studio.project_search.source_filter == SourceFilter::All);
        assert_eq!(studio.project_search.query, "Lamp");
        assert_eq!(studio.project_search.hits.len(), 1);
        assert_eq!(studio.project_search.hits[0].range, 0..4);
        studio.project_search.open = false;
        studio.editor.project_search_request = Some(Request {
            snapshot: "old source".into(),
            name: "Other".into(),
            declarations_only: true,
        });
        studio.project_search_requests();
        assert!(!studio.project_search.open);
        assert_eq!(studio.project_search.query, "Lamp");
    }
    #[test]
    fn code_only_search_excludes_nested_comments_and_escaped_strings_with_unicode_offsets() {
        let source = "// Måling Motor\r\n(* Motor (* Motor *) *)\r\nMotor := 'Motor$'Motor'; // Motor\r\nMessage := \"Motor\";\r\nMotor := TRUE;";
        let mut search = Search {
            query: "Motor".into(),
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from(source),
            }],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 9);
        search.code_only = true;
        search.refresh();
        assert_eq!(search.hits.len(), 2);
        assert_eq!((search.hits[0].line, search.hits[0].column), (3, 1));
        assert_eq!((search.hits[1].line, search.hits[1].column), (5, 1));
        for hit in &search.hits {
            assert_eq!(
                source
                    .chars()
                    .skip(hit.range.start)
                    .take(hit.range.len())
                    .collect::<String>(),
                "Motor"
            );
        }
        search.query = "'; // Motor".into();
        search.refresh();
        assert!(search.hits.is_empty());
        search.code_only = false;
        search.refresh();
        assert_eq!(search.hits.len(), 1);
    }
    #[test]
    fn code_only_search_treats_unfinished_comments_and_strings_as_noncode() {
        for source in ["Flag := TRUE; (* Flag", "Flag := 'Flag", "Flag := \"Flag"] {
            let mut search = Search {
                query: "Flag".into(),
                code_only: true,
                documents: vec![Document {
                    target: Target::Main(None),
                    owner: None,
                    label: "Main".into(),
                    source: Arc::from(source),
                }],
                ..Default::default()
            };
            search.refresh();
            assert_eq!(search.hits.len(), 1);
            assert_eq!(search.hits[0].range, 0..4);
        }
    }
    #[test]
    fn project_match_navigation_wraps_across_sources_and_rejects_stale_targets() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main // Needle\nEND_PROGRAM".into();
        studio.objects.clear();
        let mut object = objects::Object::new(
            None,
            "Signals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        object.source = "VAR_GLOBAL Needle:BOOL; END_VAR".into();
        studio.objects.push(object);
        studio.search_project_text("Needle");
        studio.project_search.open = false;
        studio.project_search.navigation_ready = true;
        let before = studio.project_text();
        let ctx = egui::Context::default();
        let press = |studio: &mut Studio, modifiers| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events: vec![egui::Event::Key {
                        key: egui::Key::F3,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |ctx| studio.project_search_shortcuts(ctx),
            );
        };
        press(&mut studio, egui::Modifiers::NONE);
        assert_eq!(studio.project_search.selected, 0);
        press(&mut studio, egui::Modifiers::ALT);
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.project_search.selected, 1);
        studio.navigate_project_search(false);
        assert_eq!(studio.active, Tab::Main);
        assert_eq!(studio.project_search.selected, 0);
        studio.navigate_project_search(true);
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.project_text(), before);
        studio.source.push_str(" // changed");
        studio.navigate_project_search(false);
        assert_eq!(studio.active, Tab::Object(0));
        assert!(studio.project_search.open);
        assert!(!studio.can_navigate_project_search());
        assert!(studio.project_search.message.contains("Refresh sources"));
        assert_eq!(studio.project_search.query, "Needle");
    }
    #[test]
    fn result_context_includes_location_neighbor_lines_and_far_right_match() {
        let document = Document {
            target: Target::Main(None),
            owner: None,
            label: "PLC / Main".into(),
            source: Arc::from(format!("before\n{}Måling\nafter", "x".repeat(400))),
        };
        let hit = Hit {
            document: 0,
            range: 407..413,
            line: 2,
            column: 401,
            preview: String::new(),
            highlight: 0..0,
        };
        let context = hit.context(&document);
        assert!(context.contains("PLC / Main · 2:401"));
        assert!(context.contains("before"));
        assert!(context.contains("after"));
        assert!(context.contains(">    2"));
        assert!(context.contains("Måling"));
        assert!(context.chars().count() < 300);
    }
    #[test]
    fn selected_editor_text_seeds_search_but_explicit_queries_take_priority() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR Måling:BOOL; END_VAR\nEND_PROGRAM".into();
        studio.active = Tab::Main;
        let ctx = egui::Context::default();
        let start = studio.source.find("Main").unwrap();
        studio.editor.reveal(start..start + 4);
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                studio
                    .editor
                    .show(ui, &mut studio.source, st_language::Dialect::default());
            });
        });
        studio.begin_project_search();
        assert_eq!(studio.project_search.query, "Main");
        studio.search_project_text("BOOL");
        assert_eq!(studio.project_search.query, "BOOL");
    }
    #[test]
    fn recent_searches_are_unique_bounded_and_most_recent_first() {
        let mut search = Search::default();
        search.remember_query();
        assert!(search.history.is_empty());
        for index in 0..12 {
            search.query = format!("Signal{index}");
            search.remember_query();
        }
        assert_eq!(search.history.len(), 10);
        assert_eq!(search.history[0], "Signal11");
        search.query = "Signal5".into();
        search.remember_query();
        assert_eq!(search.history[0], "Signal5");
        assert_eq!(search.history.iter().filter(|q| *q == "Signal5").count(), 1);
        assert_eq!(search.history.len(), 10);
    }
    #[test]
    fn project_search_matches_unicode_case_whole_words_and_crlf_locations() {
        let mut search = Search {
            query: "Motor".into(),
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from("// Måling\r\nMotor := motor + MotorSpeed;"),
            }],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 3);
        assert_eq!((search.hits[0].line, search.hits[0].column), (2, 1));
        search.whole = true;
        search.refresh();
        assert_eq!(search.hits.len(), 2);
        search.sensitive = true;
        search.refresh();
        assert_eq!(search.hits.len(), 1);
        let hit = &search.hits[0];
        assert_eq!(
            search.documents[0]
                .source
                .chars()
                .skip(hit.range.start)
                .take(hit.range.len())
                .collect::<String>(),
            "Motor"
        );
    }
    #[test]
    fn search_navigates_declarations_and_rejects_changed_source() {
        let mut studio = Studio::new();
        studio.objects.clear();
        studio.objects.push(objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        ));
        studio.project_search.query = "Enable".into();
        studio.begin_project_search();
        let hit = studio
            .project_search
            .hits
            .iter()
            .find(|hit| {
                matches!(
                    studio.project_search.documents[hit.document].target,
                    Target::Object {
                        declarations: true,
                        ..
                    }
                )
            })
            .unwrap()
            .clone();
        let document = studio.project_search.documents[hit.document].clone();
        let original = studio.objects[0].declarations.clone();
        assert!(studio.reveal_project_search_hit(&document, &hit));
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.objects[0].declarations, original);
        studio.objects[0].declarations.push_str("\n// changed");
        assert!(!studio.reveal_project_search_hit(&document, &hit));
    }
    #[test]
    fn project_search_limits_result_count() {
        let mut search = Search {
            query: "a".into(),
            documents: vec![Document {
                target: Target::Main(None),
                owner: None,
                label: "Main".into(),
                source: Arc::from("a".repeat(3000)),
            }],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 2000);
        assert!(search.truncated);
    }
    #[test]
    fn project_search_can_filter_by_device_and_source_name() {
        let mut search = Search {
            query: "Flag".into(),
            owner: None,
            documents: vec![
                Document {
                    target: Target::Main(None),
                    owner: None,
                    label: "Local / Main".into(),
                    source: Arc::from("Flag"),
                },
                Document {
                    target: Target::Main(Some(42)),
                    owner: Some(42),
                    label: "PLC / Signals".into(),
                    source: Arc::from("Flag"),
                },
            ],
            ..Default::default()
        };
        search.refresh();
        assert_eq!(search.hits.len(), 2);
        search.active_only = true;
        search.refresh();
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].document, 0);
        search.active_only = false;
        search.file_filter = "signals".into();
        search.refresh();
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].document, 1);
    }
    #[test]
    fn preview_keeps_far_right_unicode_match_visible_and_highlighted() {
        let line = format!("{}Måling{}", "x".repeat(500), "y".repeat(400));
        let (text, highlight) = preview(&line, 501, 6);
        assert!(text.starts_with('…'));
        assert!(text.ends_with('…'));
        assert!(text.chars().count() < 200);
        assert_eq!(
            text.chars()
                .skip(highlight.start)
                .take(highlight.len())
                .collect::<String>(),
            "Måling"
        );
        let (text, highlight) = preview("Counter", 1, 7);
        assert_eq!(text, "Counter");
        assert_eq!(highlight, 0..7);
    }
    #[test]
    fn search_keyboard_selects_and_opens_a_result_in_another_source() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\n// Needle\nEND_PROGRAM".into();
        studio.objects.clear();
        let mut object = objects::Object::new(
            None,
            "Signals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        object.source = "VAR_GLOBAL\nNeedle:BOOL;\nEND_VAR".into();
        studio.objects.push(object);
        studio.search_project_text("Needle");
        assert_eq!(studio.project_search.hits.len(), 2);
        let before = studio.project_text();
        let ctx = egui::Context::default();
        let render = |studio: &mut Studio, events| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| studio.project_search_dialog(ctx),
            );
        };
        render(&mut studio, vec![]);
        render(&mut studio, vec![]);
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        render(&mut studio, vec![key(egui::Key::ArrowDown)]);
        assert_eq!(studio.project_search.selected, 1);
        render(&mut studio, vec![key(egui::Key::Enter)]);
        assert!(!studio.project_search.open);
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.project_text(), before);
    }
}
