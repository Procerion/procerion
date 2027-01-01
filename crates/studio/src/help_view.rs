//! The help window: IEC 61131-3 pages from `procerion-help`, opened with F1 from the ST editor
//! (the selected completion or the word at the cursor) or from the Help menu. Examples can be
//! inserted into the active ST editor.
use eframe::egui;
use procerion_help::{Block, Example, Page, Span};

/// What the user asked to insert from the help.
#[derive(Clone, Debug, PartialEq)]
pub struct Insert {
    pub example: Example,
}

#[derive(Default)]
pub struct HelpWindow {
    pub open: bool,
    page: Option<&'static str>,
    query: String,
    back: Vec<&'static str>,
    /// A block of the project or one of its libraries, shown instead of `page`.
    block: Option<BlockHelp>,
    /// The extensions (id and version) whose help was loaded last.
    loaded_extensions: Option<String>,
}

/// Most files and bytes read from one extension's `help/` folder.
const EXTENSION_FILES: usize = 500;
const EXTENSION_FILE_BYTES: u64 = 256 * 1024;

/// The help files of an extension: `help/<language>/*.md` and `help/examples/*.st` next to
/// its `package.toml`, as (name in the help layout, text).
pub fn extension_files(directory: &std::path::Path) -> Vec<(String, String)> {
    let root = directory.join("help");
    let mut files = Vec::new();
    for folder in procerion_help::LANGUAGES
        .iter()
        .copied()
        .chain(["examples"])
    {
        let Ok(entries) = std::fs::read_dir(root.join(folder)) else {
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            if files.len() >= EXTENSION_FILES {
                return files;
            }
            let small_file = entry
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= EXTENSION_FILE_BYTES);
            if !small_file {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(entry.path()) {
                files.push((
                    format!("{folder}/{}", entry.file_name().to_string_lossy()),
                    text,
                ));
            }
        }
    }
    files
}

/// Help for a block from the project or a library: the comment at the top of its source and
/// its interface.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockHelp {
    pub name: String,
    /// For example "Function block · library wago-serial 0.1.0".
    pub origin: String,
    pub comment: String,
    pub interface: String,
}

impl BlockHelp {
    /// From a POU source: the leading `(* … *)` comment without a licence line, and the header
    /// with the VAR_INPUT, VAR_OUTPUT and VAR_IN_OUT sections.
    pub fn from_source(name: &str, origin: String, source: &str) -> Self {
        let text = source.trim_start().trim_start_matches('\u{feff}');
        let comment = text
            .strip_prefix("(*")
            .and_then(|rest| rest.split_once("*)").map(|(comment, _)| comment))
            .map(|comment| {
                let mut lines: Vec<&str> = comment.lines().map(str::trim).collect();
                if let Some(first) = lines.first_mut() {
                    if let Some((_, after)) = first.split_once("MIT.") {
                        *first = after.trim();
                    } else if first.contains("MIT") {
                        *first = "";
                    }
                }
                lines
                    .into_iter()
                    .skip_while(|l| l.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .trim()
                    .to_string()
            })
            .unwrap_or_default();
        let mut interface = Vec::new();
        let mut inside = false;
        for line in source.lines() {
            let upper = line.trim().to_ascii_uppercase();
            let word = upper.split_whitespace().next().unwrap_or("");
            if interface.is_empty() && matches!(word, "FUNCTION_BLOCK" | "FUNCTION" | "PROGRAM") {
                interface.push(line.trim_end().to_string());
            } else if matches!(word, "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT") {
                inside = true;
            }
            if inside {
                interface.push(line.trim_end().to_string());
                if word == "END_VAR" {
                    inside = false;
                }
            }
        }
        Self {
            name: name.to_string(),
            origin,
            comment,
            interface: interface.join("\n"),
        }
    }
}

impl HelpWindow {
    /// Opens the page for `word` (a keyword, type or standard block). Without a page the window
    /// opens with `word` as the search. Returns whether a page was found.
    pub fn open_word(&mut self, word: &str) -> bool {
        self.open = true;
        match procerion_help::find(word, crate::i18n::code()) {
            Some(page) => {
                self.go(page.id);
                true
            }
            None => {
                self.query = word.trim().to_string();
                false
            }
        }
    }

    /// Opens the window on the page `id`.
    pub fn open_page(&mut self, id: &str) {
        self.open = true;
        self.query.clear();
        if let Some(id) = procerion_help::ids().into_iter().find(|i| *i == id) {
            self.go(id);
        }
    }

    /// Opens the window on the contents (or the last page).
    pub fn show_contents(&mut self) {
        self.open = true;
    }

    /// Opens the window on a project or library block.
    pub fn open_block(&mut self, block: BlockHelp) {
        self.open = true;
        self.block = Some(block);
    }

    fn go(&mut self, id: &'static str) {
        self.block = None;
        if let Some(current) = self.page.filter(|c| *c != id) {
            self.back.push(current);
        }
        self.page = Some(id);
    }

    #[cfg(test)]
    pub fn page(&self) -> Option<&'static str> {
        self.page
    }

    /// Draws the window. Returns an example the user chose to insert.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Insert> {
        if !self.open {
            return None;
        }
        let language = crate::i18n::code();
        let mut open = self.open;
        let mut insert = None;
        let mut target: Option<&'static str> = None;
        egui::Window::new(crate::i18n::tr("Hjelp"))
            .id(egui::Id::unique("procerion-help"))
            .open(&mut open)
            .default_size([820.0, 560.0])
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                // Two columns with their own scroll areas; panels inside a window would grow
                // past its frame.
                let height = ui.available_height().max(320.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(230.0);
                        ui.add(
                            crate::theme::field(&mut self.query)
                                .hint_text(crate::theme::hint(crate::i18n::tr("Søk i hjelpen")))
                                .desired_width(f32::INFINITY),
                        );
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical()
                            .id_salt("help-list")
                            .max_height(height - 30.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let pages = procerion_help::search(&self.query, language);
                                if pages.is_empty() {
                                    ui.weak(crate::i18n::tr("Ingen treff."));
                                }
                                let mut category = String::new();
                                for page in pages {
                                    if self.query.trim().is_empty() && page.category != category {
                                        category = page.category.clone();
                                        ui.add_space(4.0);
                                        ui.label(
                                            egui::RichText::new(procerion_help::category_name(
                                                &category, language,
                                            ))
                                            .strong()
                                            .color(crate::theme::muted()),
                                        );
                                    }
                                    if ui
                                        .selectable_label(self.page == Some(page.id), &page.title)
                                        .on_hover_text(&page.summary)
                                        .clicked()
                                    {
                                        target = Some(page.id);
                                    }
                                }
                            });
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let page = self.page.and_then(|id| procerion_help::page(id, language));
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    !self.back.is_empty() || self.block.is_some(),
                                    egui::Button::new(crate::i18n::tr("← Tilbake")),
                                )
                                .clicked()
                                // A block page goes back to the page under it.
                                && self.block.take().is_none()
                            {
                                if let Some(previous) = self.back.pop() {
                                    self.page = Some(previous);
                                }
                            }
                            if ui
                                .add_enabled(
                                    self.page.is_some(),
                                    egui::Button::new(crate::i18n::tr("Innhold")),
                                )
                                .clicked()
                            {
                                if let Some(current) = self.page.take() {
                                    self.back.push(current);
                                }
                            }
                            if let Some(page) = &page {
                                if page.language != language {
                                    ui.weak(crate::i18n::tr(
                                        "Siden finnes ikke på valgt språk ennå.",
                                    ));
                                }
                            }
                        });
                        ui.separator();
                        egui::ScrollArea::vertical()
                            .id_salt("help-page")
                            .max_height(height - 40.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| match (&self.block, &page) {
                                (Some(block), _) => block_ui(ui, block),
                                (None, page) => match page {
                                    Some(page) => {
                                        if let Some(chosen) = page_ui(ui, page, &mut target) {
                                            insert = Some(Insert { example: chosen });
                                        }
                                    }
                                    None => contents_ui(ui, language, &mut target),
                                },
                            });
                    });
                });
            });
        if let Some(id) = target {
            self.go(id);
        }
        self.open = open;
        insert
    }
}

fn block_ui(ui: &mut egui::Ui, block: &BlockHelp) {
    ui.heading(&block.name);
    ui.weak(&block.origin);
    ui.add_space(6.0);
    if block.comment.is_empty() {
        ui.weak(crate::i18n::tr(
            "Blokken har ingen kommentar øverst i kilden. Skriv en (* … *) foran deklarasjonen, så vises den her.",
        ));
    } else {
        ui.label(&block.comment);
    }
    if !block.interface.is_empty() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(crate::i18n::tr("Grensesnitt"))
                .strong()
                .size(15.0),
        );
        code_ui(ui, &block.interface);
    }
}

fn contents_ui(ui: &mut egui::Ui, language: &str, target: &mut Option<&'static str>) {
    ui.heading(crate::i18n::tr("Hjelp for strukturert tekst (IEC 61131-3)"));
    ui.label(crate::i18n::tr(
        "Velg et emne til venstre, eller trykk F1 i ST-editoren på et nøkkelord, en datatype eller en standardblokk.",
    ));
    for (category, _) in procerion_help::categories() {
        ui.add_space(8.0);
        ui.strong(procerion_help::category_name(&category, language));
        for page in procerion_help::pages(language)
            .into_iter()
            .filter(|p| p.category == category)
        {
            ui.horizontal_wrapped(|ui| {
                let title = egui::RichText::new(&page.title).color(crate::theme::info());
                if ui.add(egui::Link::new(title)).clicked() {
                    *target = Some(page.id);
                }
                ui.weak(&page.summary);
            });
        }
    }
}

/// Draws a page. Returns an example whose Insert button was clicked.
fn page_ui(ui: &mut egui::Ui, page: &Page, target: &mut Option<&'static str>) -> Option<Example> {
    let mut chosen = None;
    ui.heading(&page.title);
    if let Some(origin) = procerion_help::origin(page.id) {
        ui.weak(crate::i18n::format("Fra utvidelsen {}", &[origin]));
    }
    ui.add_space(4.0);
    for block in procerion_help::blocks(page.body) {
        match block {
            Block::Heading { level, text } => {
                ui.add_space(8.0);
                let text = egui::RichText::new(text).strong();
                ui.label(if level <= 1 {
                    text.size(18.0)
                } else {
                    text.size(15.0)
                });
            }
            Block::Paragraph(text) => {
                spans_ui(ui, &text, target);
                ui.add_space(4.0);
            }
            Block::Bullet(text) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label("•");
                    spans_line(ui, &text, target);
                });
            }
            Block::Code(text) => code_ui(ui, &text),
            Block::Example(example) => {
                if let Some(declarations) = &example.declarations {
                    ui.weak(crate::i18n::tr("Deklarasjoner (legges i VAR-blokken):"));
                    code_ui(ui, declarations);
                    ui.weak(crate::i18n::tr("Kode (settes inn ved markøren):"));
                }
                code_ui(ui, &example.code);
                ui.horizontal(|ui| {
                    if ui
                        .button(crate::i18n::tr("Sett inn i editoren"))
                        .on_hover_text(crate::i18n::tr(
                            "Setter inn koden ved markøren i den aktive ST-editoren og legger manglende deklarasjoner i VAR-blokken. Angre fjerner alt.",
                        ))
                        .clicked()
                    {
                        chosen = Some(example.clone());
                    }
                    if !example.fields.is_empty() {
                        ui.weak(crate::i18n::format("Felt å fylle ut: {} · Tab hopper videre", &[&example.fields.join(", ")]));
                    }
                    if ui
                        .button(crate::i18n::tr("Kopier hele eksemplet"))
                        .on_hover_text(crate::i18n::tr("Kopierer eksemplet som et komplett program som kan bygges."))
                        .clicked()
                    {
                        ui.ctx().copy_text(procerion_help::strip_markers(example.source));
                    }
                });
                ui.add_space(6.0);
            }
        }
    }
    chosen
}

fn code_ui(ui: &mut egui::Ui, text: &str) {
    egui::Frame::new()
        .fill(crate::theme::panel())
        .stroke(egui::Stroke::new(
            1.0_f32,
            ui.visuals().widgets.noninteractive.bg_stroke.color,
        ))
        .inner_margin(egui::Margin::same(6))
        .corner_radius(4.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(egui::RichText::new(text).monospace())
                    .selectable(true)
                    .extend(),
            );
        });
    ui.add_space(4.0);
}

fn spans_ui(ui: &mut egui::Ui, text: &str, target: &mut Option<&'static str>) {
    ui.horizontal_wrapped(|ui| spans_line(ui, text, target));
}

fn spans_line(ui: &mut egui::Ui, text: &str, target: &mut Option<&'static str>) {
    ui.spacing_mut().item_spacing.x = 0.0;
    for span in procerion_help::spans(text) {
        match span {
            Span::Text(text) => {
                ui.label(text);
            }
            Span::Code(code) => {
                ui.label(
                    egui::RichText::new(code)
                        .monospace()
                        .color(crate::theme::accent()),
                );
            }
            Span::Link(id, label) => {
                // [[ID]] without its own text shows the page title ("Watch and force", not "WATCH").
                let label = if label == id {
                    procerion_help::page(&id, crate::i18n::code()).map_or(label, |page| page.title)
                } else {
                    label
                };
                let text = egui::RichText::new(label)
                    .color(crate::theme::info())
                    .underline();
                if ui.add(egui::Link::new(text)).clicked() {
                    *target = procerion_help::ids().into_iter().find(|i| *i == id);
                }
            }
        }
    }
}

fn request_id() -> egui::Id {
    egui::Id::unique("procerion-help-request")
}

/// Asks for the help page of `word` from anywhere in the UI (FBD, Ladder, properties); the
/// Studio opens it at the end of the frame.
pub fn request(ctx: &egui::Context, word: &str) {
    ctx.data_mut(|data| data.insert_temp(request_id(), word.to_string()));
}

fn take_request(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|data| data.remove_temp::<String>(request_id()))
}

/// Adds the help title and summary for `word` to a widget's tooltip; F1 while it is hovered
/// opens the page. Without a page the response is returned as it is.
pub fn hover(response: egui::Response, word: &str) -> egui::Response {
    let Some(page) = procerion_help::find(word, crate::i18n::code()) else {
        return response;
    };
    if response.hovered()
        && response
            .ctx
            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1))
    {
        request(&response.ctx, word);
    }
    let tip = |ui: &mut egui::Ui| {
        ui.set_max_width(380.0);
        ui.strong(&page.title);
        ui.label(&page.summary);
        ui.weak(crate::i18n::tr("F1: hjelp med syntaks og eksempler"));
    };
    response.on_hover_ui(tip).on_disabled_hover_ui(tip)
}

/// The word (identifier or keyword) at or just before `caret` (a char index).
pub fn word_at(source: &str, caret: usize) -> Option<String> {
    let chars: Vec<char> = source.chars().collect();
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let caret = caret.min(chars.len());
    let mut start = caret;
    while start > 0 && is_word(chars[start - 1]) {
        start -= 1;
    }
    let mut end = caret;
    while end < chars.len() && is_word(chars[end]) {
        end += 1;
    }
    (start < end).then(|| chars[start..end].iter().collect())
}

/// `source` with `example` inserted at `caret` (a char index): the code on the caret's line if
/// it is blank, else on a new line below it, indented like that line; the declarations that are
/// not declared yet go into the first `VAR` block of the POU around the caret (a new one after
/// its header when it has none). Without a POU around the caret the whole example is inserted.
/// Returns the new source and the inserted code as a char range.
pub fn insert(source: &str, caret: usize, example: &Example) -> (String, std::ops::Range<usize>) {
    let eol = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let byte = |chars: usize| {
        source
            .char_indices()
            .nth(chars)
            .map_or(source.len(), |(i, _)| i)
    };
    let at = byte(caret);
    let header = pou_header(source, at);
    let code = match header {
        Some(_) => example.code.clone(),
        None => procerion_help::strip_markers(example.source)
            .trim()
            .to_string(),
    };
    let line_start = source[..at].rfind('\n').map_or(0, |i| i + 1);
    let line_end = source[at..].find('\n').map_or(source.len(), |i| at + i);
    let line = source[line_start..line_end].trim_end_matches('\r');
    let indent: String = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let body: String = code
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let prefix = if i == 0 || l.trim().is_empty() {
                ""
            } else {
                indent.as_str()
            };
            format!("{prefix}{l}")
        })
        .collect::<Vec<_>>()
        .join(eol);
    // Before a trailing `\r`, so CRLF line ends stay whole.
    let content_end = line_start + line.len();
    let (position, text, offset) = if line.trim().is_empty() {
        // Replace the blank line's content: the indentation stays in front.
        (line_start + indent.len(), body.clone(), 0)
    } else {
        (
            content_end,
            format!("{eol}{indent}{body}"),
            eol.len() + indent.len(),
        )
    };
    let mut result = String::with_capacity(source.len() + text.len() + 64);
    result.push_str(&source[..position]);
    let replaced_end = if line.trim().is_empty() {
        content_end
    } else {
        position
    };
    result.push_str(&text);
    result.push_str(&source[replaced_end..]);
    let mut code_start = position + offset;
    let mut code_end = position + text.len();
    if let (Some(header_end), Some(declarations)) = (header, &example.declarations) {
        let declared = crate::knx_setup::declared_names(&result[..code_start]);
        let missing: Vec<&str> = declarations
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .filter(|l| {
                let name = l
                    .split([':', ' '])
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase();
                !declared.contains(&name)
            })
            .collect();
        if !missing.is_empty() {
            let lines: String = missing.iter().map(|l| format!("    {l}{eol}")).collect();
            let (position, text) = match first_var_block(&result, header_end, code_start) {
                Some(after_var) => (after_var, lines),
                None => (header_end, format!("VAR{eol}{lines}END_VAR{eol}")),
            };
            result.insert_str(position, &text);
            if position <= code_start {
                code_start += text.len();
                code_end += text.len();
            }
        }
    }
    let chars = |bytes: usize| result[..bytes].chars().count();
    let range = chars(code_start)..chars(code_end);
    (result, range)
}

/// The fill-in fields of `example` (character ranges) after `insert` put it at `range` in `text`.
/// Outside a POU the whole example is inserted; the fields are searched from its code part.
pub fn fields(text: &str, range: &std::ops::Range<usize>, example: &Example) -> Vec<std::ops::Range<usize>> {
    let byte = |chars: usize| text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i);
    let (start, end) = (byte(range.start), byte(range.end));
    let inserted = &text[start..end];
    let first = example.code.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let from = start + inserted.find(first).filter(|_| !first.is_empty()).unwrap_or(0);
    let chars = |bytes: usize| text[..bytes].chars().count();
    procerion_help::field_ranges(&text[..end], from, &example.fields)
        .unwrap_or_default()
        .into_iter()
        .map(|r| chars(r.start)..chars(r.end))
        .collect()
}

/// The byte just after the header line (`PROGRAM Name`, `FUNCTION_BLOCK Name`, `FUNCTION Name : T`)
/// of the POU that contains `at`, if any.
fn pou_header(source: &str, at: usize) -> Option<usize> {
    let tokens = significant(source);
    let mut header = None;
    for token in &tokens {
        if token.bytes.start >= at {
            break;
        }
        let word = source[token.bytes.clone()].to_ascii_uppercase();
        match word.as_str() {
            "PROGRAM" | "FUNCTION_BLOCK" | "FUNCTION"
                if token.kind == st_language::Kind::Keyword =>
            {
                let end = source[token.bytes.end..]
                    .find('\n')
                    .map_or(source.len(), |n| token.bytes.end + n + 1);
                header = Some(end);
            }
            "END_PROGRAM" | "END_FUNCTION_BLOCK" | "END_FUNCTION" => header = None,
            _ => {}
        }
    }
    header
}

/// The byte after the line of the first plain `VAR` keyword between `from` and `to`.
fn first_var_block(source: &str, from: usize, to: usize) -> Option<usize> {
    significant(source)
        .into_iter()
        .filter(|t| t.bytes.start >= from && t.bytes.end <= to)
        .find(|t| {
            t.kind == st_language::Kind::Keyword
                && source[t.bytes.clone()].eq_ignore_ascii_case("VAR")
        })
        .filter(|t| {
            // Not `VAR CONSTANT` / `VAR RETAIN`: those cannot take ordinary variables.
            let rest = source[t.bytes.end..]
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            rest.is_empty() || rest.starts_with("(*") || rest.starts_with("//")
        })
        .map(|t| {
            source[t.bytes.end..]
                .find('\n')
                .map_or(source.len(), |n| t.bytes.end + n + 1)
        })
}

fn significant(source: &str) -> Vec<st_language::Token> {
    st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Comment | st_language::Kind::Whitespace
            )
        })
        .collect()
}

/// Tests that install extension help (globally) take this so they do not interleave.
#[cfg(test)]
pub(crate) static EXTENSION_HELP: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl crate::Studio {
    /// Loads the help pages of the installed extensions when the package list has changed.
    pub(crate) fn load_extension_help(&mut self) {
        let signature: String = self
            .runtimes
            .packages
            .iter()
            .map(|p| format!("{}@{};", p.id, p.version))
            .collect();
        if self.help.loaded_extensions.as_deref() == Some(signature.as_str()) {
            return;
        }
        let sets: Vec<(String, Vec<(String, String)>)> = self
            .runtimes
            .packages
            .iter()
            .map(|p| {
                (
                    p.name_in(crate::i18n::code()).to_string(),
                    extension_files(&p.directory),
                )
            })
            .filter(|(_, files)| !files.is_empty())
            .collect();
        #[cfg(test)]
        let _installing = EXTENSION_HELP.lock().unwrap_or_else(|e| e.into_inner());
        let problems = procerion_help::set_external(sets);
        if !problems.is_empty() {
            self.project_message =
                crate::i18n::format("Hjelp fra utvidelser: {}", &[&problems.join("; ")]);
        }
        self.help.loaded_extensions = Some(signature);
    }

    /// Help for a block of the active device's project or libraries named `word`.
    fn block_help(&self, word: &str) -> Option<BlockHelp> {
        let object = self.objects.iter().find(|o| {
            o.owner == self.active_device
                && o.kind != crate::objects::Kind::Gvl
                && o.name.eq_ignore_ascii_case(word.trim())
        })?;
        let kind = crate::i18n::tr(object.kind.label());
        let origin = match &object.library {
            Some(lock) => {
                crate::i18n::format("{} · bibliotek {} {}", &[kind, &lock.id, &lock.version])
            }
            None => crate::i18n::format("{} · i prosjektet", &[kind]),
        };
        Some(BlockHelp::from_source(&object.name, origin, &object.source))
    }

    /// F1 from the ST editors (or anywhere), the help window and inserting its examples into the
    /// active ST editor.
    pub(crate) fn help_requests(&mut self, ctx: &egui::Context) {
        self.load_extension_help();
        let request = match self.active {
            crate::Tab::Main => self.editor.help_request.take(),
            crate::Tab::Object(index) => self
                .objects
                .get_mut(index)
                .and_then(|object| object.editor.help_request.take()),
            _ => None,
        }
        .or_else(|| take_request(ctx));
        if let Some(word) = request {
            match self.block_help(&word) {
                Some(block) if procerion_help::find(&word, crate::i18n::code()).is_none() => {
                    self.help.open_block(block);
                }
                _ => {
                    self.help.open_word(&word);
                }
            }
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
            self.help.show_contents();
        }
        let Some(chosen) = self.help.show(ctx) else {
            return;
        };
        let message =
            crate::i18n::tr("Eksempel satt inn fra hjelpen. Angre fjerner det.").to_string();
        match self.active {
            crate::Tab::Main => {
                let (text, range) = insert(&self.source, self.editor.caret(), &chosen.example);
                let fields = fields(&text, &range, &chosen.example);
                self.editor
                    .apply_source_edit(self.source.clone(), text, range, message);
                self.editor.fill_in(fields);
            }
            crate::Tab::Object(index)
                if self
                    .objects
                    .get(index)
                    .is_some_and(|o| o.language == crate::objects::Language::St) =>
            {
                let object = &mut self.objects[index];
                let (text, range) = insert(&object.source, object.editor.caret(), &chosen.example);
                let fields = fields(&text, &range, &chosen.example);
                object
                    .editor
                    .apply_source_edit(object.source.clone(), text, range, message);
                object.editor.fill_in(fields);
            }
            _ => {
                self.project_message = crate::i18n::tr(
                    "Åpne en ST-editor først, og plasser markøren der eksemplet skal stå.",
                )
                .into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_block_shows_its_comment_without_the_licence_and_its_interface() {
        let source = "(* Procerion WAGO Serial 0.1.0 / MIT\n   FB_SERIAL for a 6-byte module.\n   Layout: 0 or 1. *)\nFUNCTION_BLOCK FB_SERIAL_6\nVAR_IN_OUT\n    Inputs : ARRAY[0..5] OF BYTE;\nEND_VAR\nVAR_INPUT\n    Enable : BOOL;\nEND_VAR\nVAR\n    Hidden : INT;\nEND_VAR\nHidden := 1;\nEND_FUNCTION_BLOCK\n";
        let block = BlockHelp::from_source("FB_SERIAL_6", "lib".into(), source);
        assert_eq!(
            block.comment,
            "FB_SERIAL for a 6-byte module.\nLayout: 0 or 1."
        );
        assert_eq!(
            block.interface,
            "FUNCTION_BLOCK FB_SERIAL_6\nVAR_IN_OUT\n    Inputs : ARRAY[0..5] OF BYTE;\nEND_VAR\nVAR_INPUT\n    Enable : BOOL;\nEND_VAR"
        );
        let plain = BlockHelp::from_source(
            "FB_Permit",
            "p".into(),
            "FUNCTION_BLOCK FB_Permit\nEND_FUNCTION_BLOCK",
        );
        assert!(plain.comment.is_empty());
        let mut help = HelpWindow::default();
        help.open_block(block);
        assert!(help.open && help.block.is_some());
        help.open_word("TON");
        assert!(help.block.is_none());
    }

    #[test]
    fn extension_help_is_read_from_the_package_help_folder() {
        let dir = std::env::temp_dir().join(format!("procerion-help-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("help/en")).unwrap();
        std::fs::create_dir_all(dir.join("help/examples")).unwrap();
        std::fs::create_dir_all(dir.join("help/en/nested")).unwrap();
        std::fs::write(dir.join("help/en/PKG.md"), "page").unwrap();
        std::fs::write(dir.join("help/examples/PKG.st"), "code").unwrap();
        std::fs::write(dir.join("help/notes.txt"), "ignored").unwrap();
        let files = extension_files(&dir);
        assert_eq!(
            files,
            vec![
                ("en/PKG.md".to_string(), "page".to_string()),
                ("examples/PKG.st".to_string(), "code".to_string()),
            ]
        );
        assert!(extension_files(&dir.join("missing")).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_shipped_extension_help_pages_are_valid() {
        let _installing = super::EXTENSION_HELP.lock().unwrap_or_else(|e| e.into_inner());
        let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&packages);
        let sets: Vec<_> = catalog
            .packages
            .iter()
            .map(|p| (p.name.clone(), extension_files(&p.directory)))
            .filter(|(_, files)| !files.is_empty())
            .collect();
        assert!(sets.iter().any(|(name, _)| name == "Procerion Runtime"));
        let problems = procerion_help::set_external(sets);
        let invalid = procerion_help::validate();
        let page = procerion_help::find("procerion", "de");
        procerion_help::set_external(Vec::new());
        assert!(problems.is_empty(), "{problems:?}");
        assert!(invalid.is_empty(), "{invalid:?}");
        assert_eq!(page.map(|p| p.language), Some("de"));
    }

    #[test]
    fn a_request_from_another_editor_is_taken_once() {
        let ctx = egui::Context::default();
        request(&ctx, "TON");
        assert_eq!(take_request(&ctx).as_deref(), Some("TON"));
        assert_eq!(take_request(&ctx), None);
    }

    #[test]
    fn the_word_at_the_caret_is_found_at_its_end_inside_and_not_in_space() {
        assert_eq!(
            word_at("x := FUNCTION_BLOCK", 19).as_deref(),
            Some("FUNCTION_BLOCK")
        );
        assert_eq!(word_at("Delay(IN := TON)", 3).as_deref(), Some("Delay"));
        assert_eq!(word_at("a  b", 2), None);
        assert_eq!(word_at("", 0), None);
    }

    #[test]
    fn f1_on_a_keyword_opens_its_page_and_an_unknown_word_searches() {
        let mut help = HelpWindow::default();
        assert!(help.open_word("function_block"));
        assert!(help.open);
        assert_eq!(help.page(), Some("FUNCTION_BLOCK"));
        assert!(help.open_word("TON"));
        assert_eq!(help.page(), Some("TIMERS"));
        assert_eq!(help.back, vec!["FUNCTION_BLOCK"]);
        assert!(!help.open_word("FUNC"));
        assert_eq!(help.query, "FUNC");
    }

    #[test]
    fn a_statement_example_goes_to_the_caret_and_its_declarations_to_var() {
        let source = "PROGRAM Main\nVAR\n    Start : BOOL;\nEND_VAR\n    \nEND_PROGRAM\n";
        let caret = source.find("    \n").unwrap() + 4;
        let example = procerion_help::example("TON").unwrap();
        let (result, range) = insert(source, caret, &example);
        // Start was declared already; Lamp and OnDelay are added once.
        assert_eq!(result.matches("Start : BOOL").count(), 1, "{result}");
        assert!(
            result.contains("VAR\n    Lamp : BOOL;\n    OnDelay : TON;\n    Start : BOOL;"),
            "{result}"
        );
        let inserted: String = result.chars().skip(range.start).take(range.len()).collect();
        assert_eq!(
            inserted,
            "OnDelay(IN := Start, PT := T#5S);\n    Lamp := OnDelay.Q;"
        );
        assert!(result.contains("\n    OnDelay(IN := Start"), "{result}");
        assert!(
            result.ends_with("Lamp := OnDelay.Q;\nEND_PROGRAM\n"),
            "{result}"
        );
        let text = |r: &std::ops::Range<usize>| result.chars().skip(r.start).take(r.len()).collect::<String>();
        let found = fields(&result, &range, &example);
        assert_eq!(found.iter().map(text).collect::<Vec<_>>(), ["T#5S"]);
    }

    #[test]
    fn fields_follow_the_inserted_code_inside_and_outside_a_pou() {
        let example = procerion_help::example("IF").unwrap();
        let source = "PROGRAM Main\r\nVAR\r\n    Temperature : REAL := 19.0;\r\nEND_VAR\r\n    \r\nEND_PROGRAM\r\n";
        let caret = source.find("    \r\nEND_PROGRAM").unwrap() + 4;
        let (result, range) = insert(source, caret, &example);
        let found = fields(&result, &range, &example);
        let text = |r: &std::ops::Range<usize>| result.chars().skip(r.start).take(r.len()).collect::<String>();
        assert_eq!(found.iter().map(text).collect::<Vec<_>>(), ["19.0", "24.0"]);
        // Not the 19.0 in the declaration: the fields start in the inserted code.
        assert!(found[0].start >= range.start, "{result}");
        let (whole, range) = insert("", 0, &example);
        let found = fields(&whole, &range, &example);
        let text = |r: &std::ops::Range<usize>| whole.chars().skip(r.start).take(r.len()).collect::<String>();
        assert_eq!(found.iter().map(text).collect::<Vec<_>>(), ["19.0", "24.0"]);
        assert!(whole[..whole.find("IF Temperature").unwrap()].contains("PROGRAM"));
    }

    #[test]
    fn a_program_without_var_gets_one_and_a_busy_line_gets_the_code_below() {
        let source = "PROGRAM Main\r\n    X := 1;\r\nEND_PROGRAM\r\n";
        let caret = source.find("1;").unwrap();
        let example = procerion_help::example("R_TRIG").unwrap();
        let (result, range) = insert(source, caret, &example);
        assert!(
            result.starts_with("PROGRAM Main\r\nVAR\r\n    Button : BOOL;\r\n"),
            "{result}"
        );
        assert!(result.contains("X := 1;\r\n    Pressed(CLK := Button);\r\n    IF Pressed.Q THEN\r\n        Presses"), "{result}");
        let inserted: String = result.chars().skip(range.start).take(range.len()).collect();
        assert!(inserted.starts_with("Pressed(CLK"), "{inserted}");
        assert!(inserted.ends_with("END_IF;"), "{inserted}");
    }

    #[test]
    fn outside_a_pou_the_whole_example_is_inserted() {
        let example = procerion_help::example("FUNCTION_BLOCK").unwrap();
        let (result, range) = insert("", 0, &example);
        assert!(result.starts_with("FUNCTION_BLOCK FB_Blinker"));
        assert!(result.trim_end().ends_with("END_FUNCTION_BLOCK"));
        assert_eq!(range.start, 0);
        let statement = procerion_help::example("IF").unwrap();
        let (whole, _) = insert("PROGRAM A\nEND_PROGRAM\n", 22, &statement);
        assert!(
            whole.contains("PROGRAM Main\nVAR\n    Temperature"),
            "{whole}"
        );
        assert!(!whole.contains("@insert"));
    }
}
