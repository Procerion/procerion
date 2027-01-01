use eframe::egui::{self, Color32, FontId, TextFormat};
use st_language::{Completion, Dialect, Kind};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextAction {
    Surround(crate::st_snippets::Surround),
    Definition,
    Peek,
    References,
    Rename,
    Info,
    Find,
    FindProjectName,
    FindProjectDeclaration,
    GoTo,
    GoToSymbol,
    Reindent,
    NormalizeSpacing,
    NormalizeSpacingSelection,
    PreviewSpacing,
    PreviewReindent,
    Snippet(usize),
}
struct ProjectCompletionCache {
    source: SourceCompletionCache,
    calls: Option<crate::signature_help::Calls>,
    globals: Option<crate::semantic_completion::Globals>,
}
struct DeclarationCache {
    source: String,
    declarations: Option<String>,
}
struct SourceCompletionCache {
    source: String,
    cursor: usize,
    dialect: Dialect,
    manual: bool,
    types: String,
    result: Completion,
}
pub struct StEditor {
    symbol_info: Option<(String, Option<st_language::LocalInfo>)>,
    diagnostics: crate::st_diagnostics::Diagnostics,
    delimiters: crate::st_delimiters::Delimiters,
    selection_history: crate::st_selection::History,
    references: crate::st_references::References,
    navigation_history: crate::st_navigation::History,
    outline: crate::st_outline::Outline,
    search: crate::st_search::Search,
    goto: crate::st_goto::GoTo,
    pending_import: Option<String>,
    pending_location: Option<std::ops::Range<usize>>,
    deferred_location: Option<(String, std::ops::Range<usize>, bool)>,
    caret: usize,
    search_selection: std::ops::Range<usize>,
    occurrence_writes_only: bool,
    show_indent_guides: bool,
    highlight_current_line: bool,
    auto_pair_brackets: bool,
    snippet_session: crate::st_snippets::Session,
    /// Fill-in fields for `pending_rename` (see `fill_in`).
    pending_fields: Vec<std::ops::Range<usize>>,
    snippet_filter: String,
    spacing_preview: Option<crate::st_spacing_preview::Preview>,
    peek: crate::st_peek::Peek,
    command_palette: crate::st_commands::Palette,
    command_origin: Option<(String, std::ops::Range<usize>)>,
    pending_context: Option<(String, std::ops::Range<usize>, ContextAction)>,
    pub semantic_definitions: bool,
    pub semantic_marks: Option<crate::st_marks::Marks>,
    local_marks: Option<(String, Dialect, crate::st_marks::Marks)>,
    pub semantic_hover: Option<crate::st_hover::Model>,
    pub project_search_request: Option<crate::project_search::Request>,
    /// An extension's command on the name at the caret: (extension, name).
    pub offer_request: Option<(String, String)>,
    /// «Kryssreferanse» chosen on a name (Studio 0.999.332).
    pub cross_reference_request: Option<String>,
    pub definition_request: Option<usize>,
    pub info_request: Option<usize>,
    pub rename_request: Option<usize>,
    /// F1: the selected completion or the word at the cursor, for the help window.
    pub help_request: Option<String>,
    /// The help word under the mouse pointer in the last frame (F1 prefers it to the caret).
    hovered_help: Option<String>,
    /// The block or function whose call signature was shown in the last frame.
    called_help: Option<String>,
    pending_rename: Option<(String, String, std::ops::Range<usize>)>,
    pending_edit_message: Option<String>,
    pub references_request: Option<usize>,
    pub semantic_calls: Option<crate::signature_help::Calls>,
    pub project_types: String,
    pub semantic_globals: Option<crate::semantic_completion::Globals>,
    file_message: String,
    open: bool,
    manual: bool,
    selected: usize,
    completion: Completion,
    source_completion_cache: Option<SourceCompletionCache>,
    project_completion_cache: Option<ProjectCompletionCache>,
    #[cfg(test)]
    project_completion_runs: usize,
    declaration_cache: std::cell::RefCell<Option<DeclarationCache>>,
    #[cfg(test)]
    declaration_runs: std::cell::Cell<usize>,
    #[cfg(test)]
    source_completion_runs: usize,
    cached: Option<(String, Dialect, bool, egui::text::LayoutJob)>,
}
impl Default for StEditor {
    fn default() -> Self {
        Self {
            symbol_info: None,
            diagnostics: crate::st_diagnostics::Diagnostics::default(),
            delimiters: crate::st_delimiters::Delimiters::default(),
            selection_history: crate::st_selection::History::default(),
            references: crate::st_references::References::default(),
            navigation_history: crate::st_navigation::History::default(),
            outline: crate::st_outline::Outline::default(),
            search: crate::st_search::Search::default(),
            goto: crate::st_goto::GoTo::default(),
            pending_import: None,
            pending_location: None,
            deferred_location: None,
            caret: 0,
            search_selection: 0..0,
            occurrence_writes_only: false,
            show_indent_guides: true,
            highlight_current_line: true,
            auto_pair_brackets: true,
            snippet_session: crate::st_snippets::Session::default(),
            pending_fields: Vec::new(),
            snippet_filter: String::new(),
            spacing_preview: None,
            peek: crate::st_peek::Peek::default(),
            command_palette: crate::st_commands::Palette::default(),
            command_origin: None,
            pending_context: None,
            semantic_definitions: false,
            semantic_marks: None,
            local_marks: None,
            semantic_hover: None,
            project_search_request: None,
            offer_request: None,
            cross_reference_request: None,
            definition_request: None,
            info_request: None,
            rename_request: None,
            help_request: None,
            hovered_help: None,
            called_help: None,
            pending_rename: None,
            pending_edit_message: None,
            references_request: None,
            semantic_globals: None,
            semantic_calls: None,
            project_types: String::new(),
            file_message: String::new(),
            open: false,
            manual: false,
            selected: 0,
            completion: Completion {
                replace: 0..0,
                hints: Vec::new(),
            },
            source_completion_cache: None,
            project_completion_cache: None,
            #[cfg(test)]
            project_completion_runs: 0,
            declaration_cache: std::cell::RefCell::new(None),
            #[cfg(test)]
            declaration_runs: std::cell::Cell::new(0),
            #[cfg(test)]
            source_completion_runs: 0,
            cached: None,
        }
    }
}
impl StEditor {
    pub fn find_literal(
        &mut self,
        source: &str,
        query: &str,
        sensitive: bool,
        whole: bool,
        code_only: bool,
        range: std::ops::Range<usize>,
    ) -> bool {
        if !self
            .search
            .open_literal(source, query, sensitive, whole, code_only, range.clone())
        {
            return false;
        }
        self.reveal(range);
        self.open = false;
        true
    }
    fn project_completion(&mut self, source: &str, cursor: usize, dialect: Dialect) -> Completion {
        let current = self.project_completion_cache.as_ref().is_some_and(|cache| {
            cache.source.source == source
                && cache.source.cursor == cursor
                && cache.source.dialect == dialect
                && cache.source.manual == self.manual
                && cache.source.types == self.project_types
                && cache.calls == self.semantic_calls
                && cache.globals == self.semantic_globals
        });
        if !current {
            let mut fresh = self.source_completion(source, cursor, dialect);
            let index_position = source[..fresh.replace.start]
                .trim_end()
                .ends_with(['[', '.']);
            let mut index_bounds = if index_position {
                st_language::array_index_bounds(source, cursor, dialect, &self.project_types)
            } else {
                None
            };
            if index_position
                && (index_bounds.is_none()
                    || (fresh.hints.is_empty()
                        && source[..fresh.replace.start].trim_end().ends_with('.')))
            {
                if let Some(calls) = &self.semantic_calls {
                    if self.calls_current(source) {
                        if let Some((bounds, hints)) =
                            crate::semantic_completion::indexed_array_hints(
                                source,
                                cursor,
                                dialect,
                                &calls.functions,
                                &self.project_types,
                            )
                        {
                            index_bounds = Some(bounds);
                            fresh.hints = hints;
                            for hint in &mut fresh.hints {
                                hint.detail.push_str(" · analyzed index ·");
                            }
                        }
                    }
                }
            }
            // General semantic suggestions must not bypass the index-specific filter.
            let index_context = index_bounds.is_some();
            if let Some(bounds) = index_bounds {
                if let Some(calls) = &self.semantic_calls {
                    if self.calls_current(source) {
                        crate::semantic_completion::append_indices(
                            &mut fresh,
                            source,
                            cursor,
                            dialect,
                            &calls.functions,
                            &self.project_types,
                            &bounds,
                        );
                    }
                }
            } else {
                if let Some(globals) = &self.semantic_globals {
                    if crate::semantic_completion::compatible(&globals.source, source) {
                        crate::semantic_completion::append(
                            &mut fresh,
                            source,
                            cursor,
                            dialect,
                            self.manual,
                            &globals.hints,
                        );
                    }
                }
                if let Some(calls) = &self.semantic_calls {
                    if self.calls_current(source) {
                        if let Some(help) =
                            crate::signature_help::at(source, cursor, dialect, &calls.functions)
                        {
                            let cursor = st_language::char_to_byte(source, cursor);
                            let prefix = source[fresh.replace.start..cursor].to_uppercase();
                            if self.manual || prefix.chars().count() >= 2 {
                                let mut arguments: Vec<_> = help
                                    .arguments
                                    .into_iter()
                                    .filter(|hint| hint.label.to_uppercase().starts_with(&prefix))
                                    .collect();
                                fresh.hints.retain(|hint| {
                                    !arguments.iter().any(|argument| {
                                        argument.label.eq_ignore_ascii_case(&hint.label)
                                    })
                                });
                                arguments.append(&mut fresh.hints);
                                fresh.hints = arguments;
                            }
                        }
                        if let Some(members) = crate::signature_help::members(
                            source,
                            cursor,
                            dialect,
                            &calls.functions,
                            fresh.replace.clone(),
                        ) {
                            fresh.hints = members;
                        }
                    }
                }
                self.value_globals(source, cursor, dialect, &mut fresh);
                self.variable_bindings(source, cursor, dialect, &mut fresh);
            }
            if !index_context
                && fresh.hints.is_empty()
                && source[..fresh.replace.start].trim_end().ends_with('.')
            {
                if let Some(calls) = &self.semantic_calls {
                    if self.calls_current(source) {
                        if let Some(hints) = crate::semantic_completion::global_member_hints(
                            source,
                            cursor,
                            dialect,
                            &calls.functions,
                            &self.project_types,
                        ) {
                            fresh.hints = hints;
                            for hint in &mut fresh.hints {
                                hint.detail.push_str(" · analyzed member ·");
                            }
                        }
                    }
                }
            }

            self.project_completion_cache = Some(ProjectCompletionCache {
                source: SourceCompletionCache {
                    source: source.into(),
                    cursor,
                    dialect,
                    manual: self.manual,
                    types: self.project_types.clone(),
                    result: fresh,
                },
                calls: self.semantic_calls.clone(),
                globals: self.semantic_globals.clone(),
            });
            #[cfg(test)]
            {
                self.project_completion_runs += 1;
            }
        }
        let cache = self
            .project_completion_cache
            .as_ref()
            .expect("project completion cache initialized");
        Completion {
            replace: cache.source.result.replace.clone(),
            hints: cache.source.result.hints.clone(),
        }
    }
    fn calls_current(&self, source: &str) -> bool {
        let Some(calls) = &self.semantic_calls else {
            return false;
        };
        let mut cache = self.declaration_cache.borrow_mut();
        if cache.as_ref().is_none_or(|cached| cached.source != source) {
            *cache = Some(DeclarationCache {
                source: source.into(),
                declarations: crate::signature_help::declarations(source),
            });
            #[cfg(test)]
            {
                self.declaration_runs.set(self.declaration_runs.get() + 1);
            }
        }
        // Cache only source parsing. Always compare with the latest analysis.
        cache
            .as_ref()
            .and_then(|cached| cached.declarations.as_ref())
            == Some(&calls.source_declarations)
    }
    fn source_completion(&mut self, source: &str, cursor: usize, dialect: Dialect) -> Completion {
        let current = self.source_completion_cache.as_ref().is_some_and(|cache| {
            cache.source == source
                && cache.cursor == cursor
                && cache.dialect == dialect
                && cache.manual == self.manual
                && cache.types == self.project_types
        });
        if !current {
            let result = st_language::complete_in_context(
                source,
                cursor,
                dialect,
                self.manual,
                &self.project_types,
            );
            self.source_completion_cache = Some(SourceCompletionCache {
                source: source.into(),
                cursor,
                dialect,
                manual: self.manual,
                types: self.project_types.clone(),
                result,
            });
            #[cfg(test)]
            {
                self.source_completion_runs += 1;
            }
        }
        let cache = self
            .source_completion_cache
            .as_ref()
            .expect("completion cache initialized");
        Completion {
            replace: cache.result.replace.clone(),
            hints: cache.result.hints.clone(),
        }
    }
    fn value_globals(
        &self,
        source: &str,
        cursor: usize,
        dialect: Dialect,
        completion: &mut Completion,
    ) {
        let Some(calls) = &self.semantic_calls else {
            return;
        };
        if !self.calls_current(source) {
            return;
        }
        if let Some(hints) = crate::semantic_completion::global_case_hints(
            source,
            cursor,
            dialect,
            &calls.functions,
            &self.project_types,
        ) {
            completion.hints = hints;
            for hint in &mut completion.hints {
                hint.detail.push_str(" · analyzed typed value ·");
            }
            return;
        }
        let source_datatype =
            st_language::expected_value_datatype(source, cursor, dialect, &self.project_types);
        let Some(datatype) = source_datatype
            .clone()
            .or_else(|| {
                crate::semantic_completion::global_value_type(
                    source,
                    cursor,
                    dialect,
                    &calls.functions,
                    &self.project_types,
                )
            })
            .or_else(|| {
                crate::signature_help::member_value_type(source, cursor, dialect, &calls.functions)
            })
        else {
            return;
        };
        if source_datatype.is_none() {
            let byte = st_language::char_to_byte(source, cursor);
            let prefix = &source[completion.replace.start..byte];
            completion.hints = st_language::typed_value_hints(
                source,
                cursor,
                dialect,
                &datatype,
                prefix,
                &self.project_types,
            );
            for hint in &mut completion.hints {
                hint.detail.push_str(" · analyzed typed value ·");
            }
        }
        completion.hints.retain(|hint| {
            !hint.detail.contains("· analyzed global ·")
                || !calls.functions.iter().any(|symbol| {
                    matches!(symbol.kind.as_str(), "variable" | "constant")
                        && symbol.name.eq_ignore_ascii_case(&hint.label)
                })
        });
        let start = completion.hints.len();
        crate::semantic_completion::append_values(
            completion,
            source,
            cursor,
            dialect,
            &datatype,
            &calls.functions,
            &self.project_types,
        );
        for hint in &mut completion.hints[start..] {
            hint.detail = hint
                .detail
                .replace("· analyzed variable binding ·", "· analyzed typed value ·");
        }
    }
    fn variable_bindings(
        &self,
        source: &str,
        cursor: usize,
        dialect: Dialect,
        completion: &mut Completion,
    ) {
        if let Some(binding) = st_language::variable_binding_hints(
            source,
            cursor,
            dialect,
            &self.project_types,
            &completion.replace,
        ) {
            completion.hints = binding.hints;
            if let (Some(datatype), Some(calls)) = (binding.datatype, &self.semantic_calls) {
                if self.calls_current(source) {
                    crate::semantic_completion::append_binding(
                        completion,
                        source,
                        cursor,
                        dialect,
                        &datatype,
                        &calls.functions,
                        &self.project_types,
                    );
                }
            }
        }
    }
    fn insert_snippet(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        source: &mut String,
        selected: std::ops::Range<usize>,
        body: &str,
        dialect: Dialect,
    ) -> Option<std::ops::Range<usize>> {
        let replace = crate::st_snippets::insertion_range(source, selected, body, dialect)?;
        let prepared = crate::st_snippets::prepare(source, replace.clone(), body)?;
        let mut text = source.clone();
        text.replace_range(replace, &prepared.insert);
        if text.len() > 1_000_000 {
            return None;
        }
        let selection = prepared.selection.clone();
        self.replace_source_at(ctx, id, source, text, selection.clone());
        self.snippet_session.start(source, &prepared);
        self.manual = false;
        Some(selection)
    }
    pub fn local_references(&mut self, source: &str, cursor: usize, dialect: Dialect) {
        self.references.request(source, cursor, dialect);
    }
    pub fn set_local_info(&mut self, source: String, info: Option<st_language::LocalInfo>) {
        self.symbol_info = Some((source, info));
    }

    pub fn definition_missing(&mut self) {
        self.file_message = "No declaration found in the current analyzed context.".into();
    }
    pub fn project_search_selection(&self, source: &str) -> Option<String> {
        let range = &self.search_selection;
        if range.is_empty()
            || range.len() > 256
            || self
                .cached
                .as_ref()
                .is_none_or(|(snapshot, _, _, _)| snapshot != source)
        {
            return None;
        }
        let text: String = source.chars().skip(range.start).take(range.len()).collect();
        (!text.contains(['\n', '\r'])
            && !text.trim().is_empty()
            && text.chars().count() == range.len())
        .then_some(text)
    }
    pub fn caret(&self) -> usize {
        self.caret
    }
    pub fn reveal(&mut self, range: std::ops::Range<usize>) {
        self.pending_location = Some(range);
    }

    pub fn notify(&mut self, message: &str) {
        self.file_message = message.into();
    }
    pub fn apply_rename(
        &mut self,
        snapshot: String,
        text: String,
        selection: std::ops::Range<usize>,
    ) {
        self.pending_edit_message = None;
        self.pending_fields.clear();
        self.pending_rename = Some((snapshot, text, selection));
    }
    pub fn apply_source_edit(
        &mut self,
        snapshot: String,
        text: String,
        selection: std::ops::Range<usize>,
        message: String,
    ) {
        self.apply_rename(snapshot, text, selection);
        self.pending_edit_message = Some(message);
    }
    /// Fill-in fields (character ranges) for the pending source edit: the first is selected and
    /// Tab steps through them as in a snippet, then to the end of the edit.
    pub fn fill_in(&mut self, fields: Vec<std::ops::Range<usize>>) {
        self.pending_fields = fields;
    }
    pub fn show(&mut self, ui: &mut egui::Ui, source: &mut String, dialect: Dialect) {
        if !self.calls_current(source) {
            let count = self.completion.hints.len();
            self.completion.hints.retain(|hint| {
                !hint.detail.contains("· analyzed argument ·")
                    && !hint.detail.contains("· analyzed member ·")
                    && !hint.detail.contains("· analyzed variable binding ·")
                    && !hint.detail.contains("· analyzed typed value ·")
                    && !hint.detail.contains("· analyzed index ·")
            });
            if self.completion.hints.len() != count {
                self.selected = 0;
                self.open &= !self.completion.hints.is_empty();
            }
        }
        if self
            .semantic_globals
            .as_ref()
            .is_none_or(|globals| !crate::semantic_completion::compatible(&globals.source, source))
        {
            let count = self.completion.hints.len();
            self.completion
                .hints
                .retain(|hint| !hint.detail.contains("· analyzed global ·"));
            if self.completion.hints.len() != count {
                self.selected = 0;
                self.open &= !self.completion.hints.is_empty();
            }
        }
        let id = ui.make_persistent_id("st-source");
        if let Some((snapshot, text, selection)) = self.pending_rename.take() {
            let edit_message = self.pending_edit_message.take();
            let fields = std::mem::take(&mut self.pending_fields);
            if *source == snapshot {
                let target = fields.first().cloned().unwrap_or_else(|| selection.clone());
                self.replace_source_at(ui.ctx(), id, source, text, target.clone());
                if !fields.is_empty() {
                    self.snippet_session.start(
                        source,
                        &crate::st_snippets::Prepared {
                            insert: String::new(),
                            selection: target,
                            fields,
                            exit: selection.end,
                        },
                    );
                    ui.memory_mut(|memory| memory.request_focus(id));
                }
                self.file_message = edit_message.unwrap_or_else(||"Local variable renamed. Undo restores the previous source. Rebuild before upload.".into());
            } else {
                self.file_message = if edit_message.is_some() {
                    "Source changed. Edit was not applied."
                } else {
                    "Source changed. Rename was not applied."
                }
                .into();
            }
        }
        let mut selection = egui::text_edit::TextEditState::load(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range())
            .map(chars)
            .unwrap_or(0..0);
        let context_action = ui
            .is_enabled()
            .then(|| self.pending_context.take())
            .flatten()
            .and_then(|(snapshot, selected, action)| {
                if snapshot == *source && selected.end <= source.chars().count() {
                    selection = selected;
                    Some(action)
                } else {
                    self.file_message = "Source changed. Context action was not applied.".into();
                    None
                }
            });
        if ui.memory(|memory| memory.has_focus(id))
            && ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::P,
                )
            })
        {
            self.command_origin = Some((source.clone(), selection.clone()));
            self.command_palette.begin();
            self.open = false;
        }
        self.snippet_session.sync(source, &selection);
        let mut snippet_target = None;
        if ui.is_enabled()
            && ui.memory(|memory| memory.has_focus(id))
            && self.snippet_session.can_step(source, &selection)
        {
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.snippet_session.cancel();
                self.open = false;
            } else {
                let previous =
                    ui.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab));
                let next =
                    ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
                if previous || next {
                    snippet_target = self.snippet_session.step(source, &selection, previous);
                    self.open = false;
                }
            }
        }
        let mut completion_trigger = false;
        if self.auto_pair_brackets && ui.is_enabled() && ui.memory(|memory| memory.has_focus(id)) {
            let text_events = ui.input(|input| {
                input
                    .events
                    .iter()
                    .enumerate()
                    .filter(|(_, event)| {
                        matches!(event, egui::Event::Text(_) | egui::Event::Paste(_))
                    })
                    .map(|(index, event)| (index, event.clone()))
                    .collect::<Vec<_>>()
            });
            let edit = if let [(index, egui::Event::Text(text))] = text_events.as_slice() {
                if text.chars().count() == 1 {
                    crate::st_pairing::edit(
                        source,
                        selection.clone(),
                        crate::st_pairing::Input::Text(text.chars().next().unwrap()),
                    )
                    .inspect(|_| {
                        ui.input_mut(|input| {
                            input.events.remove(*index);
                        });
                    })
                } else {
                    None
                }
            } else if text_events.is_empty()
                && ui.input(|input| input.key_pressed(egui::Key::Backspace))
            {
                crate::st_pairing::edit(
                    source,
                    selection.clone(),
                    crate::st_pairing::Input::Backspace,
                )
                .filter(|_| {
                    ui.input_mut(|input| {
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                    })
                })
            } else {
                None
            };
            if let Some(edit) = edit {
                selection = edit.selection;
                if edit.text != *source {
                    completion_trigger = true;
                    self.replace_source_at(ui.ctx(), id, source, edit.text, selection.clone());
                } else {
                    let mut state =
                        egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(selection.start),
                            egui::text::CCursor::new(selection.end),
                        )));
                    state.store(ui.ctx(), id);
                }
            }
        }
        self.caret = selection.end;
        self.delimiters.prepare(source);
        let mut delimiter_jump = false;
        let mut open_line = None;
        let mut selection_direction = None;
        let mut indentation = None;
        let mut reindent = false;
        let mut normalize_spacing = false;
        let mut normalize_selected = false;
        let mut preview_spacing = false;
        let mut preview_reindent = false;
        let mut reindent_selection = false;
        let mut move_down = None;
        let mut definition = false;
        let mut peek_requested = false;
        let mut references = false;
        let mut occurrence_direction = None;
        let mut go_back = false;
        let mut go_forward = false;
        let mut diagnostic_direction = None;
        let mut info_requested = false;
        let mut surround_selection = false;
        let mut surround_kind = crate::st_snippets::Surround::If;
        if ui.memory(|m| m.has_focus(id)) {
            if ui.is_enabled() {
                if ui.input_mut(|input| {
                    input.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::O,
                    )
                }) {
                    self.outline.open_symbols();
                }
                surround_selection = ui.input_mut(|input| {
                    input.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                        egui::Key::T,
                    )
                });
                if ui.input_mut(|input| {
                    input.consume_key(
                        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                        egui::Key::Enter,
                    )
                }) {
                    open_line = Some(true);
                } else if ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)
                }) {
                    open_line = Some(false);
                }
            }
            if ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::SHIFT | egui::Modifiers::ALT,
                    egui::Key::ArrowRight,
                )
            }) {
                selection_direction = Some(false);
            }
            if ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::SHIFT | egui::Modifiers::ALT,
                    egui::Key::ArrowLeft,
                )
            }) {
                selection_direction = Some(true);
            }
            delimiter_jump = ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                    egui::Key::Backslash,
                )
            });
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F2)) {
                self.rename_request = Some(selection.end);
            }
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F1)) {
                let selected = self
                    .open
                    .then(|| self.completion.hints.get(self.selected))
                    .flatten()
                    .map(|hint| hint.label.clone());
                let at_caret = crate::help_view::word_at(source, selection.end);
                let caret_page = at_caret
                    .clone()
                    .filter(|word| procerion_help::find(word, crate::i18n::code()).is_some());
                self.help_request = Some(
                    selected
                        .or_else(|| self.hovered_help.clone())
                        .or(caret_page)
                        .or_else(|| self.called_help.clone())
                        .or(at_caret)
                        .unwrap_or_default(),
                );
            }
            reindent_selection = ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                    egui::Key::F,
                )
            });
            reindent = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::SHIFT | egui::Modifiers::ALT, egui::Key::F)
            });
            info_requested =
                ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::I));
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F8)) {
                diagnostic_direction = Some(true);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F8)) {
                diagnostic_direction = Some(false);
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F6)) {
                occurrence_direction = Some(true);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F6)) {
                occurrence_direction = Some(false);
            }
            peek_requested =
                ui.input_mut(|input| input.consume_key(egui::Modifiers::ALT, egui::Key::F12));
            references = ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::F12));
            definition = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F12));
            go_forward =
                ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight));
            go_back = ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft));
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp)) {
                move_down = Some(false);
            } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowDown)) {
                move_down = Some(true);
            }
        }
        let mut snippet_body = None;
        if let Some(action) = context_action {
            self.command_palette.record(action);
            match action {
                ContextAction::Surround(kind) if ui.is_enabled() => {
                    surround_selection = true;
                    surround_kind = kind;
                }
                ContextAction::Definition => definition = true,
                ContextAction::Peek => peek_requested = true,
                ContextAction::References => references = true,
                ContextAction::Info => info_requested = true,
                ContextAction::Find => {
                    self.search.prefill_selection(source, selection.clone());
                    self.search.open();
                }
                ContextAction::FindProjectName | ContextAction::FindProjectDeclaration => {
                    self.project_search_request =
                        symbol_name(source, selection.end, dialect).map(|name| {
                            crate::project_search::Request {
                                snapshot: source.clone(),
                                name,
                                declarations_only: action == ContextAction::FindProjectDeclaration,
                            }
                        });
                }
                ContextAction::GoTo => self.goto.open(),
                ContextAction::GoToSymbol => self.outline.open_symbols(),
                ContextAction::Reindent if ui.is_enabled() => reindent = true,
                ContextAction::NormalizeSpacing if ui.is_enabled() && self.semantic_definitions => {
                    normalize_spacing = true
                }
                ContextAction::Snippet(index) if ui.is_enabled() => {
                    snippet_body = st_language::SNIPPETS.get(index).map(|(_, body)| *body);
                }
                ContextAction::NormalizeSpacingSelection
                    if ui.is_enabled() && self.semantic_definitions && !selection.is_empty() =>
                {
                    normalize_spacing = true;
                    normalize_selected = true;
                }
                ContextAction::PreviewSpacing if ui.is_enabled() && self.semantic_definitions => {
                    preview_spacing = true
                }
                ContextAction::PreviewReindent if ui.is_enabled() => preview_reindent = true,
                ContextAction::Rename if ui.is_enabled() && self.semantic_definitions => {
                    self.rename_request = Some(selection.end);
                }
                _ => {}
            }
        }
        let mut duplicate = ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
        if ui.memory(|m| m.has_focus(id)) {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab)) {
                indentation = Some(true);
            } else if !selection.is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab))
            {
                indentation = Some(false);
            }
        }
        let mut comment = ui.memory(|m| m.has_focus(id))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Slash));
        let mut imported = None;
        let mut outline_range = None;
        let mut diagnostic_range = None;
        ui.horizontal_wrapped(|ui| {
            crate::theme::flat(ui);
            ui.spacing_mut().item_spacing.x = 2.0;
            procerion_ui::menu::button(ui, crate::i18n::tr("Rediger ST"), |ui| {
                if ui.button(crate::i18n::tr("Command Palette…")).on_hover_text("Ctrl/Cmd+Shift+P").clicked() {
                    self.command_origin = Some((source.clone(), selection.clone()));
                    self.command_palette.begin();
                    self.open = false;
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .button(crate::i18n::tr("Open Line Below"))
                    .on_hover_text("Ctrl/Cmd+Enter")
                    .clicked()
                {
                    open_line = Some(false);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Open Line Above"))
                    .on_hover_text("Ctrl/Cmd+Shift+Enter")
                    .clicked()
                {
                    open_line = Some(true);
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.delimiters
                            .expanded_range(source, selection.clone())
                            .is_some(),
                        egui::Button::new(crate::i18n::tr("Expand Selection")).shortcut_text("Shift+Alt+Right"),
                    )
                    .clicked()
                {
                    selection_direction = Some(false);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        self.selection_history.can_shrink(source, &selection),
                        egui::Button::new(crate::i18n::tr("Shrink Selection")).shortcut_text("Shift+Alt+Left"),
                    )
                    .clicked()
                {
                    selection_direction = Some(true);
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .add_enabled(
                        self.delimiters
                            .matching_target(source, selection.end)
                            .is_some(),
                        egui::Button::new(crate::i18n::tr("Go to Matching Bracket / Block"))
                            .shortcut_text("Ctrl/Cmd+Shift+\\"),
                    )
                    .clicked()
                {
                    delimiter_jump = true;
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                ui.checkbox(&mut self.auto_pair_brackets, crate::i18n::tr("Auto-close brackets"));
                ui.checkbox(&mut self.show_indent_guides, crate::i18n::tr("Indent guides"));
                ui.checkbox(&mut self.highlight_current_line, crate::i18n::tr("Highlight current line"));
                ui.separator();
                if ui
                    .button(crate::i18n::tr("Symbolinformasjon"))
                    .on_hover_text("Ctrl+I / Cmd+I")
                    .clicked()
                {
                    info_requested = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Finn lokale referanser"))
                    .on_hover_text("Shift+F12")
                    .clicked()
                {
                    references = true;
                    procerion_ui::menu::close(ui);
                }
                let can_navigate_occurrences = self.semantic_hover.as_ref().is_some_and(|model| {
                    model
                        .next_occurrence(source, selection.end, false)
                        .is_some()
                });
                if ui
                    .add_enabled(
                        can_navigate_occurrences,
                        egui::Button::new(crate::i18n::tr("Next Symbol Occurrence")).shortcut_text("F6"),
                    )
                    .clicked()
                {
                    occurrence_direction = Some(false);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        can_navigate_occurrences,
                        egui::Button::new(crate::i18n::tr("Previous Symbol Occurrence")).shortcut_text("Shift+F6"),
                    )
                    .clicked()
                {
                    occurrence_direction = Some(true);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Gå til deklarasjon"))
                    .on_hover_text("F12")
                    .clicked()
                {
                    definition = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        self.navigation_history.can_back(),
                        egui::Button::new(crate::i18n::tr("Tilbake til forrige posisjon")),
                    )
                    .on_hover_text("Alt+Left")
                    .clicked()
                {
                    go_back = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        self.navigation_history.can_forward(),
                        egui::Button::new(crate::i18n::tr("Frem til neste posisjon")),
                    )
                    .on_hover_text("Alt+Right")
                    .clicked()
                {
                    go_forward = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        self.navigation_history.can_back() || self.navigation_history.can_forward(),
                        egui::Button::new(crate::i18n::tr("Tøm navigasjonshistorikk")),
                    )
                    .clicked()
                {
                    self.navigation_history.clear();
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .button(crate::i18n::tr("Gi lokal variabel nytt navn"))
                    .on_hover_text("F2")
                    .clicked()
                {
                    self.rename_request = Some(selection.end);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Flytt linjer opp"))
                    .on_hover_text("Alt+↑")
                    .clicked()
                {
                    move_down = Some(false);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Flytt linjer ned"))
                    .on_hover_text("Alt+↓")
                    .clicked()
                {
                    move_down = Some(true);
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(crate::i18n::tr("Dupliser linjer")).shortcut_text(
                            ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                                egui::Modifiers::COMMAND,
                                egui::Key::D,
                            )),
                        ),
                    )
                    .clicked()
                {
                    duplicate = true;
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui.button(crate::i18n::tr("Øk innrykk")).clicked() {
                    indentation = Some(false);
                    procerion_ui::menu::close(ui);
                }
                if ui.button(crate::i18n::tr("Reduser innrykk")).clicked() {
                    indentation = Some(true);
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .button(crate::i18n::tr("Beregn ST-innrykk"))
                    .on_hover_text("Shift+Alt+F")
                    .clicked()
                {
                    reindent = true;
                    procerion_ui::menu::close(ui);
                }
                if ui
                    .add_enabled(
                        !selection.is_empty(),
                        egui::Button::new(crate::i18n::tr("Beregn innrykk for markerte linjer"))
                            .shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                                egui::Key::F,
                            ))),
                    )
                    .clicked()
                {
                    reindent_selection = true;
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui
                    .add(
                        egui::Button::new(crate::i18n::tr("Kommenter / avkommenter"))
                            .shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(
                                egui::Modifiers::COMMAND,
                                egui::Key::Slash,
                            ))),
                    )
                    .clicked()
                {
                    comment = true;
                    procerion_ui::menu::close(ui);
                }
                ui.separator();
                if ui.button(crate::i18n::tr("Gå til linje …")).clicked() {
                    self.goto.open();
                    procerion_ui::menu::close(ui);
                }
            });
            procerion_ui::menu::button(ui, crate::i18n::tr("Snippets"), |ui| {
                ui.set_width(300.);
                let can_surround = crate::st_snippets::surround_if(source, selection.clone(), dialect).is_some();
                procerion_ui::menu::button(ui, crate::i18n::tr("Surround selection with…"), |ui| {
                    for (name, kind) in [("IF … THEN", crate::st_snippets::Surround::If), ("IF … THEN … ELSE", crate::st_snippets::Surround::IfElse), ("WHILE … DO", crate::st_snippets::Surround::While), ("FOR … DO", crate::st_snippets::Surround::For), ("REPEAT … UNTIL", crate::st_snippets::Surround::Repeat)] {
                        let mut button = egui::Button::new(name);
                        if matches!(kind, crate::st_snippets::Surround::If) {
                            button = button.shortcut_text(ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::ALT, egui::Key::T)));
                        }
                        if ui.add_enabled(can_surround, button)
                            .on_disabled_hover_text(crate::i18n::tr("Select code lines whose boundaries are outside comments and strings."))
                            .on_hover_text(crate::i18n::tr("Wrap complete selected lines. Existing code is preserved. Tab visits new fields; Ctrl+Z undoes the change."))
                            .clicked() {
                            surround_selection = true;
                            surround_kind = kind;
                            procerion_ui::menu::close(ui);
                        }
                    }
                });
                ui.separator();
                ui.add(
                    crate::theme::field(&mut self.snippet_filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Search snippets…")))
                        .char_limit(64),
                );
                ui.weak(crate::i18n::tr("Insert a block · Tab moves between fields"));
                let problem = crate::st_snippets::insertion_problem(source, &selection, dialect);
                if let Some(message) = problem {
                    ui.weak(message);
                }
                let query = self.snippet_filter.to_ascii_uppercase();
                let mut count = 0;
                for &(name, body) in st_language::SNIPPETS {
                    let text = format!("{name} {body}").to_ascii_uppercase();
                    if !query.split_whitespace().all(|word| text.contains(word)) {
                        continue;
                    }
                    count += 1;
                    if ui
                        .add_enabled(problem.is_none(), egui::Button::new(name))
                        .on_hover_ui(|ui| {
                            ui.monospace(body);
                        })
                        .clicked()
                    {
                        snippet_body = Some(body);
                        procerion_ui::menu::close(ui);
                    }
                }
                if count == 0 {
                    ui.weak(crate::i18n::tr("No matching snippets."));
                }
            });
            ui.separator();
            if crate::icons::tool(ui, true, "find", crate::i18n::tr("Søk i ST …")).clicked() {
                self.search.prefill_selection(source, selection.clone());
                self.search.open();
            }
            if crate::icons::tool(ui, true, "open", crate::i18n::tr("Åpne ST-fil …")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Structured Text", &["st"])
                    .pick_file()
                {
                    match crate::st_file::read(&path) {
                        Ok(text) => {
                            if source.trim().is_empty() {
                                imported = Some(text);
                            } else {
                                self.pending_import = Some(text);
                            }
                            self.file_message.clear();
                        }
                        Err(error) => self.file_message = error,
                    }
                }
            }
            if crate::icons::tool(ui, true, "save", crate::i18n::tr("Lagre ST-fil …")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Structured Text", &["st"])
                    .set_file_name("Main.st")
                    .save_file()
                {
                    self.file_message = match crate::project_backup::write(&path, source) {
                        Ok(()) => format!("ST saved: {}", path.display()),
                        Err(error) => error,
                    };
                }
            }
            ui.separator();
            let outline_was_open = self.outline.open;
            outline_range = self.outline.show(ui, source, dialect, self.caret);
            if outline_was_open && !self.outline.open {
                ui.memory_mut(|memory| memory.request_focus(id));
            }
            diagnostic_range = self.diagnostics.show(ui, source, dialect, selection.start);
            if let Some(previous) = diagnostic_direction {
                diagnostic_range =
                    self.diagnostics
                        .navigate(source, dialect, selection.start, previous);
                if diagnostic_range.is_none() {
                    self.file_message = crate::i18n::tr("Ingen lokale strukturfunn").into();
                }
            }
            if diagnostic_range.is_some() {
                self.file_message.clear();
            }
        });
        if preview_spacing {
            let edit = if selection.is_empty() {
                crate::st_spacing::normalize(source, selection.clone(), dialect)
            } else {
                crate::st_spacing::normalize_lines(source, selection.clone(), dialect)
            };
            match edit {
                Ok(edit) => {
                    self.spacing_preview = Some(crate::st_spacing_preview::Preview::new(
                        source,
                        edit,
                        !selection.is_empty(),
                        selection.clone(),
                    ));
                    self.open = false;
                    ui.memory_mut(|memory| memory.surrender_focus(id));
                }
                Err(message) => self.file_message = message.into(),
            }
        }
        if preview_reindent {
            let formatted = if selection.is_empty() {
                crate::st_reindent::edit(source, dialect)
            } else {
                crate::st_reindent::edit_lines(source, dialect, selection.clone())
            };
            match formatted {
                Ok(text) => {
                    let mapped = crate::st_reindent::cursor(source, &text, selection.start)
                        ..crate::st_reindent::cursor(source, &text, selection.end);
                    self.spacing_preview = Some(crate::st_spacing_preview::Preview::reindent(
                        source,
                        crate::st_spacing::Edit {
                            text,
                            selection: mapped,
                        },
                        !selection.is_empty(),
                        selection.clone(),
                    ));
                    self.open = false;
                    ui.memory_mut(|memory| memory.surrender_focus(id));
                }
                Err(message) => self.file_message = message.into(),
            }
        }
        let normalized_range = if normalize_spacing {
            let edit = if normalize_selected {
                crate::st_spacing::normalize_lines(source, selection.clone(), dialect)
            } else {
                crate::st_spacing::normalize(source, selection.clone(), dialect)
            };
            match edit {
                Ok(edit) if edit.text != *source => {
                    self.replace_source_at(ui.ctx(), id, source, edit.text, edit.selection.clone());
                    self.file_message =
                        "Assignment spacing normalized. Undo restores the previous source.".into();
                    Some(edit.selection)
                }
                Ok(_) => {
                    self.file_message = "Assignment spacing is already consistent.".into();
                    None
                }
                Err(message) => {
                    self.file_message = message.into();
                    None
                }
            }
        } else {
            None
        };
        let mut catalog_snippet_range = snippet_body.and_then(|body| {
            self.insert_snippet(ui.ctx(), id, source, selection.clone(), body, dialect)
        });
        if surround_selection {
            if let Some((replace, prepared)) =
                crate::st_snippets::surround(source, selection.clone(), dialect, surround_kind)
            {
                let mut text = source.clone();
                text.replace_range(replace, &prepared.insert);
                self.replace_source_at(ui.ctx(), id, source, text, prepared.selection.clone());
                self.snippet_session.start(source, &prepared);
                self.manual = false;
                catalog_snippet_range = Some(prepared.selection);
            }
        }
        if self.pending_import.is_some() {
            egui::Window::new(crate::i18n::tr("Erstatt editorinnhold?")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).id(id.with("import-confirm")).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                ui.label(crate::i18n::tr("ST-filen erstatter dette editorfeltet. Endringen kan angres. Prosjektet må lagres separat."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, true, crate::i18n::tr("Erstatt innhold")).clicked() { imported = self.pending_import.take(); }
                    if ui.button(crate::i18n::tr("Avbryt")).clicked() { self.pending_import = None; }
                });
            });
        }
        if let Some(text) = imported {
            self.replace_source(ui.ctx(), id, source, text);
        }
        if !self.file_message.is_empty() {
            crate::theme::note(ui, &self.file_message);
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.search.prefill_selection(source, selection.clone());
            self.search.open();
        }
        let search_result = self.search.show(ui, source);
        if let Some(request) = self.search.take_preview() {
            if request.source == *source {
                match crate::st_spacing_preview::Preview::replacement(
                    &request.source,
                    request.edit,
                    request.selection,
                    request.count,
                ) {
                    Ok(preview) => {
                        self.spacing_preview = Some(preview);
                        self.open = false;
                        self.pending_location = None;
                        ui.memory_mut(|memory| memory.surrender_focus(id));
                    }
                    Err(message) => self.file_message = message.into(),
                }
            } else {
                self.file_message = "Source changed. Generate a new replacement preview.".into();
            }
        }
        let replacement_range = self.search.take_replacement().map(|(text, range)| {
            self.replace_source(ui.ctx(), id, source, text);
            range
        });
        let goto_result = self.goto.show(ui, source, selection.end);
        if goto_result.is_some() {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let comment_range = if comment {
            let state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let range = state
                .cursor
                .char_range()
                .map(chars)
                .unwrap_or(0..0);
            crate::st_comments::toggle(source, range).map(|(text, range)| {
                self.replace_source(ui.ctx(), id, source, text);
                range
            })
        } else {
            None
        };
        let reindent_range = if reindent || reindent_selection {
            let edit = if reindent_selection {
                crate::st_reindent::edit_lines(source, dialect, selection.clone())
            } else {
                crate::st_reindent::edit(source, dialect)
            };
            match edit {
                Ok(text) if text != *source => {
                    let start = crate::st_reindent::cursor(source, &text, selection.start);
                    let end = crate::st_reindent::cursor(source, &text, selection.end);
                    self.replace_source_at(ui.ctx(), id, source, text, start..end);
                    self.file_message =
                        "ST indentation updated. Undo restores the previous source.".into();
                    Some(start..end)
                }
                Ok(_) => {
                    self.file_message = "ST indentation is already consistent.".into();
                    None
                }
                Err(error) => {
                    self.file_message = error.into();
                    None
                }
            }
        } else {
            None
        };
        let indent_range = indentation
            .and_then(|outdent| crate::st_indent::edit(source, selection.clone(), outdent))
            .map(|(text, range)| {
                self.replace_source_at(ui.ctx(), id, source, text, range.clone());
                range
            });
        let duplicate_range = if duplicate {
            let (text, range) = crate::st_duplicate::lines(source, selection.clone());
            if text.len() <= 1_000_000 {
                self.replace_source(ui.ctx(), id, source, text);
                Some(range)
            } else {
                self.file_message = "Duplicated source exceeds the 1 MB editor limit".into();
                None
            }
        } else {
            None
        };
        if outline_range.is_some() || diagnostic_range.is_some() {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let open_line_range = open_line
            .and_then(|above| crate::st_enter::open_line(source, selection.end, above, dialect))
            .map(|(text, cursor)| {
                self.replace_source_at(ui.ctx(), id, source, text, cursor..cursor);
                self.manual = false;
                cursor..cursor
            });
        let moved_range = move_down
            .and_then(|down| crate::st_move::lines(source, selection.clone(), down))
            .map(|(text, range)| {
                self.replace_source(ui.ctx(), id, source, text);
                range
            });
        if peek_requested {
            let semantic = self.semantic_definitions;
            let target = if semantic {
                None
            } else {
                st_language::definition(source, selection.end, dialect)
            };
            let preview = if semantic {
                self.semantic_hover
                    .as_ref()
                    .and_then(|model| model.peek(source, selection.end))
            } else {
                target.as_ref().and_then(|target| {
                    let (line, column, _) =
                        crate::st_position::position(source, target.start, target.start);
                    let name = source
                        .chars()
                        .skip(target.start)
                        .take(target.len())
                        .collect();
                    let mut preview = crate::st_peek::Definition::new(
                        source,
                        line,
                        name,
                        format!("Current source:{line}:{column}"),
                    )?;
                    preview.datatype = st_language::symbol_info(source, selection.end, dialect)
                        .map_or_else(String::new, |info| info.declared_type);
                    if let Some(details) = source.lines().nth(line - 1).and_then(|text| {
                        crate::st_documentation::describe(source, line, column, text)
                    }) {
                        preview.documentation = details.documentation;
                    }
                    Some(preview)
                })
            };
            self.peek
                .begin(source, selection.end, semantic, preview, target);
            self.open = false;
        }
        if info_requested {
            if self.semantic_definitions {
                self.info_request = Some(selection.end);
                self.symbol_info = None;
            } else {
                self.set_local_info(
                    source.clone(),
                    st_language::symbol_info(source, selection.end, dialect),
                );
            }
            self.open = false;
        }
        let info_target = self.symbol_info_window(ui, source);
        if references {
            if self.semantic_definitions {
                self.references_request = Some(selection.end);
                self.symbol_info = None;
            } else {
                self.references.request(source, selection.end, dialect);
            }
            self.open = false;
        }
        let reference_target = self.references.show(ui, source);
        if info_target.is_some()
            || reference_target.is_some()
            || diagnostic_range.is_some()
            || outline_range.is_some()
            || goto_result.is_some()
        {
            self.navigation_history.record(source, selection.clone());
        }
        self.delimiters.prepare(source);
        let navigation = if let Some(shrink) = selection_direction {
            if shrink {
                self.selection_history.shrink(source, &selection)
            } else {
                let target = self.delimiters.expanded_range(source, selection.clone());
                self.selection_history
                    .expand(source, selection.clone(), target)
            }
        } else if delimiter_jump {
            self.delimiters
                .matching_target(source, selection.end)
                .map(|cursor| {
                    self.navigation_history.record(source, selection.clone());
                    cursor..cursor
                })
        } else if let Some(previous) = occurrence_direction {
            let target = self
                .semantic_hover
                .as_ref()
                .and_then(|model| model.next_occurrence(source, selection.end, previous));
            target.map(|cursor| {
                self.navigation_history.record(source, selection.clone());
                cursor..cursor
            })
        } else if definition && self.semantic_definitions {
            self.definition_request = Some(selection.end);
            None
        } else if definition {
            match st_language::definition(source, selection.end, dialect) {
                Some(target) => {
                    self.navigation_history.record(source, selection.clone());
                    self.file_message.clear();
                    Some(target)
                }
                None => {
                    self.file_message =
                        crate::i18n::tr("Ingen entydig lokal symboldeklarasjon funnet").into();
                    None
                }
            }
        } else if go_back || go_forward {
            match self
                .navigation_history
                .navigate(source, selection.clone(), go_back)
            {
                Ok(target) => {
                    self.file_message.clear();
                    target
                }
                Err(()) => {
                    self.file_message = crate::i18n::tr(
                        "Kilden er endret; tidligere navigeringsposisjon er forkastet",
                    )
                    .into();
                    None
                }
            }
        } else {
            None
        };
        if navigation.is_some() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        if reference_target.is_some() || info_target.is_some() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let external = if self.pending_location.is_some() {
            self.deferred_location = None;
            self.pending_location.take()
        } else if let Some((snapshot, range, waiting)) = self.deferred_location.take() {
            if snapshot != *source {
                None
            } else if waiting {
                self.deferred_location = Some((snapshot, range, false));
                ui.ctx().request_repaint();
                None
            } else {
                Some(range)
            }
        } else {
            None
        };
        if external.is_some() {
            self.navigation_history.record(source, selection.clone());
            ui.memory_mut(|m| m.request_focus(id));
        }
        let found = external
            .or(normalized_range)
            .or(catalog_snippet_range)
            .or(snippet_target)
            .or(open_line_range)
            .or(info_target)
            .or(reference_target)
            .or(navigation)
            .or(moved_range)
            .or(diagnostic_range)
            .or(outline_range)
            .or(duplicate_range)
            .or(indent_range)
            .or(reindent_range)
            .or(comment_range)
            .or(replacement_range)
            .or(goto_result)
            .or(search_result);
        if let Some(range) = &found {
            self.open = false;
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(range.start),
                    egui::text::CCursor::new(range.end),
                )));
            state.store(ui.ctx(), id);
            // egui lets go of a selection in a field without the keyboard.
            ui.memory_mut(|m| m.request_focus(id));
        }
        let focused = ui.memory(|m| m.has_focus(id));
        let mut accepted = None;
        let mut explicit = false;
        let mut dismissed = false;
        if focused {
            ui.input_mut(|input| {
                explicit = input.consume_key(egui::Modifiers::CTRL, egui::Key::Space)
                    || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Space);
                if self.open && !self.completion.hints.is_empty() {
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                        dismissed = true;
                    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                        self.selected = (self.selected + 1) % self.completion.hints.len();
                    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                        self.selected = (self.selected + self.completion.hints.len() - 1)
                            % self.completion.hints.len();
                    } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Tab)
                        || input.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
                    {
                        accepted = self.completion.hints.get(self.selected).cloned();
                    }
                }
            });
        }
        if dismissed {
            self.open = false;
            self.manual = false;
        }
        let plain_enter = focused
            && accepted.is_none()
            && selection.is_empty()
            && ui.input(|input| {
                !input
                    .events
                    .iter()
                    .any(|event| matches!(event, egui::Event::Text(_) | egui::Event::Paste(_)))
                    && input.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. }
                        if *modifiers == egui::Modifiers::NONE)
                    })
            });
        if plain_enter {
            if let Some((text, cursor)) = crate::st_enter::edit(source, selection.end, dialect) {
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                {
                    self.replace_source_at(ui.ctx(), id, source, text, cursor..cursor);
                    self.manual = false;
                }
            }
        }
        let indent_backspace = focused
            && accepted.is_none()
            && selection.is_empty()
            && !plain_enter
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            egui::Event::Text(_)
                                | egui::Event::Paste(_)
                                | egui::Event::Key { pressed: true, .. }
                        )
                    })
                    .count()
                    == 1
                    && input.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key { key: egui::Key::Backspace, pressed: true, modifiers, .. }
                        if *modifiers == egui::Modifiers::NONE)
                    })
            });
        if indent_backspace {
            if let Some((text, cursor)) = crate::st_enter::backspace(source, selection.end, dialect)
            {
                if ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
                }) {
                    self.replace_source_at(ui.ctx(), id, source, text, cursor..cursor);
                    self.manual = false;
                }
            }
        }
        let plain_tab = focused
            && accepted.is_none()
            && selection.is_empty()
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            egui::Event::Text(_)
                                | egui::Event::Paste(_)
                                | egui::Event::Key { pressed: true, .. }
                        )
                    })
                    .count()
                    == 1
                    && input.events.iter().any(|event| {
                        matches!(event,
                    egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. }
                        if *modifiers == egui::Modifiers::NONE)
                    })
            });
        if plain_tab {
            if let Some((text, cursor)) = crate::st_indent::tab(source, selection.end) {
                if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Tab)) {
                    self.replace_source_at(ui.ctx(), id, source, text, cursor..cursor);
                    self.manual = false;
                }
            }
        }
        let mut home_range = None;
        let home_pending = focused
            && ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        matches!(
                            event,
                            egui::Event::Text(_)
                                | egui::Event::Paste(_)
                                | egui::Event::Key { pressed: true, .. }
                        )
                    })
                    .count()
                    == 1
            });
        if home_pending {
            let extend = ui.input_mut(|input| {
                if input.consume_key(egui::Modifiers::SHIFT, egui::Key::Home) {
                    Some(true)
                } else if input.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                    Some(false)
                } else {
                    None
                }
            });
            if let Some(extend) = extend {
                let mut state =
                    egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                if let Some(current) = state.cursor.char_range() {
                    let cursor = crate::st_navigation::home(source, current.primary.index.0);
                    let anchor = if extend {
                        current.secondary.index.0
                    } else {
                        cursor
                    };
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(anchor),
                            egui::text::CCursor::new(cursor),
                        )));
                    state.store(ui.ctx(), id);
                    home_range = Some(cursor..cursor);
                    self.open = false;
                    self.manual = false;
                }
            }
        }
        if self
            .local_marks
            .as_ref()
            .is_none_or(|(text, profile, _)| text != source || *profile != dialect)
        {
            self.local_marks = Some((
                source.clone(),
                dialect,
                crate::st_marks::Marks::local(source, dialect),
            ));
        }
        let marks = self.local_marks.as_ref().map(|(_, _, marks)| marks);
        let compiler_marks = self.semantic_marks.as_ref();
        let hover = &self.semantic_hover;
        let delimiters = &self.delimiters;
        let mut pointer_definition = None;
        let dark = ui.visuals().dark_mode;
        let cache = &mut self.cached;
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap_width: f32| {
            let text = text.as_str();
            if cache.as_ref().is_none_or(|(old, profile, theme, _)| {
                old != text || *profile != dialect || *theme != dark
            }) {
                *cache = Some((
                    text.to_owned(),
                    dialect,
                    dark,
                    highlight(text, dialect, dark),
                ));
            }
            ui.fonts_mut(|fonts| fonts.layout_job(cache.as_ref().unwrap().3.clone()))
        };
        let mut output = egui::ScrollArea::both()
            .id_salt("st-scroll")
            .max_height((ui.available_height() - 24.).max(0.))
            .show(ui, |ui| {
                let count = source.chars().filter(|c| *c == '\n').count() + 1;
                let numbers = (1..=count)
                    .map(|n| n.to_string())
                    .collect::<Vec<_>>()
                    .join("\n");
                let mut gutter = egui::Rect::NOTHING;
                let mut result = ui
                    .horizontal_top(|ui| {
                        gutter = egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(16, 4))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(numbers)
                                            .font(FontId::monospace(14.0))
                                            .color(Color32::from_gray(112)),
                                    )
                                    .selectable(false),
                                );
                            })
                            .response
                            .rect;
                        let backdrop = ui.painter().add(egui::Shape::Noop);
                        let result = egui::TextEdit::multiline(source)
                            .id(id)
                            .code_editor()
                            .lock_focus(true)
                            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 2)))
                            .font(FontId::monospace(14.0))
                            .desired_width(f32::INFINITY)
                            .desired_rows(34)
                            .layouter(&mut layouter)
                            .show(ui);
                        crate::st_guides::paint(
                            ui,
                            &result,
                            backdrop,
                            self.show_indent_guides,
                            self.highlight_current_line,
                        );
                        result
                    })
                    .inner;
                delimiters.paint(ui, &result, source);
                crate::online_values::paint_st(ui, &result, source);
                crate::debugger::paint_st(ui, &result, source, gutter, id);
                if let Some(hover) = hover {
                    hover.paint_occurrences(ui, &result, source);
                }
                if let Some(marks) = marks {
                    marks.paint(ui, &mut result, source, id, gutter, compiler_marks);
                }
                if let Some(hover) = hover {
                    pointer_definition = hover.show(ui, &result, source, id);
                }
                if let Some(range) = found.as_ref().or(home_range.as_ref()) {
                    let caret = result
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(range.start))
                        .translate(result.galley_pos.to_vec2());
                    ui.scroll_to_rect(caret, Some(egui::Align::Center));
                }
                result
            })
            .inner;
        self.search_selection = output
            .cursor_range
            .map(chars)
            .unwrap_or(0..0);
        if let Some(cursor) = pointer_definition {
            self.definition_request = Some(cursor);
            self.open = false;
        }
        if let Some(range) = output.cursor_range {
            if output.response.changed() || completion_trigger {
                self.manual = false;
            }
            if explicit {
                self.manual = true;
            }
            let fresh = self.project_completion(source, range.primary.index.0, dialect);
            if fresh.replace != self.completion.replace || fresh.hints != self.completion.hints {
                self.selected = 0;
            }
            // A queued text/paste event invalidates the previous replacement span.
            if output.response.changed() {
                accepted = None;
            }
            // Keep the previous replacement span for keyboard acceptance.
            if accepted.is_none() {
                self.completion = fresh;
            }
            if (output.response.changed() || completion_trigger || explicit) && !dismissed {
                self.open = !self.completion.hints.is_empty();
            }
            if range.primary.index != range.secondary.index {
                self.open = false;
            }
            if self.open && output.response.has_focus() && !self.completion.hints.is_empty() {
                let caret = output
                    .galley
                    .pos_from_cursor(range.primary)
                    .translate(output.galley_pos.to_vec2());
                if output.text_clip_rect.intersects(caret) {
                    let anchor = caret.left_bottom() + egui::vec2(0.0, 5.0);
                    egui::Area::new(id.with("suggestions"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(anchor)
                        .constrain(true)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                ui.set_width(420.0);
                                crate::theme::note(ui, 
                                    crate::i18n::tr("ST-forslag · Tab/Enter for å sette inn · Esc for å lukke"),
                                );
                                ui.separator();
                                egui::ScrollArea::vertical()
                                    .max_height(210.0)
                                    .show(ui, |ui| {
                                        for (index, hint) in
                                            self.completion.hints.iter().enumerate()
                                        {
                                            let response = ui.selectable_label(
                                                index == self.selected,
                                                &hint.label,
                                            );
                                            if index == self.selected {
                                                response.scroll_to_me(Some(egui::Align::Center));
                                            }
                                            if response.clicked() {
                                                accepted = Some(hint.clone());
                                            }
                                        }
                                    });
                                ui.separator();
                                if let Some(hint) = self.completion.hints.get(self.selected) {
                                    ui.label(&hint.detail);
                                    if let Some(page) =
                                        procerion_help::find(&hint.label, crate::i18n::code())
                                    {
                                        ui.weak(&page.summary);
                                        crate::theme::note(ui, crate::i18n::tr(
                                            "F1: hjelp med syntaks og eksempler",
                                        ));
                                    }
                                }
                            });
                        });
                }
            }
        }
        // Help for the keyword, data type or standard block under the mouse pointer.
        self.hovered_help = None;
        if let Some(pointer) = output.response.hover_pos() {
            let cursor = output.galley.cursor_from_pos(pointer - output.galley_pos).index.0;
            let word = crate::help_view::word_at(source, cursor);
            if let Some(page) = word
                .as_deref()
                .and_then(|word| procerion_help::find(word, crate::i18n::code()))
            {
                self.hovered_help = word;
                output.response.response.clone().on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(420.0);
                    ui.strong(&page.title);
                    ui.label(&page.summary);
                    ui.weak(crate::i18n::tr("F1: hjelp med syntaks og eksempler"));
                });
            }
        }
        let mut called_help = None;
        if !self.open && output.response.has_focus() {
            if let (Some(calls), Some(range)) = (
                &self.semantic_calls,
                output.cursor_range,
            ) {
                if self.calls_current(source) {
                    if let Some(help) = crate::signature_help::at(
                        source,
                        range.primary.index.0,
                        dialect,
                        &calls.functions,
                    ) {
                        let caret = output
                            .galley
                            .pos_from_cursor(range.primary)
                            .translate(output.galley_pos.to_vec2());
                        if output.text_clip_rect.intersects(caret) {
                            egui::Area::new(id.with("signature-help"))
                                .order(egui::Order::Foreground)
                                .fixed_pos(caret.left_bottom() + egui::vec2(0., 5.))
                                .constrain(true)
                                .show(ui.ctx(), |ui| {
                                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                                        ui.set_max_width(560.);
                                        ui.monospace(&help.signature);
                                        if let Some(parameter) = &help.parameter {
                                            ui.strong(parameter);
                                        }
                                        crate::theme::note(ui, crate::i18n::tr("Analysert kallsignatur"));
                                        // "[call · ]Name(parameters)": help for standard blocks
                                        // and functions such as TON or LIMIT.
                                        let called = help.signature.split('(').next().unwrap_or("");
                                        let called = called.rsplit("· ").next().unwrap_or("").trim();
                                        if let Some(page) = procerion_help::find(called, crate::i18n::code()) {
                                            called_help = Some(called.to_string());
                                            ui.weak(&page.summary);
                                            crate::theme::note(ui, crate::i18n::tr("F1: hjelp med syntaks og eksempler"));
                                        }
                                    });
                                });
                        }
                    }
                }
            }
        }
        self.called_help = called_help;
        if let Some(hint) = accepted {
            let mut undoer = output.state.undoer();
            if let Some(before) = output.state.cursor.char_range() {
                undoer.add_undo(&(before, source.clone()));
            }
            let snippet =
                crate::st_snippets::prepare(source, self.completion.replace.clone(), &hint.insert);
            let insert = snippet
                .as_ref()
                .map_or(hint.insert.as_str(), |snippet| snippet.insert.as_str());
            let position =
                st_language::apply_completion(source, self.completion.replace.clone(), insert);
            let selected = if hint.detail.contains(" literal ·") && matches!(insert, "''" | "\"\"")
            {
                position.saturating_sub(1)..position.saturating_sub(1)
            } else {
                snippet
                    .as_ref()
                    .map_or(position..position, |snippet| snippet.selection.clone())
            };
            if let Some(snippet) = &snippet {
                self.snippet_session.start(source, snippet);
            }
            let after = egui::text::CCursorRange::two(
                egui::text::CCursor::new(selected.start),
                egui::text::CCursor::new(selected.end),
            );
            undoer.add_undo(&(after, source.clone()));
            output.state.set_undoer(undoer);
            output.state.cursor.set_char_range(Some(after));
            output.state.store(ui.ctx(), id);
            output.response.request_focus();
            ui.memory_mut(|memory| {
                memory.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        ..Default::default()
                    },
                )
            });
            self.open = false;
            self.manual = false;
            if hint.insert.trim_end().ends_with(":=") || hint.insert.trim_end().ends_with("=>") {
                let mut next = st_language::complete_in_context(
                    source,
                    position,
                    dialect,
                    false,
                    &self.project_types,
                );
                self.value_globals(source, position, dialect, &mut next);
                self.variable_bindings(source, position, dialect, &mut next);
                self.completion = next;
                self.selected = 0;
                self.open = !self.completion.hints.is_empty();
            }
            ui.ctx().request_repaint();
        }
        let mut context_selection = self.search_selection.clone();
        if output.response.secondary_clicked() {
            if let Some(pointer) = output.response.interact_pointer_pos() {
                let cursor = output
                    .galley
                    .cursor_from_pos(pointer - output.galley_pos)
                    .index
                    .0;
                if context_selection.is_empty()
                    || cursor < context_selection.start
                    || cursor > context_selection.end
                {
                    context_selection = cursor..cursor;
                    let mut state =
                        egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(cursor),
                        )));
                    state.store(ui.ctx(), id);
                    self.search_selection = context_selection.clone();
                }
            }
        }
        let mut chosen_context = None;
        // An extension's command on the name at the caret («Show in Home Assistant»).
        let offer_name = symbol_name(source, context_selection.end, dialect);
        let mut chosen_offer = None;
        let mut chosen_cross = false;
        let watched: Vec<String> = crate::watch_requests::name_at(
            source,
            st_language::char_to_byte(source, context_selection.end),
            dialect,
        )
        .into_iter()
        .collect();
        procerion_ui::menu::context(&output.response, |ui| {
            if !watched.is_empty() {
                crate::watch_requests::menu(ui, &watched, None);
                ui.separator();
            }
            for (label, shortcut, action) in [
                (
                    crate::i18n::tr("Go to Symbol"),
                    if cfg!(target_os = "macos") {
                        "⌘⇧O"
                    } else {
                        "Ctrl+Shift+O"
                    },
                    ContextAction::GoToSymbol,
                ),
                ("Go to Definition", "F12", ContextAction::Definition),
                (crate::i18n::tr("Peek Definition"), "Alt+F12", ContextAction::Peek),
                ("Find References", "Shift+F12", ContextAction::References),
                (
                    "Find Symbol Name in Project",
                    "",
                    ContextAction::FindProjectName,
                ),
                (
                    "Find Declaration Name in Project",
                    "",
                    ContextAction::FindProjectDeclaration,
                ),
                (
                    "Symbol Information",
                    if cfg!(target_os = "macos") {
                        "⌘I"
                    } else {
                        "Ctrl+I"
                    },
                    ContextAction::Info,
                ),
            ] {
                if ui
                    .add(egui::Button::new(label).shortcut_text(shortcut))
                    .clicked()
                {
                    chosen_context = Some(action);
                    procerion_ui::menu::close(ui);
                }
            }
            if ui
                .add_enabled(
                    self.semantic_definitions && ui.is_enabled(),
                    egui::Button::new(crate::i18n::tr("Rename Symbol")).shortcut_text("F2"),
                )
                .on_disabled_hover_text(crate::i18n::tr("Check ST to enable analyzed symbol renaming."))
                .clicked()
            {
                chosen_context = Some(ContextAction::Rename);
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            let can_surround =
                crate::st_snippets::surround_if(source, context_selection.clone(), dialect)
                    .is_some();
            procerion_ui::menu::button(ui, crate::i18n::tr("Surround selection with…"), |ui| {
                for (name, kind) in [
                    ("IF … THEN", crate::st_snippets::Surround::If),
                    ("IF … THEN … ELSE", crate::st_snippets::Surround::IfElse),
                    ("WHILE … DO", crate::st_snippets::Surround::While),
                    ("FOR … DO", crate::st_snippets::Surround::For),
                    ("REPEAT … UNTIL", crate::st_snippets::Surround::Repeat),
                ] {
                    if ui
                        .add_enabled(can_surround, egui::Button::new(name))
                        .on_disabled_hover_text(
                            crate::i18n::tr("Select complete code lines outside comment/string boundaries."),
                        )
                        .clicked()
                    {
                        chosen_context = Some(ContextAction::Surround(kind));
                        procerion_ui::menu::close(ui);
                    }
                }
            });
            if offer_name.is_some() && ui.button(crate::i18n::tr("Kryssreferanse …")).clicked() {
                chosen_cross = true;
                procerion_ui::menu::close(ui);
            }
            if offer_name.is_some() {
                chosen_offer = crate::extension_setup::offer_menu(ui, "");
            }
        });
        if chosen_cross {
            self.cross_reference_request = offer_name.clone();
        }
        if let (Some(id), Some(name)) = (chosen_offer, offer_name) {
            self.offer_request = Some((id, name));
        }
        if let Some(action) = chosen_context {
            self.pending_context = Some((source.clone(), context_selection, action));
            self.open = false;
            ui.ctx().request_repaint();
        }
        let spacing_decision = self.spacing_preview.as_mut().and_then(|preview| {
            preview.show(
                ui.ctx(),
                id,
                preview.source == *source
                    && (!preview.requires_analysis() || self.semantic_definitions),
                dialect,
            )
        });
        if let Some(decision) = spacing_decision {
            let preview = self.spacing_preview.take().unwrap();
            let replacement_preview = preview.is_replacement();
            if preview.source == *source
                && (!preview.requires_analysis() || self.semantic_definitions)
            {
                match decision {
                    crate::st_spacing_preview::Decision::Apply => {
                        match preview.reviewed_edit(dialect) {
                            Ok(edit) => {
                                self.replace_source_at(
                                    ui.ctx(),
                                    id,
                                    source,
                                    edit.text,
                                    edit.selection,
                                );
                                self.snippet_session.cancel();
                                self.file_message = "Selected editor changes applied. Undo restores the previous source.".into();
                            }
                            Err(message) => self.file_message = message.into(),
                        }
                    }
                    crate::st_spacing_preview::Decision::Reveal(range) => {
                        self.deferred_location = Some((source.clone(), range, true));
                    }
                    crate::st_spacing_preview::Decision::Cancel => {}
                }
            }
            if replacement_preview {
                self.search.finish_preview();
            }
            output.response.request_focus();
            ui.ctx().request_repaint();
        }
        let peek_was_open = self.peek.open;
        let peek_current = self.peek.source == *source
            && (!self.peek.semantic
                || self.peek.definition.as_ref().is_none_or(|preview| {
                    self.semantic_hover
                        .as_ref()
                        .is_some_and(|model| model.preview_current(source, preview))
                }));
        if self.peek.show(ui.ctx(), id, peek_current, dialect) {
            if self.peek.semantic {
                self.pending_context = Some((
                    source.clone(),
                    self.peek.cursor..self.peek.cursor,
                    ContextAction::Definition,
                ));
            } else {
                self.pending_location = self.peek.target.clone();
            }
            ui.ctx().request_repaint();
        }
        if peek_was_open && !self.peek.open {
            output.response.request_focus();
        }
        let palette_was_open = self.command_palette.open;
        let writable = ui.is_enabled();
        let semantic = self.semantic_definitions;
        let origin = self.command_origin.as_ref();
        if let Some(action) = self.command_palette.show(ui.ctx(), id, |action| {
            let Some((snapshot, selected)) = origin.filter(|(snapshot, _)| snapshot == source)
            else {
                return Some("Source changed. Close and reopen the command palette.");
            };
            let _ = snapshot;
            match action {
                ContextAction::PreviewReindent if !writable => Some("This editor is read-only."),
                ContextAction::NormalizeSpacing
                | ContextAction::NormalizeSpacingSelection
                | ContextAction::PreviewSpacing
                    if !writable =>
                {
                    Some("This editor is read-only.")
                }
                ContextAction::NormalizeSpacing
                | ContextAction::NormalizeSpacingSelection
                | ContextAction::PreviewSpacing
                    if !semantic =>
                {
                    Some("Check ST before normalizing assignment spacing.")
                }
                ContextAction::NormalizeSpacingSelection if selected.is_empty() => {
                    Some("Select ST lines to normalize assignment spacing.")
                }
                ContextAction::Surround(_)
                | ContextAction::Snippet(_)
                | ContextAction::Rename
                | ContextAction::Reindent
                    if !writable =>
                {
                    Some("This editor is read-only.")
                }
                ContextAction::Surround(_)
                    if crate::st_snippets::surround_if(source, selected.clone(), dialect)
                        .is_none() =>
                {
                    Some("Select code lines outside comment/string boundaries to surround them.")
                }
                ContextAction::FindProjectName | ContextAction::FindProjectDeclaration
                    if symbol_name(source, selected.end, dialect).is_none() =>
                {
                    Some("Place the caret on an identifier in code.")
                }
                ContextAction::Rename if !semantic => {
                    Some(crate::i18n::tr("Check ST to enable analyzed symbol renaming."))
                }
                ContextAction::Snippet(index) => {
                    let Some((_, body)) = st_language::SNIPPETS.get(index) else {
                        return Some("This snippet is unavailable.");
                    };
                    crate::st_snippets::insertion_problem(source, selected, dialect).or_else(|| {
                        crate::st_snippets::insertion_range(source, selected.clone(), body, dialect)
                            .is_none()
                            .then_some("Select a valid insertion position.")
                    })
                }
                _ => None,
            }
        }) {
            if let Some((snapshot, selected)) = self.command_origin.take() {
                self.pending_context = Some((snapshot, selected, action));
                ui.ctx().request_repaint();
            }
        }
        if palette_was_open && !self.command_palette.open {
            self.command_origin = None;
            output.response.request_focus();
        }
        if !focused && !output.response.has_focus() {
            self.open = false;
        }
        let range = egui::text_edit::TextEditState::load(ui.ctx(), id)
            .and_then(|state| state.cursor.char_range());
        if let Some(selected) = range.as_ref() {
            let selected = chars(*selected);
            self.snippet_session.sync(source, &selected);
        }
        let occurrence_cursor = range
            .as_ref()
            .filter(|range| range.primary.index == range.secondary.index)
            .map(|range| range.primary.index.0);
        let occurrence = occurrence_cursor.and_then(|cursor| self.semantic_hover.as_ref()?.occurrence_summary(source, cursor))
            .map(|summary| (format!("{} · {}/{}", summary.name, summary.current, summary.total), summary.current,
                format!("{} · {} analyzed occurrences in this source. Amber: assignment target. Blue: declaration or use. F6 / Shift+F6 navigate occurrences.", summary.datatype, summary.total)));
        let (line, column, selected) = range
            .map(|range| {
                crate::st_position::position(source, range.primary.index.0, range.secondary.index.0)
            })
            .unwrap_or((1, 1, 0));
        ui.horizontal(|ui| {
            if ui
                .small_button(format!(
                    "{} {line} · {} {column}",
                    crate::i18n::tr("Linje"),
                    crate::i18n::tr("Kolonne")
                ))
                .clicked()
            {
                self.goto.open();
            }
            crate::theme::note(ui, format!("{}: {selected}", crate::i18n::tr("Markerte tegn")));
            if self.snippet_session.active() {
                ui.weak("Snippet · Tab / Shift+Tab · Esc");
            }
            if let Some((label, _current, tooltip)) = occurrence {
                let mut chosen = None;
                procerion_ui::menu::button(ui, label, |ui| {
                    ui.set_width((ui.ctx().content_rect().width() - 80.).clamp(240., 700.));
                    ui.weak(crate::i18n::tr("Analyzed occurrences in this source"));
                    ui.checkbox(&mut self.occurrence_writes_only, crate::i18n::tr("Writes only"));
                    if let (Some(model), Some(cursor)) = (&self.semantic_hover, occurrence_cursor) {
                        let rows =
                            model.occurrence_rows(source, cursor, self.occurrence_writes_only);
                        ui.weak(crate::i18n::format("{} locations", &[&(rows.len()).to_string()]));
                        if rows.is_empty() {
                            ui.weak(crate::i18n::tr("No assignment targets for this symbol in the current source."));
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("st-occurrence-picker")
                            .max_height(260.)
                            .show(ui, |ui| {
                                for row in rows {
                                    let label = format!(
                                        "{}:{} · {}  {}",
                                        row.line,
                                        row.column,
                                        row.access.label(),
                                        row.preview
                                    );
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(label).monospace(),
                                            )
                                            .selected(row.current)
                                            .min_size(egui::vec2(ui.available_width(), 24.))
                                            .wrap_mode(egui::TextWrapMode::Truncate),
                                        )
                                        .on_hover_text(format!(
                                            "{}:{} · {}\n{}",
                                            row.line,
                                            row.column,
                                            row.access.label(),
                                            row.preview
                                        ))
                                        .clicked()
                                    {
                                        chosen = Some(row.start);
                                        procerion_ui::menu::close(ui);
                                    }
                                }
                            });
                    }
                })
                .response
                .on_hover_text(tooltip);
                if let Some(cursor) = chosen {
                    self.pending_location = Some(cursor..cursor);
                }
            }
        });
    }
}
impl StEditor {
    fn symbol_info_window(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
    ) -> Option<std::ops::Range<usize>> {
        let Some((snapshot, info)) = &self.symbol_info else {
            return None;
        };
        let mut open = true;
        let mut chosen = None;
        egui::Window::new(crate::i18n::tr("Symbolinformasjon"))
            .id(ui.make_persistent_id("st-symbol-info"))
            .open(&mut open)
            .default_width(360.)
            .show(ui.ctx(), |ui| {
                if snapshot != source {
                    ui.label(crate::i18n::tr("Kilden er endret; åpne symbolinfo på nytt"));
                    return;
                }
                let Some(info) = info else {
                    ui.label(crate::i18n::tr(
                        "Ingen entydig lokal symboldeklarasjon funnet",
                    ));
                    return;
                };
                ui.strong(&info.name);
                ui.monospace(format!(
                    "{} : {}",
                    info.name,
                    info.declared_type.chars().take(500).collect::<String>()
                ));
                ui.label(format!(
                    "{} · {} {}",
                    info.section,
                    crate::i18n::tr("Linje"),
                    info.line
                ));
                crate::theme::note(ui, crate::i18n::tr(
                    "Deklarert i kildekoden; type og bibliotek er ikke verifisert",
                ));
                if ui.button(crate::i18n::tr("Gå til deklarasjon")).clicked() {
                    chosen = Some(info.declaration.clone());
                }
            });
        if !open || chosen.is_some() {
            self.symbol_info = None;
        }
        chosen
    }
    fn replace_source(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        source: &mut String,
        text: String,
    ) {
        self.replace_source_at(ctx, id, source, text, 0..0);
    }
    fn replace_source_at(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        source: &mut String,
        text: String,
        selection: std::ops::Range<usize>,
    ) {
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let mut undoer = state.undoer();
        let cursor = state
            .cursor
            .char_range()
            .unwrap_or_else(|| egui::text::CCursorRange::one(egui::text::CCursor::new(0)));
        undoer.add_undo(&(cursor, source.clone()));
        *source = text;
        let after = egui::text::CCursorRange::two(
            egui::text::CCursor::new(selection.start),
            egui::text::CCursor::new(selection.end),
        );
        undoer.add_undo(&(after, source.clone()));
        state.set_undoer(undoer);
        state.cursor.set_char_range(Some(after));
        state.store(ctx, id);
        ctx.memory_mut(|m| m.request_focus(id));
        self.open = false;
        self.cached = None;
    }
}

fn symbol_name(source: &str, cursor: usize, dialect: Dialect) -> Option<String> {
    if cursor > source.chars().count() {
        return None;
    }
    let byte = st_language::char_to_byte(source, cursor);
    st_language::lex(source, dialect)
        .into_iter()
        .find(|token| {
            token.kind == Kind::Identifier && token.bytes.start <= byte && byte <= token.bytes.end
        })
        .map(|token| source[token.bytes].to_owned())
        .filter(|name| name.chars().count() <= 256)
}
/// The selected characters as positions in the text, whichever way they were selected.
pub fn chars(range: egui::text::CCursorRange) -> std::ops::Range<usize> {
    let sorted = range.as_sorted_char_range();
    sorted.start.0..sorted.end.0
}

pub(crate) fn highlight(source: &str, dialect: Dialect, dark: bool) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for token in st_language::lex(source, dialect) {
        let color = match (token.kind, dark) {
            (Kind::Keyword, true) => Color32::from_rgb(198, 151, 231),
            (Kind::Type, true) => Color32::from_rgb(85, 202, 245),
            (Kind::Comment, true) => Color32::from_rgb(126, 184, 119),
            (Kind::String, true) => Color32::from_rgb(242, 190, 94),
            (Kind::Number, true) => Color32::from_rgb(147, 215, 157),
            (Kind::Extension, true) => Color32::from_rgb(230, 188, 105),
            (Kind::Keyword, false) => Color32::from_rgb(110, 40, 150),
            (Kind::Type, false) => Color32::from_rgb(0, 110, 115),
            (Kind::Comment, false) => Color32::from_rgb(65, 115, 55),
            (Kind::String, false) => Color32::from_rgb(150, 65, 30),
            (Kind::Number, false) => Color32::from_rgb(50, 110, 40),
            (Kind::Extension, false) => Color32::from_rgb(135, 85, 0),
            (_, true) => Color32::from_rgb(228, 235, 242),
            (_, false) => Color32::from_rgb(35, 40, 50),
        };
        job.append(
            &source[token.bytes],
            0.0,
            TextFormat {
                font_id: FontId::monospace(14.0),
                color,
                ..Default::default()
            },
        );
    }
    job
}

#[cfg(test)]
mod tests {
    #[test]
    fn find_next_and_previous_continue_from_selected_occurrence() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "foo foo foo".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.reveal(4..7);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F3, egui::Modifiers::NONE)],
        );
        assert_eq!(source, "foo foo foo");
        assert_eq!(editor.search.current_for_test(), Some(2));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F3, egui::Modifiers::SHIFT)],
        );
        assert_eq!(editor.search.current_for_test(), Some(1));
    }

    #[test]
    fn find_prefills_selected_text_from_keyboard_and_context() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM Main\nVAR PumpCount:INT; END_VAR\nEND_PROGRAM".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.reveal(17..26);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F, egui::Modifiers::COMMAND)],
        );
        assert_eq!(editor.search.query_for_test(), "PumpCount");
        editor.pending_context = Some((source.clone(), 0..7, ContextAction::Find));
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.search.query_for_test(), "PROGRAM");
        assert_eq!(source, original);
    }

    use super::*;
    #[test]
    fn ordinary_analyzed_globals_complete_in_varless_bodies_and_reject_header_changes() {
        for changed_header in [false, true] {
            let ctx = egui::Context::default();
            let original = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
            let mut source = if changed_header {
                original.replace("Main", "Other")
            } else {
                original.clone()
            };
            let mut editor = StEditor {
                semantic_globals: Some(crate::semantic_completion::Globals {
                    source: original,
                    context: String::new(),
                    hints: vec![st_language::Hint {
                        label: "GvlCounter".into(),
                        insert: "GvlCounter".into(),
                        detail: "variable · DINT · analyzed global · GVL:1".into(),
                    }],
                }),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text("Gv".into())],
            );
            assert_eq!(
                editor
                    .completion
                    .hints
                    .iter()
                    .any(|hint| hint.insert == "GvlCounter"),
                !changed_header
            );
            if !changed_header {
                assert!(editor.open);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                );
                assert_eq!(source, "PROGRAM Main\nGvlCounter\nEND_PROGRAM");
            }
        }
    }
    #[test]
    fn project_completion_cache_tracks_changed_symbols_and_global_candidates() {
        let source = "PROGRAM Main\nShared := \nEND_PROGRAM";
        let cursor = source.find("\nEND_PROGRAM").unwrap();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"Shared","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(source, source, symbols),
            ..Default::default()
        };
        assert!(editor
            .project_completion(source, cursor, Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "TRUE"));
        editor.project_completion(source, cursor, Dialect::Portable);
        assert_eq!(editor.project_completion_runs, 1);
        editor.semantic_calls.as_mut().unwrap().functions[0].datatype = "INT".into();
        assert!(!editor
            .project_completion(source, cursor, Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "TRUE"));
        assert_eq!(editor.project_completion_runs, 2);
        editor.semantic_calls = None;
        assert!(!editor
            .project_completion(source, cursor, Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "TRUE"));
        assert_eq!(editor.project_completion_runs, 3);
        let source = "PROGRAM Main\nSh\nEND_PROGRAM";
        let cursor = source.find("\nEND_PROGRAM").unwrap();
        editor.semantic_globals = Some(crate::semantic_completion::Globals {
            source: source.into(),
            context: String::new(),
            hints: vec![st_language::Hint {
                label: "SharedFirst".into(),
                insert: "SharedFirst".into(),
                detail: "analyzed global".into(),
            }],
        });
        assert!(editor
            .project_completion(source, cursor, Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "SharedFirst"));
        editor.semantic_globals.as_mut().unwrap().hints[0] = st_language::Hint {
            label: "SharedSecond".into(),
            insert: "SharedSecond".into(),
            detail: "analyzed global".into(),
        };
        let completion = editor.project_completion(source, cursor, Dialect::Portable);
        assert!(completion
            .hints
            .iter()
            .any(|hint| hint.insert == "SharedSecond"));
        assert!(!completion
            .hints
            .iter()
            .any(|hint| hint.insert == "SharedFirst"));
    }
    #[test]
    fn declaration_cache_reuses_source_parsing_but_compares_latest_analysis() {
        let source = "PROGRAM Main VAR Flag:BOOL; END_VAR Flag := TRUE; END_PROGRAM";
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(source, source, vec![]),
            ..Default::default()
        };
        assert!(editor.calls_current(source));
        assert!(editor.calls_current(source));
        assert_eq!(editor.declaration_runs.get(), 1);
        let body = source.replace("Flag := TRUE", "Flag := FALSE");
        assert!(editor.calls_current(&body));
        assert_eq!(editor.declaration_runs.get(), 2);
        let changed = body.replace("Flag:BOOL", "Flag:INT");
        assert!(!editor.calls_current(&changed));
        assert!(!editor.calls_current(&changed));
        assert_eq!(editor.declaration_runs.get(), 3);
        editor.semantic_calls = crate::signature_help::Calls::new(&changed, &changed, vec![]);
        assert!(editor.calls_current(&changed));
        assert_eq!(editor.declaration_runs.get(), 3);
        assert!(!editor.calls_current("PROGRAM"));
        assert!(!editor.calls_current("PROGRAM"));
        assert_eq!(editor.declaration_runs.get(), 4);
        editor.semantic_calls = None;
        assert!(!editor.calls_current(&changed));
    }
    #[test]
    fn source_completion_cache_reuses_only_identical_inputs_and_owns_its_hints() {
        let source = "PROGRAM Main VAR Flag:BOOL; END_VAR Flag := ";
        let cursor = source.chars().count();
        let mut editor = StEditor::default();
        let mut first = editor.source_completion(source, cursor, Dialect::Portable);
        assert!(first.hints.iter().any(|hint| hint.insert == "TRUE"));
        first.hints.clear();
        let second = editor.source_completion(source, cursor, Dialect::Portable);
        assert!(second.hints.iter().any(|hint| hint.insert == "TRUE"));
        assert_eq!(editor.source_completion_runs, 1);
        editor.source_completion(source, cursor - 1, Dialect::Portable);
        assert_eq!(editor.source_completion_runs, 2);
        editor.source_completion(
            &source.replace("BOOL", "INT"),
            cursor - 1,
            Dialect::Portable,
        );
        assert_eq!(editor.source_completion_runs, 3);
        editor.source_completion(source, cursor, Dialect::Portable);
        let runs = editor.source_completion_runs;
        editor.manual = true;
        editor.source_completion(source, cursor, Dialect::Portable);
        assert_eq!(editor.source_completion_runs, runs + 1);
        editor.source_completion(source, cursor, Dialect::Codesys);
        assert_eq!(editor.source_completion_runs, runs + 2);
        editor.project_types = "TYPE TFlag:BOOL; END_TYPE".into();
        editor.source_completion(source, cursor, Dialect::Codesys);
        assert_eq!(editor.source_completion_runs, runs + 3);
        let source = "PROGRAM Main VAR Flag:TFlag; END_VAR Flag := ";
        assert!(editor
            .source_completion(source, source.len(), Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "TRUE"));
        editor.project_types = "TYPE TFlag:INT; END_TYPE".into();
        assert!(!editor
            .source_completion(source, source.len(), Dialect::Portable)
            .hints
            .iter()
            .any(|hint| hint.insert == "TRUE"));
    }
    #[test]
    fn large_source_index_field_completion_accepts_tab_without_changing_declarations() {
        let ctx = egui::Context::default();
        let declarations = (0..2000)
            .map(|index| format!("Signal{index:04}:BOOL;\n"))
            .collect::<String>();
        let fields = (0..200)
            .map(|index| format!("Flag{index:03}:BOOL;\n"))
            .collect::<String>();
        let mut source=format!("PROGRAM Main\nVAR\n{declarations}Flags:ARRAY[0..7] OF BOOL; Plant:TPlant; END_VAR\n\nEND_PROGRAM");
        let before = source.clone();
        let mut editor = StEditor {
            project_types: format!(
                "TYPE TIndex:DINT; TPlant:STRUCT {fields} Index:TIndex; END_STRUCT END_TYPE"
            ),
            ..Default::default()
        };
        editor.semantic_calls = crate::signature_help::Calls::new(&source, &source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        let start = std::time::Instant::now();
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Flags[Plant.In".into())],
        );
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "Index");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        eprintln!("large editor input + Tab: {:?}", start.elapsed());
        assert_eq!(source, before.replacen("\n\n", "\nFlags[Plant.Index\n", 1));
        frame(&ctx, &mut editor, &mut source, vec![]);
        let runs = editor.source_completion_runs;
        let declarations = editor.declaration_runs.get();
        let project_runs = editor.project_completion_runs;
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.source_completion_runs, runs);
        assert_eq!(editor.declaration_runs.get(), declarations);
        assert_eq!(editor.project_completion_runs, project_runs);
    }
    #[test]
    fn global_index_member_hints_filter_even_empty_prefix_results_and_accept_tab() {
        for prefix in ["In", "En"] {
            let ctx = egui::Context::default();
            let mut source =
                "PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; END_VAR\n\nEND_PROGRAM".to_owned();
            let symbols=serde_json::from_value(serde_json::json!([
                {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
            ])).unwrap();
            let mut editor = StEditor {
                project_types: "TYPE TPlant:STRUCT Index:INT; Enabled:BOOL; END_STRUCT END_TYPE"
                    .into(),
                semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(format!("Flags[Plant.{prefix}"))],
            );
            if prefix == "En" {
                assert!(editor.completion.hints.is_empty());
            } else {
                assert_eq!(editor.completion.hints.len(), 1);
                assert_eq!(editor.completion.hints[0].insert, "Index");
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                );
                assert!(source.contains("Flags[Plant.Index\n"), "{source}");
            }
        }
    }
    #[test]
    fn analyzed_global_struct_index_fields_preserve_member_and_value_completion() {
        for (input, candidate) in [
            ("Sensors[Plant.Index].En", "Enabled"),
            ("Sensors[Plant.Index].Enabled := ", "TRUE"),
        ] {
            for stale in [false, true] {
                let ctx = egui::Context::default();
                let mut source =
                    "PROGRAM Main\nVAR Sensors:ARRAY[0..2] OF TData; END_VAR\n\nEND_PROGRAM"
                        .to_owned();
                let symbols=serde_json::from_value(serde_json::json!([
                    {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
                ])).unwrap();
                let mut editor=StEditor {project_types:"TYPE TData:STRUCT Enabled:BOOL; END_STRUCT TPlant:STRUCT Index:INT; END_STRUCT END_TYPE".into(),semantic_calls:crate::signature_help::Calls::new(&source,&source,symbols),..Default::default()};
                if stale {
                    source = source.replace("Main", "Changed");
                }
                frame(&ctx, &mut editor, &mut source, vec![]);
                let cursor = source.find("\n\n").unwrap() + 1;
                editor.reveal(cursor..cursor);
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(input.into())],
                );
                let found = editor
                    .completion
                    .hints
                    .iter()
                    .position(|hint| hint.insert == candidate);
                assert_eq!(found.is_some(), !stale, "{input}");
                if let Some(index) = found {
                    editor.selected = index;
                    frame(
                        &ctx,
                        &mut editor,
                        &mut source,
                        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                    );
                    let expected = if candidate == "Enabled" {
                        "Sensors[Plant.Index].Enabled"
                    } else {
                        "Sensors[Plant.Index].Enabled := TRUE"
                    };
                    assert!(
                        source.contains(&format!("\n{expected}\nEND_PROGRAM")),
                        "{source}"
                    );
                }
            }
        }
    }
    #[test]
    fn direct_global_bool_and_text_literals_accept_tab_and_text_enters_quotes() {
        for (datatype, literal, suffix) in [
            ("BOOL", "TRUE", ""),
            ("STRING(80)", "''", "Jan"),
            ("WSTRING(40)", "\"\"", "Jan"),
        ] {
            let ctx = egui::Context::default();
            let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
            let symbols=serde_json::from_value(serde_json::json!([
                {"name":"SharedValue","kind":"variable","scope":"GLOBAL","datatype":datatype,"location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
            ])).unwrap();
            let mut editor = StEditor {
                semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text("SharedValue := ".into())],
            );
            editor.selected = editor
                .completion
                .hints
                .iter()
                .position(|hint| hint.insert == literal)
                .unwrap();
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            assert_eq!(
                source,
                format!("PROGRAM Main\nSharedValue := {literal}\nEND_PROGRAM")
            );
            if !suffix.is_empty() {
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(suffix.into())],
                );
                let quote = literal.chars().next().unwrap();
                assert_eq!(
                    source,
                    format!("PROGRAM Main\nSharedValue := {quote}{suffix}{quote}\nEND_PROGRAM")
                );
            }
        }
    }
    #[test]
    fn global_enum_values_accept_tab_for_assignment_and_comparisons() {
        for input in [
            "CurrentMode := Mode_R",
            "IF CurrentMode = Mode_R",
            "IF CurrentMode <> Mode_R",
        ] {
            for stale in [false, true] {
                let ctx = egui::Context::default();
                let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
                let symbols = serde_json::from_value(serde_json::json!([
                    {"name":"CurrentMode","kind":"variable","scope":"GLOBAL","datatype":"TModeAlias","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
                ])).unwrap();
                let mut editor = StEditor {
                    project_types:
                        "TYPE TMode:(Mode_Idle,Mode_Run,Mode_Fault); TModeAlias:TMode; END_TYPE"
                            .into(),
                    semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                    ..Default::default()
                };
                if stale {
                    source = source.replace("Main", "Changed");
                }
                frame(&ctx, &mut editor, &mut source, vec![]);
                let cursor = source.find("\n\n").unwrap() + 1;
                editor.reveal(cursor..cursor);
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(input.into())],
                );
                let found = editor
                    .completion
                    .hints
                    .iter()
                    .position(|hint| hint.insert == "Mode_Run");
                assert_eq!(found.is_some(), !stale, "{input}");
                if let Some(index) = found {
                    editor.selected = index;
                    frame(
                        &ctx,
                        &mut editor,
                        &mut source,
                        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                    );
                    assert_eq!(source, format!("PROGRAM Main\n{input}un\nEND_PROGRAM"));
                }
            }
        }
    }
    #[test]
    fn global_enum_case_labels_accept_tab_and_reject_stale_snapshots() {
        for selector in ["Mode", "Plant.Mode"] {
            for stale in [false, true] {
                let ctx = egui::Context::default();
                let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
                let symbols = serde_json::from_value(serde_json::json!([
                    {"name":"Mode","kind":"variable","scope":"GLOBAL","datatype":"TModeAlias","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}},
                    {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":2,"column":1,"message":"","code_line":""}}
                ])).unwrap();
                let mut editor = StEditor {
                    project_types: "TYPE TMode:(Mode_Idle,Mode_Run,Mode_Fault); TModeAlias:TMode; TPlant:STRUCT Mode:TModeAlias; END_STRUCT END_TYPE".into(),
                    semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                    ..Default::default()
                };
                if stale {
                    source = source.replace("Main", "Changed");
                }
                frame(&ctx, &mut editor, &mut source, vec![]);
                let cursor = source.find("\n\n").unwrap() + 1;
                editor.reveal(cursor..cursor);
                frame(&ctx, &mut editor, &mut source, vec![]);
                let input = format!("CASE {selector} OF\nMode_Idle: ;\nMode_R");
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(input.clone())],
                );
                let found = editor
                    .completion
                    .hints
                    .iter()
                    .position(|hint| hint.insert == "Mode_Run");
                assert_eq!(found.is_some(), !stale, "{selector}");
                if let Some(index) = found {
                    editor.selected = index;
                    frame(
                        &ctx,
                        &mut editor,
                        &mut source,
                        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                    );
                    assert_eq!(source, format!("PROGRAM Main\n{}un\nEND_PROGRAM", input));
                }
            }
        }
    }
    #[test]
    fn global_named_struct_fields_and_bool_values_accept_tab_with_snapshot_guards() {
        for (input, candidate, expected) in [
            ("Plant.State.En", "Enabled", "Plant.State.Enabled"),
            (
                "Plant.State.Enabled := ",
                "TRUE",
                "Plant.State.Enabled := TRUE",
            ),
            ("Plant.State.Name := ", "''", "Plant.State.Name := ''"),
        ] {
            for stale in [false, true] {
                let ctx = egui::Context::default();
                let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
                let symbols = serde_json::from_value(serde_json::json!([
                    {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
                ])).unwrap();
                let mut editor = StEditor {
                    project_types: "TYPE TData:STRUCT Enabled:BOOL; Name:STRING(80); END_STRUCT TPlant:STRUCT State:TData; END_STRUCT END_TYPE".into(),
                    semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                    ..Default::default()
                };
                if stale {
                    source = source.replace("Main", "Renamed");
                }
                frame(&ctx, &mut editor, &mut source, vec![]);
                let cursor = source.find("\n\n").unwrap() + 1;
                editor.reveal(cursor..cursor);
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(input.into())],
                );
                let found = editor
                    .completion
                    .hints
                    .iter()
                    .position(|hint| hint.insert == candidate);
                assert_eq!(found.is_some(), !stale, "{input}");
                if let Some(index) = found {
                    editor.selected = index;
                    frame(
                        &ctx,
                        &mut editor,
                        &mut source,
                        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                    );
                    assert_eq!(source, format!("PROGRAM Main\n{expected}\nEND_PROGRAM"));
                }
            }
        }
    }
    #[test]
    fn global_struct_array_field_bounds_and_bool_values_complete_with_tab() {
        for (input, expected, candidate) in [
            ("Plant.Sensors[", "Plant.Sensors[-1]", "-1"),
            (
                "Plant.Sensors[0].Enabled := ",
                "Plant.Sensors[0].Enabled := TRUE",
                "TRUE",
            ),
        ] {
            let ctx = egui::Context::default();
            let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
            let symbols = serde_json::from_value(serde_json::json!([
                {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
            ])).unwrap();
            let mut editor = StEditor {
                project_types: "TYPE TData:STRUCT Enabled:BOOL; END_STRUCT TPlant:STRUCT Sensors:ARRAY[-1..3] OF TData; END_STRUCT END_TYPE".into(),
                semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            if let Some(receiver) = input.strip_suffix('[') {
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(receiver.into())],
                );
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text("[".into())],
                );
            } else {
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(input.into())],
                );
            }
            assert!(editor.open, "{input}");
            editor.selected = editor
                .completion
                .hints
                .iter()
                .position(|hint| hint.insert == candidate)
                .unwrap();
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            assert_eq!(source, format!("PROGRAM Main\n{expected}\nEND_PROGRAM"));
        }
    }
    #[test]
    fn global_array_value_completion_does_not_require_or_insert_local_declarations() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"GlobalFlags","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"BOOL","array_bounds":[0,2],"location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("GlobalFlags[0] := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert_eq!(source, "PROGRAM Main\nGlobalFlags[0] := TRUE\nEND_PROGRAM");
    }
    #[test]
    fn global_array_index_member_and_value_completion_work_as_one_keyboard_flow() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR i:INT; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"GlobalSensors","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"TData","array_bounds":[0,2],"location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}},
            {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":2,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            project_types: "TYPE TData:STRUCT Enabled:BOOL; Name:STRING(80); END_STRUCT END_TYPE"
                .into(),
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("GlobalSensors".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("[".into())],
        );
        for value in ["0", "2", "i", "GlobalIndex"] {
            assert!(
                editor
                    .completion
                    .hints
                    .iter()
                    .any(|hint| hint.insert == value),
                "{value}"
            );
        }
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("GlobalSensors[0]"), "{source}");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("]".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(".".into())],
        );
        assert!(editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Enabled"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(
            source.contains("GlobalSensors[0].Enabled := TRUE"),
            "{source}"
        );
        assert!(!source.contains("GlobalSensors : ARRAY"));
    }
    #[test]
    fn member_completion_after_analyzed_global_index_preserves_original_receiver() {
        for stale in [false, true] {
            let ctx = egui::Context::default();
            let mut source =
                "PROGRAM Main\nVAR Sensors:TSensors; END_VAR\n\nEND_PROGRAM".to_owned();
            let symbols=serde_json::from_value(serde_json::json!([
                {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
            ])).unwrap();
            let mut editor=StEditor {project_types:"TYPE TData:STRUCT Enabled:BOOL; Name:STRING(80); END_STRUCT TSensors:ARRAY[0..2] OF TData; END_TYPE".into(),semantic_calls:crate::signature_help::Calls::new(&source,&source,symbols),..Default::default()};
            if stale {
                source = source.replace("Sensors:TSensors;", "Sensors:TSensors; Extra:BOOL;");
            }
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text("Sensors[GlobalIndex].En".into())],
            );
            assert_eq!(
                editor
                    .completion
                    .hints
                    .iter()
                    .any(|hint| hint.insert == "Enabled"),
                !stale
            );
            if !stale {
                assert!(editor.open);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                );
                assert!(
                    source.contains("Sensors[GlobalIndex].Enabled\n"),
                    "{source}"
                );
                assert!(!source.contains("GlobalIndex : INT;"));
            }
        }
    }
    #[test]
    fn analyzed_global_case_index_accepts_unused_enum_labels_in_original_source() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Modes:TModes; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            project_types:
                "TYPE TMode:(Mode_Idle,Mode_Run,Mode_Fault); TModes:ARRAY[0..2] OF TMode; END_TYPE"
                    .into(),
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(
                "CASE Modes[GlobalIndex] OF Mode_Idle: Modes[0]:=Mode_Idle;\nMode_R".into(),
            )],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Mode_Run");
        assert!(!editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Mode_Idle"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains(";\nMode_Run\nEND_PROGRAM"), "{source}");
        assert!(!source.contains("GlobalIndex : INT;"));
    }
    #[test]
    fn analyzed_global_indices_enable_element_value_hints_only_for_current_integer_symbols() {
        for (text, expected) in [
            ("Flags[GlobalIndex] := ", "Flags[GlobalIndex] := TRUE"),
            ("IF Flags[GlobalIndex] = ", "IF Flags[GlobalIndex] = TRUE"),
            ("Names[GlobalIndex] := ", "Names[GlobalIndex] := ''"),
        ] {
            for datatype in ["INT", "BOOL"] {
                let ctx = egui::Context::default();
                let mut source="PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; Names:ARRAY[0..7] OF STRING(80); END_VAR\n\nEND_PROGRAM".to_owned();
                let symbols=serde_json::from_value(serde_json::json!([
                    {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":datatype,"location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
                ])).unwrap();
                let mut editor = StEditor {
                    semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                    ..Default::default()
                };
                frame(&ctx, &mut editor, &mut source, vec![]);
                let cursor = source.find("\n\n").unwrap() + 1;
                editor.reveal(cursor..cursor);
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text(text.into())],
                );
                if datatype == "INT" {
                    assert!(editor.open);
                    assert!(editor
                        .completion
                        .hints
                        .iter()
                        .any(|hint| hint.detail.contains("analyzed typed value")));
                    frame(
                        &ctx,
                        &mut editor,
                        &mut source,
                        vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                    );
                    assert!(source.contains(expected), "{source}");
                } else {
                    assert!(!editor
                        .completion
                        .hints
                        .iter()
                        .any(|hint| hint.detail.contains("analyzed typed value")));
                }
            }
        }
    }
    #[test]
    fn analyzed_global_integer_index_is_offered_only_with_current_declarations() {
        for stale in [false, true] {
            let ctx = egui::Context::default();
            let mut source="PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; LocalIndex:INT; END_VAR\nFlags[Gv]\nEND_PROGRAM".to_owned();
            let symbols=serde_json::from_value(serde_json::json!([
                {"name":"GvlIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}},
                {"name":"GvlFlag","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":2,"column":1,"message":"","code_line":""}}
            ])).unwrap();
            let mut editor = StEditor {
                semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
                ..Default::default()
            };
            if stale {
                source = source.replace("LocalIndex:INT", "LocalIndex:BOOL");
            }
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.rfind("Gv]").unwrap() + 2;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            assert_eq!(
                editor
                    .completion
                    .hints
                    .iter()
                    .any(|hint| hint.insert == "GvlIndex"),
                !stale
            );
            assert!(!editor
                .completion
                .hints
                .iter()
                .any(|hint| hint.insert == "GvlFlag"));
            if !stale {
                editor.open = true;
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
                );
                assert!(source.contains("Flags[GvlIndex]"), "{source}");
            }
        }
    }
    #[test]
    fn array_index_context_blocks_untyped_global_candidates_even_with_empty_results() {
        for (prefix, global) in [("Co", "CounterFlag"), ("No", "NoWrongType")] {
            let ctx = egui::Context::default();
            let mut source=format!("PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; Counter:INT; END_VAR\nFlags[{prefix}]\nEND_PROGRAM");
            let mut editor = StEditor {
                semantic_globals: Some(crate::semantic_completion::Globals {
                    source: source.clone(),
                    context: String::new(),
                    hints: vec![st_language::Hint {
                        label: global.into(),
                        insert: global.into(),
                        detail: "variable · BOOL · analyzed global · GVL:1".into(),
                    }],
                }),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.rfind(prefix).unwrap() + prefix.len();
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            assert!(!editor
                .completion
                .hints
                .iter()
                .any(|hint| hint.insert == global));
            if prefix == "Co" {
                assert!(editor
                    .completion
                    .hints
                    .iter()
                    .any(|hint| hint.insert == "Counter"));
            } else {
                assert!(editor.completion.hints.is_empty());
            }
        }
    }
    #[test]
    fn array_element_value_completion_accepts_literals_and_enum_names_in_editor() {
        for (text, expected) in [
            ("Flags[0] := ", "Flags[0] := TRUE"),
            ("IF Flags[0] = ", "IF Flags[0] = TRUE"),
            ("Labels[1] := ", "Labels[1] := ''"),
            ("Modes[0] := Mode_R", "Modes[0] := Mode_Run"),
            ("CASE Modes[0] OF Mode_R", "CASE Modes[0] OF Mode_Run"),
        ] {
            let ctx = egui::Context::default();
            let mut source="PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; Labels:ARRAY[1..3] OF STRING(80); Modes:TModes; END_VAR\n\nEND_PROGRAM".to_owned();
            let mut editor = StEditor {
                project_types:
                    "TYPE TMode:(Mode_Idle,Mode_Run); TModes:ARRAY[0..2] OF TMode; END_TYPE".into(),
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(text.into())],
            );
            assert!(editor.open, "{text}");
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            assert!(source.contains(expected), "{source}");
            if text.starts_with("Labels") {
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text("Jan".into())],
                );
                assert!(source.contains("Labels[1] := 'Jan'"), "{source}");
            }
        }
    }
    #[test]
    fn typing_array_bracket_opens_index_hints_and_tab_preserves_pairing() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Flags:ARRAY[0..7] OF BOOL; i:INT; END_VAR\nFlags\nEND_PROGRAM"
                .to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.rfind("Flags").unwrap() + 5;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("[".into())],
        );
        assert!(editor.open);
        assert!(editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "0" && hint.detail.contains("Lower bound")));
        assert!(editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "i"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Flags[0]"), "{source}");
    }
    #[test]
    fn replacement_preview_can_cancel_apply_and_undo_or_reject_changed_source() {
        for action in [0, 1, 2] {
            let ctx = egui::Context::default();
            let original = "PROGRAM Main VAR Pump:INT; END_VAR Pump:=Pump+1; // Pump\nEND_PROGRAM";
            let mut source = original.to_owned();
            let mut editor = StEditor::default();
            frame(&ctx, &mut editor, &mut source, vec![]);
            let at = source.find("Pump").unwrap();
            assert!(editor.find_literal(&source, "Pump", true, true, true, at..at + 4));
            assert!(editor.search.preview_all(&source, "Counter"));
            frame(&ctx, &mut editor, &mut source, vec![]);
            assert_eq!(source, original);
            assert!(editor.spacing_preview.as_ref().unwrap().is_replacement());
            if action == 2 {
                source.push_str("\n// external edit");
            }
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(
                    if action == 0 {
                        egui::Key::Escape
                    } else {
                        egui::Key::Enter
                    },
                    if action == 0 {
                        egui::Modifiers::NONE
                    } else {
                        egui::Modifiers::COMMAND
                    },
                )],
            );
            if action == 1 {
                assert_eq!(source,"PROGRAM Main VAR Counter:INT; END_VAR Counter:=Counter+1; // Pump\nEND_PROGRAM");
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
                );
                assert_eq!(source, original);
            } else if action == 0 {
                assert_eq!(source, original);
            } else {
                assert_eq!(source, format!("{original}\n// external edit"));
            }
        }
    }
    #[test]
    fn preview_reindent_uses_review_apply_and_atomic_undo_without_semantic_analysis() {
        let ctx = egui::Context::default();
        let original =
            "PROGRAM P\nVAR\nLamp:BOOL;\nEND_VAR\nIF Lamp THEN\nLamp:=FALSE;\nEND_IF;\nEND_PROGRAM";
        let expected = crate::st_reindent::edit(original, Dialect::Portable).unwrap();
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((source.clone(), 0..0, ContextAction::PreviewReindent));
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.spacing_preview.is_some());
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, expected);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn review_space_toggle_excludes_line_before_apply_and_undo() {
        let ctx = egui::Context::default();
        let original = "First:=0;\nMåling:=1;";
        let mut source = original.to_owned();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((source.clone(), 0..0, ContextAction::PreviewSpacing));
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Space, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, "First:=0;\nMåling := 1;");
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn delayed_preview_navigation_rejects_changed_source() {
        let ctx = egui::Context::default();
        let mut source = "Changed:=TRUE;".to_owned();
        let mut editor = StEditor {
            deferred_location: Some(("Old:=TRUE;".into(), 0..10, false)),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.deferred_location.is_none());
        assert_eq!(source, "Changed:=TRUE;");
    }
    #[test]
    fn preview_open_source_closes_without_applying_spacing() {
        let ctx = egui::Context::default();
        let original = "First:=0;\nMåling:=1;";
        let mut source = original.to_owned();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((source.clone(), 0..0, ContextAction::PreviewSpacing));
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![
                key(egui::Key::ArrowDown, egui::Modifiers::NONE),
                key(egui::Key::Enter, egui::Modifiers::NONE),
            ],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.spacing_preview.is_none());
        assert_eq!(source, original);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.search_selection, 10..20);
    }
    #[test]
    fn spacing_preview_cannot_apply_after_source_changes() {
        let ctx = egui::Context::default();
        let mut source = "Lamp:=TRUE;".to_owned();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((source.clone(), 0..0, ContextAction::PreviewSpacing));
        frame(&ctx, &mut editor, &mut source, vec![]);
        source = "Changed:=TRUE;".into();
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, "Changed:=TRUE;");
        assert!(editor.spacing_preview.is_some());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(editor.spacing_preview.is_none());
    }
    #[test]
    fn spacing_preview_can_cancel_apply_and_undo_without_changing_other_lines() {
        for apply in [false, true] {
            let ctx = egui::Context::default();
            let original = "First:=0;\nMåling:=1;\nLast:=2;";
            let mut source = original.to_owned();
            let mut editor = StEditor {
                semantic_definitions: true,
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            let start = original.find("Måling").unwrap();
            editor.pending_context = Some((
                source.clone(),
                start..start + 2,
                ContextAction::PreviewSpacing,
            ));
            frame(&ctx, &mut editor, &mut source, vec![]);
            assert!(editor.spacing_preview.is_some());
            assert_eq!(source, original);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![if apply {
                    key(egui::Key::Enter, egui::Modifiers::COMMAND)
                } else {
                    key(egui::Key::Escape, egui::Modifiers::NONE)
                }],
            );
            assert!(editor.spacing_preview.is_none());
            if apply {
                assert_eq!(source, "First:=0;\nMåling := 1;\nLast:=2;");
                frame(&ctx, &mut editor, &mut source, vec![]);
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
                );
            }
            assert_eq!(source, original);
        }
    }
    #[test]
    fn selected_assignment_normalization_uses_one_undo_and_retains_other_lines() {
        let ctx = egui::Context::default();
        let original = "First:=0;\nMåling:=1;\nLast:=2;";
        let mut source = original.to_owned();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let start = original[..original.find("Måling").unwrap()].chars().count();
        let end = original[..original.find("Last").unwrap()].chars().count();
        editor.pending_context = Some((
            source.clone(),
            start..end,
            ContextAction::NormalizeSpacingSelection,
        ));
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, "First:=0;\nMåling := 1;\nLast:=2;");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn normalized_assignment_spacing_uses_atomic_undo_and_requires_analysis() {
        for analyzed in [false, true] {
            let ctx = egui::Context::default();
            let original = "PROGRAM P\nVAR Lamp:BOOL:=FALSE; END_VAR\nLamp:=TRUE;\nEND_PROGRAM";
            let mut source = original.to_owned();
            let mut editor = StEditor {
                semantic_definitions: analyzed,
                ..Default::default()
            };
            frame(&ctx, &mut editor, &mut source, vec![]);
            editor.pending_context = Some((source.clone(), 0..0, ContextAction::NormalizeSpacing));
            frame(&ctx, &mut editor, &mut source, vec![]);
            if analyzed {
                assert!(source.contains("Lamp := TRUE;"));
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
                );
            }
            assert_eq!(source, original);
        }
    }
    #[test]
    fn project_name_action_uses_identifier_at_caret_and_skips_comment_text() {
        let ctx = egui::Context::default();
        let mut source = "Måling := TRUE; // IgnoreName".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((source.clone(), 2..2, ContextAction::FindProjectName));
        frame(&ctx, &mut editor, &mut source, vec![]);
        let request = editor.project_search_request.take().unwrap();
        assert_eq!(request.snapshot, source);
        assert_eq!(request.name, "Måling");
        assert!(!request.declarations_only);
        editor.pending_context =
            Some((source.clone(), 2..2, ContextAction::FindProjectDeclaration));
        frame(&ctx, &mut editor, &mut source, vec![]);
        let request = editor.project_search_request.take().unwrap();
        assert!(request.declarations_only);
        assert_eq!(request.name, "Måling");
        assert_eq!(request.snapshot, source);
        assert!(symbol_name(&source, source.chars().count() - 2, Dialect::Portable).is_none());
        assert!(symbol_name("Name := 'StringName';", 14, Dialect::Portable).is_none());
    }
    #[test]
    fn peek_shortcut_previews_local_declaration_without_navigating_or_editing() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main\nVAR\n    Lamp : BOOL;\nEND_VAR\nLamp := TRUE;\nEND_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let cursor = source.find("Lamp :=").unwrap() + 2;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F12, egui::Modifiers::ALT)],
        );
        assert!(editor.peek.open);
        assert_eq!(editor.peek.cursor, cursor);
        assert!(editor
            .peek
            .definition
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|(_, text, marked)| *marked && text.contains("Lamp : BOOL")));
        assert!(editor.definition_request.is_none());
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!editor.peek.open);
        assert!(editor.pending_context.is_none());
        assert_eq!(source, original);
    }
    #[test]
    fn palette_snippet_insertion_selects_fields_and_undoes_atomically() {
        let ctx = egui::Context::default();
        let original = "// Måling\r\n    ";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let end = source.chars().count();
        editor.reveal(end..end);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::P,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("insert for".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(
            source,
            "// Måling\r\n    FOR index := 0 TO 10 DO\r\n        \r\n    END_FOR;"
        );
        assert!(editor.snippet_session.active());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("MåleTeller".into())],
        );
        assert!(source.contains("FOR MåleTeller := 0"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("2".into())],
        );
        assert!(source.contains("MåleTeller := 2 TO 10"));
        // A direct queued palette action also shares the single-step undo path.
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = original.to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let index = st_language::SNIPPETS
            .iter()
            .position(|(name, _)| *name == "FOR … DO")
            .unwrap();
        editor.pending_context = Some((source.clone(), end..end, ContextAction::Snippet(index)));
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn palette_snippets_cannot_modify_comments_or_invalid_catalog_entries() {
        for index in [0, usize::MAX] {
            let ctx = egui::Context::default();
            let mut editor = StEditor::default();
            let original = "// IF";
            let mut source = original.to_owned();
            frame(&ctx, &mut editor, &mut source, vec![]);
            editor.pending_context = Some((source.clone(), 5..5, ContextAction::Snippet(index)));
            frame(&ctx, &mut editor, &mut source, vec![]);
            assert_eq!(source, original);
        }
    }
    #[test]
    fn command_palette_opens_symbol_navigation_and_preserves_source() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main VAR Ready:BOOL; END_VAR END_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::P,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("go symbol".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(!editor.command_palette.open);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.outline.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Ready".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(!editor.outline.open);
        assert_eq!(
            editor.caret,
            original.find("Ready").unwrap() + "Ready".len()
        );
        assert_eq!(source, original);
    }
    #[test]
    fn project_open_shortcut_dispatch_leaves_shift_o_for_symbol_navigation() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main VAR Ready:BOOL; END_VAR END_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let frame = |editor: &mut StEditor, source: &mut String, events| {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    // The application dispatches project shortcuts before rendering the editor.
                    assert!(!ctx.input_mut(crate::project_shortcuts::consume_open_shortcut));
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if !editor.outline.open {
                            ui.memory_mut(|m| m.request_focus(ui.make_persistent_id("st-source")));
                        }
                        editor.show(ui, source, Dialect::Portable);
                    });
                },
            );
        };
        frame(&mut editor, &mut source, vec![]);
        frame(
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert!(editor.outline.open);
        frame(
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Ready".into())],
        );
        frame(
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&mut editor, &mut source, vec![]);
        assert!(!editor.outline.open);
        assert_eq!(editor.caret, original.find("Ready").unwrap() + 5);
        assert_eq!(source, original);
    }
    #[test]
    fn symbol_dialog_pages_through_filtered_results_and_clamps_at_ends() {
        let ctx = egui::Context::default();
        let declarations: String = (0..20).map(|i| format!("Value{i:02}:INT;\n")).collect();
        let original = format!("// ø\r\nPROGRAM Main VAR\n{declarations}END_VAR END_PROGRAM");
        let mut source = original.clone();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Value INT".into())],
        );
        // Up clamps at the first result; down clamps at the last before paging back.
        for page in [
            egui::Key::PageUp,
            egui::Key::PageDown,
            egui::Key::PageDown,
            egui::Key::PageDown,
            egui::Key::PageUp,
        ] {
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(page, egui::Modifiers::NONE)],
            );
        }
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(!editor.outline.open);
        let offset = original[..original.find("Value12").unwrap()]
            .chars()
            .count();
        assert_eq!(editor.caret, offset + "Value12".len());
        assert_eq!(source, original);
    }
    #[test]
    fn symbol_dialog_opens_at_caret_and_enter_reveals_that_declaration() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main VAR Ready:BOOL; Count:INT; END_VAR END_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let start = original.find("Count").unwrap();
        editor.reveal(start + 2..start + 2);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::O,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert!(editor.outline.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(!editor.outline.open);
        assert_eq!(editor.caret, start + "Count".len());
        assert_eq!(source, original);
    }
    #[test]
    fn symbol_dialog_search_arrows_enter_and_escape_preserve_source() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main VAR Ready:BOOL; Count:INT; END_VAR END_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let shortcut = key(
            egui::Key::O,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        );
        frame(&ctx, &mut editor, &mut source, vec![shortcut.clone()]);
        assert!(editor.outline.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("VAR".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowDown, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(!editor.outline.open);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, original);
        assert_eq!(
            editor.caret,
            original.find("Count").unwrap() + "Count".len()
        );
        frame(&ctx, &mut editor, &mut source, vec![shortcut]);
        assert!(editor.outline.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("missing".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(editor.outline.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!editor.outline.open);
        assert_eq!(source, original);
    }
    #[test]
    fn command_palette_runs_surround_without_typing_query_into_source() {
        let ctx = egui::Context::default();
        let original = "Lamp := TRUE;";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        editor.reveal(0..source.chars().count());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::P,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert!(editor.command_palette.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("wrap while".into())],
        );
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(!editor.command_palette.open);
        assert!(matches!(
            editor.pending_context.as_ref().map(|(_, _, action)| action),
            Some(ContextAction::Surround(crate::st_snippets::Surround::While))
        ));
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, "WHILE condition DO\n    Lamp := TRUE;\nEND_WHILE;");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn command_palette_escape_restores_editor_without_changes() {
        let ctx = egui::Context::default();
        let original = "Lamp := TRUE;";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        editor.reveal(2..2);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::P,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!editor.command_palette.open);
        assert!(editor.pending_context.is_none());
        assert_eq!(source, original);
    }
    #[test]
    fn context_actions_share_surround_undo_and_reject_stale_source() {
        let ctx = egui::Context::default();
        let original = "Lamp := TRUE;";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.pending_context = Some((
            source.clone(),
            0..source.chars().count(),
            ContextAction::Surround(crate::st_snippets::Surround::While),
        ));
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, "WHILE condition DO\n    Lamp := TRUE;\nEND_WHILE;");
        assert!(editor.snippet_session.active());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        editor.pending_context = Some((
            "old source".into(),
            0..2,
            ContextAction::Surround(crate::st_snippets::Surround::For),
        ));
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, original);
        assert!(editor.file_message.contains("Source changed"));
    }
    #[test]
    fn context_semantic_navigation_uses_captured_caret() {
        let ctx = egui::Context::default();
        let mut source = "Lamp := TRUE;".to_owned();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        for action in [
            ContextAction::Definition,
            ContextAction::References,
            ContextAction::Rename,
        ] {
            editor.pending_context = Some((source.clone(), 2..2, action));
            frame(&ctx, &mut editor, &mut source, vec![]);
            match action {
                ContextAction::Definition => assert_eq!(editor.definition_request.take(), Some(2)),
                ContextAction::References => assert_eq!(editor.references_request.take(), Some(2)),
                ContextAction::Rename => assert_eq!(editor.rename_request.take(), Some(2)),
                _ => unreachable!(),
            }
        }
    }
    #[test]
    fn keyboard_surround_preserves_code_supports_fields_and_atomic_undo_redo() {
        let ctx = egui::Context::default();
        let original = "    Måling := 1;\r\n    Lamp := TRUE;";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        editor.reveal(4..source.chars().count());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::T,
                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            )],
        );
        let wrapped = source.clone();
        assert_eq!(
            wrapped,
            "    IF condition THEN\r\n        Måling := 1;\r\n        Lamp := TRUE;\r\n    END_IF;"
        );
        assert!(editor.snippet_session.active());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Enable".into())],
        );
        assert!(source.starts_with("    IF Enable THEN"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(!editor.snippet_session.active());
        // A separate editor verifies the wrap itself is exactly one undo/redo step.
        let ctx = egui::Context::default();
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        editor.reveal(4..source.chars().count());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::T,
                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            )],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Z,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert_eq!(source, wrapped);
    }
    #[test]
    fn keyboard_surround_leaves_empty_selection_and_partial_comment_unchanged() {
        for (original, selected) in [
            ("Lamp := TRUE;", 4..4),
            ("(* comment\ncontinued *)", 12..18),
        ] {
            let ctx = egui::Context::default();
            let mut source = original.to_owned();
            let mut editor = StEditor::default();
            editor.reveal(selected);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(
                    egui::Key::T,
                    egui::Modifiers::COMMAND | egui::Modifiers::ALT,
                )],
            );
            assert_eq!(source, original);
            assert!(!editor.snippet_session.active());
        }
    }
    #[test]
    fn explicit_snippet_insertion_uses_editor_undo_and_starts_field_navigation() {
        let ctx = egui::Context::default();
        let original = "    IF";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let mut inserted = false;
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("st-source");
                let body = st_language::SNIPPETS
                    .iter()
                    .find(|(name, _)| *name == "IF … THEN")
                    .unwrap()
                    .1;
                inserted = editor
                    .insert_snippet(ui, id, &mut source, 6..6, body, Dialect::Portable)
                    .is_some();
                editor.show(ui, &mut source, Dialect::Portable);
            });
        });
        assert!(inserted);
        assert_eq!(source, "    IF condition THEN\n        \n    END_IF;");
        assert!(editor.snippet_session.active());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn a_help_example_selects_its_fields_and_tab_steps_through_them() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\n    \nEND_PROGRAM\n".to_owned();
        let mut editor = StEditor::default();
        let example = procerion_help::example("IF").unwrap();
        let caret = source.find("    \n").unwrap() + 4;
        let (text, range) = crate::help_view::insert(&source, caret, &example);
        let fields = crate::help_view::fields(&text, &range, &example);
        editor.apply_source_edit(source.clone(), text, range, "inserted".into());
        editor.fill_in(fields);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.snippet_session.active());
        assert_eq!(editor.project_search_selection(&source).as_deref(), Some("19.0"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("18.5".into())],
        );
        assert!(source.contains("IF Temperature < 18.5 THEN"), "{source}");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.project_search_selection(&source).as_deref(), Some("24.0"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(!editor.snippet_session.active());
        assert!(!source.contains("\t"), "{source}");
    }
    #[test]
    fn block_completion_preserves_indent_selects_placeholder_and_undoes_atomically() {
        let ctx = egui::Context::default();
        let original = "// Måling\r\n    IF";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        let cursor = source.chars().count();
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Space, egui::Modifiers::CTRL)],
        );
        editor.selected = editor
            .completion
            .hints
            .iter()
            .position(|hint| hint.label == "IF … THEN")
            .unwrap();
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert_eq!(
            source,
            "// Måling\r\n    IF condition THEN\r\n        \r\n    END_IF;"
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("condition")
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.snippet_session.active());
        assert!(editor.project_search_selection(&source).is_none());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("condition")
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!editor.snippet_session.active());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn open_line_shortcuts_preserve_code_and_create_single_undo_steps() {
        let ctx = egui::Context::default();
        let original = "IF Enable THEN\nEND_IF;";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        editor.reveal(2..2);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, "IF Enable THEN\n    \nEND_IF;");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Enter,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert_eq!(source, "\nIF Enable THEN\nEND_IF;");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }
    #[test]
    fn enter_in_empty_call_creates_an_indented_body_and_undo_restores_the_pair() {
        let ctx = egui::Context::default();
        let mut source = "Call()".to_owned();
        let mut editor = StEditor::default();
        editor.reveal(5..5);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert_eq!(source, "Call(\n    \n)");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, "Call()");
    }
    #[test]
    fn expand_and_shrink_shortcuts_select_structure_without_editing_text() {
        let ctx = egui::Context::default();
        let mut source = "Value := (Counter + 1);".to_owned();
        let original = source.clone();
        let mut editor = StEditor::default();
        let at = source.find("Counter").unwrap() + 2;
        editor.reveal(at..at);
        frame(&ctx, &mut editor, &mut source, vec![]);
        let modifiers = egui::Modifiers::SHIFT | egui::Modifiers::ALT;
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowRight, modifiers)],
        );
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("Counter")
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowRight, modifiers)],
        );
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("Counter + 1")
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowLeft, modifiers)],
        );
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("Counter")
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowLeft, modifiers)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), at);
        assert!(editor.project_search_selection(&source).is_none());
        assert_eq!(source, original);
    }
    #[test]
    fn automatic_pairs_preserve_single_undo_skip_closers_and_delete_together() {
        let ctx = egui::Context::default();
        let mut source = "Value := ".to_owned();
        let original = source.clone();
        let mut editor = StEditor::default();
        editor.reveal(source.len()..source.len());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("(".into())],
        );
        assert_eq!(source, "Value := ()");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Z,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert_eq!(source, "Value := ()");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("[".into())],
        );
        assert_eq!(source, "Value := []");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("]".into())],
        );
        assert_eq!(source, "Value := []");
        editor.reveal(10..10);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Backspace, egui::Modifiers::NONE)],
        );
        assert_eq!(source, original);
        editor.auto_pair_brackets = false;
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("(".into())],
        );
        assert_eq!(source, "Value := (");
        editor.auto_pair_brackets = true;
        let before = source.clone();
        editor.reveal(0..5);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("(".into())],
        );
        assert_eq!(source, "(Value) := (");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, before);
    }
    #[test]
    fn matching_block_shortcut_moves_between_if_and_end_if_without_edits() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM P\nIF TRUE THEN\nEND_IF;\nEND_PROGRAM".to_owned();
        let original = source.clone();
        let mut editor = StEditor::default();
        let start = source.find("IF TRUE").unwrap();
        let end = source.find("END_IF").unwrap();
        editor.reveal(start + 1..start + 1);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Backslash,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), end);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Backslash,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), start);
        assert_eq!(source, original);
    }
    #[test]
    fn matching_bracket_shortcut_moves_and_records_history_without_edits() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM P\nValue := F(Items[2]);\nEND_PROGRAM".to_owned();
        let original = source.clone();
        let mut editor = StEditor::default();
        let open = source.find('(').unwrap();
        let close = source.find(')').unwrap();
        editor.reveal(open..open);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Backslash,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), close);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowLeft, egui::Modifiers::ALT)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), open);
        assert_eq!(source, original);
    }
    #[test]
    fn symbol_occurrence_shortcuts_move_without_editing_and_support_back_navigation() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM P\nVAR Flag:BOOL; END_VAR\nFlag:=TRUE;\nEND_PROGRAM".to_owned();
        let original = source.clone();
        let declaration = serde_json::json!({"source":"P","object":null,"line":2,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":declaration}],
            "definitions":[{"name":"FLAG","object":null,"line":3,"column":1,"end_column":5,"target":declaration}]
        })).unwrap();
        let mut editor = StEditor {
            semantic_hover: Some(crate::st_hover::Model::new(
                &source, "context", 1, false, None, &report, false,
            )),
            ..Default::default()
        };
        let declaration_cursor = source.find("Flag").unwrap();
        let usage_cursor = source.find("Flag:=").unwrap();
        editor.reveal(declaration_cursor..declaration_cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F6, egui::Modifiers::NONE)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), usage_cursor);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F6, egui::Modifiers::SHIFT)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), declaration_cursor);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowLeft, egui::Modifiers::ALT)],
        );
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(editor.caret(), usage_cursor);
        assert_eq!(source, original);
    }
    #[test]
    fn project_search_uses_current_single_line_unicode_selection_only() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "// Måling\nMotor := TRUE;".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.reveal(3..9);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(
            editor.project_search_selection(&source).as_deref(),
            Some("Måling")
        );
        assert_eq!(source, original);
        assert!(editor.project_search_selection("// changed").is_none());
        editor.reveal(3..14);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.project_search_selection(&source).is_none());
        editor.reveal(2..3);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.project_search_selection(&source).is_none());
        editor.reveal(4..4);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.project_search_selection(&source).is_none());
        source = "a".repeat(257);
        editor.reveal(0..257);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(editor.project_search_selection(&source).is_none());
    }

    #[test]
    fn queued_rename_is_atomic_undoable_and_rejects_changed_snapshot() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM P VAR Flag:BOOL; END_VAR Flag:=TRUE; END_PROGRAM".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let renamed = source.replace("Flag", "Enabled");
        editor.apply_rename(original.clone(), renamed.clone(), 14..21);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, renamed);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
        editor.apply_rename("changed snapshot".into(), renamed, 0..0);
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert_eq!(source, original);
    }

    #[test]
    fn selection_reindent_shortcut_preserves_other_lines_and_is_undoable() {
        let ctx = egui::Context::default();
        let original = "  PROGRAM Main\nVAR Value:INT; END_VAR\n IF TRUE THEN\nValue:=1;\n END_IF;\n END_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let start = source.find("Value:=1;").unwrap();
        editor.reveal(start..start + "Value:=1;\n".len());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::F,
                egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            )],
        );
        assert_eq!(source, original.replace("\nValue:=1;", "\n    Value:=1;"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }

    #[test]
    fn home_toggles_and_shift_home_preserves_the_selection_anchor() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\n    Value".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Home, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Home, egui::Modifiers::SHIFT)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("X".into())],
        );
        assert_eq!(source, "PROGRAM Main\nXValue");
    }

    #[test]
    fn tab_and_shift_tab_preserve_caret_and_single_undo() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\n  ".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert_eq!(source, "PROGRAM Main\n    ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)],
        );
        assert_eq!(source, "PROGRAM Main\n");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, "PROGRAM Main\n    ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("X".into())],
        );
        assert_eq!(source, "PROGRAM Main\n    X");
    }

    #[test]
    fn indentation_backspace_is_undoable_in_the_real_editor() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main\n        ";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Backspace, egui::Modifiers::NONE)],
        );
        assert_eq!(source, "PROGRAM Main\n    ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }

    #[test]
    fn enter_indentation_is_one_undoable_edit() {
        let ctx = egui::Context::default();
        let original = "PROGRAM Main\nIF TRUE THEN";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert_eq!(source, format!("{original}\n    "));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }

    #[test]
    fn f1_asks_for_help_on_the_selected_completion_or_the_word_at_the_caret() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main
".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![egui::Event::Text("FUNC".into())]);
        assert!(editor.open);
        let selected = editor.completion.hints[editor.selected].label.clone();
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::F1, egui::Modifiers::NONE)]);
        assert_eq!(editor.help_request.take(), Some(selected.clone()));
        assert!(selected.starts_with("FUNC"), "{selected}");
        assert!(procerion_help::find(&selected, "nb").is_some(), "{selected}");
        // Without the list: the word at the caret, also one without a page (it is searched).
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
        frame(&ctx, &mut editor, &mut source, vec![egui::Event::Text("TION_BLOCK Pump ".into())]);
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::F1, egui::Modifiers::NONE)]);
        assert_eq!(editor.help_request.take().as_deref(), Some(""), "{source:?}");
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::Backspace, egui::Modifiers::NONE)]);
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::Escape, egui::Modifiers::NONE)]);
        frame(&ctx, &mut editor, &mut source, vec![key(egui::Key::F1, egui::Modifiers::NONE)]);
        assert_eq!(editor.help_request.take().as_deref(), Some("Pump"), "{source:?}");
    }

    #[test]
    fn enter_accepts_completion_before_inserting_a_newline() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Lamp:BOOL; END_VAR\n".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("La".into())],
        );
        assert!(editor.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Enter, egui::Modifiers::NONE)],
        );
        assert!(source.ends_with("\nLamp"), "{source}");
    }

    #[test]
    fn reindent_shortcut_is_one_undoable_edit() {
        let ctx = egui::Context::default();
        let original =
            "PROGRAM Main\nVAR Value:INT; END_VAR\nIF TRUE THEN\nValue:=1;\nEND_IF;\nEND_PROGRAM";
        let mut source = original.to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::F,
                egui::Modifiers::ALT | egui::Modifiers::SHIFT,
            )],
        );
        assert!(source.contains("\n    Value:=1;"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }

    #[test]
    fn enum_alias_comparison_completion_accepts_the_underlying_member() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Mode:SelectedMode; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor=StEditor { project_types:"TYPE OperatingMode:(Stopped,Manual,Automatic); SelectedMode:OperatingMode; END_TYPE".into(), ..Default::default() };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("IF Mode = Au".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Automatic");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("IF Mode = Automatic\n"), "{source}");
    }
    #[test]
    fn enum_comparison_completion_preserves_the_condition_and_operator() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Mode:OperatingMode; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE OperatingMode:(Stopped,Manual,Automatic); END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("IF Mode <> Au".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Automatic");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("IF Mode <> Automatic\n"), "{source}");
    }
    #[test]
    fn enum_value_completion_accepts_the_declared_member_name() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Mode:OperatingMode; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE OperatingMode:(Stopped,Manual,Automatic); END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Mode := Au".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Automatic");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Mode := Automatic\n"), "{source}");
    }
    #[test]
    fn scalar_declaration_initializer_accepts_bool_and_string_literals_at_the_caret() {
        for (declaration, expected) in [
            ("Flag : BOOL := ", "Flag : BOOL := TRUE"),
            ("Name : STRING[80] := ", "Name : STRING[80] := ''"),
        ] {
            let ctx = egui::Context::default();
            let mut source = "PROGRAM Main\nVAR\n\nEND_VAR\nEND_PROGRAM".to_owned();
            let mut editor = StEditor::default();
            frame(&ctx, &mut editor, &mut source, vec![]);
            let cursor = source.find("\n\n").unwrap() + 1;
            editor.reveal(cursor..cursor);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(declaration.into())],
            );
            assert!(editor.open, "{declaration}");
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            assert!(source.contains(expected), "{source}");
            if declaration.starts_with("Name") {
                frame(
                    &ctx,
                    &mut editor,
                    &mut source,
                    vec![egui::Event::Text("Jan".into())],
                );
                assert!(source.contains("Name : STRING[80] := 'Jan'"), "{source}");
            }
        }
    }
    #[test]
    fn alias_assignment_values_include_compatible_analyzed_globals() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Flag:EnableFlag; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols = serde_json::from_value(serde_json::json!([
            {"name":"SharedReady","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            project_types: "TYPE EnableFlag:BOOL; END_TYPE".into(),
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Flag := Sh".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "SharedReady");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Flag := SharedReady\n"), "{source}");
    }
    #[test]
    fn typed_assignment_values_accept_analyzed_global_constants() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Flag:BOOL; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols = serde_json::from_value(serde_json::json!([
            {"name":"SharedTrue","kind":"constant","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"SharedNumber","kind":"constant","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":4,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Flag := Sh".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "SharedTrue");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Flag := SharedTrue\n"), "{source}");
    }
    #[test]
    fn assignment_value_completion_filters_analyzed_globals_and_preserves_local_shadowing() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Flag:BOOL; SharedHidden:INT; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols = serde_json::from_value(serde_json::json!([
            {"name":"SharedReady","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"SharedCount","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":4,"column":1,"message":"","code_line":""}},
            {"name":"SharedHidden","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":5,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Flag := Sh".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "SharedReady");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Flag := SharedReady\n"), "{source}");
    }
    #[test]
    fn global_struct_output_field_completion_preserves_the_typed_receiver() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR timer:TON; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols = serde_json::from_value(serde_json::json!([
            {"name":"PlantState","kind":"variable","scope":"GLOBAL","datatype":"State","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"State","kind":"type","scope":"GLOBAL","datatype":"type","signature":"STRUCT","parameters":[{"name":"Ready","datatype":"BOOL","direction":"STRUCT"},{"name":"Count","datatype":"INT","direction":"STRUCT"}],"location":{"source":"Types","object":2,"line":8,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("timer(Q => plantstate.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "Ready");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("timer(Q => plantstate.Ready\n"), "{source}");
    }
    #[test]
    fn output_parameter_acceptance_offers_analyzed_gvl_variables_with_the_right_type() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR timer:TON; SharedHidden:INT; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols = serde_json::from_value(serde_json::json!([
            {"name":"SharedReady","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"SharedCount","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":4,"column":1,"message":"","code_line":""}},
            {"name":"SharedHidden","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":5,"column":1,"message":"","code_line":""}},
            {"name":"Fixed","kind":"constant","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":6,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("timer(Q".into())],
        );
        assert_eq!(editor.completion.hints[0].insert, "Q => ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "SharedReady");
        assert!(editor.completion.hints[0].detail.contains("GVL:3"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("timer(Q => SharedReady\n"), "{source}");
        let changed = source.replace("timer:TON", "timer:TOF");
        let cursor = changed[..changed.rfind("SharedReady").unwrap() + "SharedReady".len()]
            .chars()
            .count();
        let mut completion =
            st_language::complete_in_context(&changed, cursor, Dialect::Portable, false, "");
        editor.variable_bindings(&changed, cursor, Dialect::Portable, &mut completion);
        assert!(!completion
            .hints
            .iter()
            .any(|hint| hint.insert == "SharedReady"));
    }
    #[test]
    fn inout_parameter_completion_chains_to_a_variable_without_literal_candidates() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR fb:Ref; Flag:BOOL; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "FUNCTION_BLOCK Ref VAR_IN_OUT Value:BOOL; END_VAR END_FUNCTION_BLOCK"
                .into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("fb(Val".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Value := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "Flag");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("fb(Value := Flag\n"), "{source}");
    }
    #[test]
    fn typed_output_member_path_accepts_only_the_missing_field_name() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR timer:TON; state:State; END_VAR\n\nEND_PROGRAM".to_owned();
        let analyzed = serde_json::from_value(serde_json::json!({"name":"State","kind":"type",
            "scope":"GLOBAL","datatype":"type","signature":"STRUCT",
            "parameters":[{"name":"Reading","datatype":"INT","direction":"STRUCT"},{"name":"Ready","datatype":"BOOL","direction":"STRUCT"}],
            "location":{"source":"State","object":1,"line":1,"column":1,"message":"","code_line":""}})).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, vec![analyzed]),
            project_types: "TYPE State:STRUCT Ready:BOOL; Reading:INT; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("timer(Q => state.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints.len(), 1);
        assert_eq!(editor.completion.hints[0].insert, "Ready");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("timer(Q => state.Ready\n"), "{source}");
    }
    #[test]
    fn output_binding_completion_inserts_a_full_struct_field_target() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR timer:TON; state:State; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE State:STRUCT Ready:BOOL; Elapsed:TIME; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("timer(Q => st".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "state.Ready");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("timer(Q => state.Ready\n"), "{source}");
    }
    #[test]
    fn accepting_an_output_parameter_immediately_offers_its_target_variable() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR timer:TON; Ready:BOOL; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("timer(Q".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Q => ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Ready");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("timer(Q => Ready\n"), "{source}");
    }
    #[test]
    fn nested_fb_call_parameter_acceptance_chains_into_bool_values() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR plant:Plant; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor { project_types: "TYPE Plant:STRUCT Controller:Drive; END_STRUCT END_TYPE FUNCTION_BLOCK Drive VAR_INPUT Enabled:BOOL; END_VAR END_FUNCTION_BLOCK".into(), ..Default::default() };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        for text in ["plant.Controller", "("] {
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(text.into())],
            );
        }
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(
            source.contains("plant.Controller(Enabled := TRUE)"),
            "{source}"
        );
    }
    #[test]
    fn nested_struct_bool_assignment_opens_and_accepts_literal_suggestions() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR plant:Plant; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor { project_types: "TYPE Pump:STRUCT Enabled:BOOL; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE".into(), ..Default::default() };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("plant.Unit.Enabled := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("plant.Unit.Enabled := TRUE\n"), "{source}");
    }
    #[test]
    fn nested_struct_member_popup_accepts_the_final_field_only() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR plant:Plant; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor { project_types: "TYPE Pump:STRUCT Enabled:BOOL; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE".into(), ..Default::default() };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("plant.Unit.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("plant.Unit.Enabled\n"), "{source}");
    }
    #[test]
    fn typed_value_completion_inserts_full_project_struct_member_expression() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:State; Flag:BOOL; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE State:STRUCT Enabled:BOOL; Count:INT; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Flag := b".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "b.Enabled");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Flag := b.Enabled\n"), "{source}");
    }
    #[test]
    fn compound_condition_popup_accepts_a_bool_after_a_logical_operator() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Enabled:BOOL; Alarm:BOOL; Amount:INT; END_VAR\n\nEND_PROGRAM"
                .to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("IF Enabled AND NOT Al".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Alarm");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("IF Enabled AND NOT Alarm\n"), "{source}");
    }
    #[test]
    fn condition_completion_accepts_bool_local_without_successful_analysis() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Enabled:BOOL; Energy:REAL; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("IF En".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        assert!(editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Energy"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("IF Enabled\n"), "{source}");
    }
    #[test]
    fn named_value_completion_accepts_a_matching_local_and_excludes_other_types() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR counter:CTU; Preset:INT; Pressure:REAL; END_VAR\n\nEND_PROGRAM"
                .to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("counter(PV := Pr".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Preset");
        assert!(!editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Pressure"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("counter(PV := Preset\n"), "{source}");
    }
    #[test]
    fn standard_timer_call_chains_named_bool_and_time_hints_without_analysis() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR timer:TON; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor::default();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        for text in ["timer", "("] {
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(text.into())],
            );
        }
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "IN := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(", ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "PT := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "T#0ms");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(
            source.contains("timer(IN := TRUE, PT := T#0ms)"),
            "{source}"
        );
    }
    #[test]
    fn inline_struct_typing_opens_members_and_chains_bool_assignment_and_comparison_values() {
        for operator in [":=", "<>"] {
            let ctx = egui::Context::default();
            let prefix = "// ø\nPROGRAM Main\nVAR State:STRUCT Nested:STRUCT Ready:BOOL; END_STRUCT; END_STRUCT; END_VAR\nState.Nested";
            let mut source = format!("{prefix}\nEND_PROGRAM");
            let mut editor = StEditor::default();
            editor.reveal(prefix.chars().count()..prefix.chars().count());
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(&ctx, &mut editor, &mut source, vec![]);
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(".".into())],
            );
            assert!(editor.open);
            assert_eq!(editor.completion.hints[0].insert, "Ready");
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(format!(" {operator} "))],
            );
            assert!(editor.open);
            assert_eq!(
                editor
                    .completion
                    .hints
                    .iter()
                    .map(|h| h.insert.as_str())
                    .collect::<Vec<_>>(),
                vec!["TRUE", "FALSE"]
            );
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
            );
            assert!(
                source.contains(&format!("State.Nested.Ready {operator} TRUE\nEND_PROGRAM")),
                "{source}"
            );
            assert!(source.starts_with("// ø\nPROGRAM Main\nVAR State:STRUCT"));
        }
    }
    #[test]
    fn inline_struct_string_completion_places_caret_between_quotes() {
        let ctx = egui::Context::default();
        let prefix = "PROGRAM Main\nVAR State:STRUCT Name:STRING; END_STRUCT; END_VAR\nState";
        let mut source = format!("{prefix}\nEND_PROGRAM");
        let mut editor = StEditor::default();
        editor.reveal(prefix.chars().count()..prefix.chars().count());
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(".".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Name");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "''");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Jan".into())],
        );
        assert!(
            source.contains("State.Name := 'Jan'\nEND_PROGRAM"),
            "{source}"
        );
    }
    #[test]
    fn fb_named_argument_acceptance_chains_bool_and_string_values() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:Drive; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor=StEditor {project_types:"FUNCTION_BLOCK Drive VAR_INPUT Enabled:BOOL; Name:STRING; END_VAR END_FUNCTION_BLOCK".into(),..Default::default()};
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("b(".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(", ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Name := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "''");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Jan".into())],
        );
        assert!(
            source.contains("b(Enabled := TRUE, Name := 'Jan'"),
            "{source}"
        );
    }
    #[test]
    fn struct_initializer_field_acceptance_immediately_opens_bool_literals() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:MyType := \nEND_VAR\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE MyType:STRUCT Enabled:BOOL; Name:STRING; END_STRUCT END_TYPE"
                .into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find(":= ").unwrap() + 3;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("(".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled := ");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
    }
    #[test]
    fn global_index_string_assignment_inserts_quotes_and_places_caret_inside() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Sensors:DataArray; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Name","datatype":"STRING","direction":"STRUCT"}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":""}},
            {"name":"DataArray","kind":"type","scope":"GLOBAL","datatype":"DataArray","array_element":"Data","array_bounds":[0,2],"location":{"source":"Types","object":0,"line":2,"column":1,"message":"","code_line":""}},
            {"name":"CurrentIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Sensors[CurrentIndex].Name := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "''");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Jan".into())],
        );
        assert!(
            source.contains("Sensors[CurrentIndex].Name := 'Jan'"),
            "{source}"
        );
    }
    #[test]
    fn analyzed_array_comparison_offers_boolean_values_and_tab_accepts_them() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Sensors:DataArray; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT"}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":""}},
            {"name":"DataArray","kind":"type","scope":"GLOBAL","datatype":"DataArray","array_element":"Data","array_bounds":[0,2],"location":{"source":"Types","object":0,"line":2,"column":1,"message":"","code_line":""}},
            {"name":"CurrentIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(
                "IF Sensors[CurrentIndex].Enabled = ".into(),
            )],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        assert_eq!(editor.completion.hints[1].insert, "FALSE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("IF Sensors[CurrentIndex].Enabled = TRUE"));
    }
    #[test]
    fn global_index_member_completion_uses_analysis_and_tab_preserves_index() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Sensors:DataArray; END_VAR\n\nEND_PROGRAM".to_owned();
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT"}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":""}},
            {"name":"DataArray","kind":"type","scope":"GLOBAL","datatype":"DataArray","array_element":"Data","array_bounds":[0,2],"location":{"source":"Types","object":0,"line":2,"column":1,"message":"","code_line":""}},
            {"name":"CurrentIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, symbols),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Sensors[CurrentIndex].".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        assert!(editor.completion.hints[0]
            .detail
            .contains("analyzed member"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Sensors[CurrentIndex].Enabled"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        assert_eq!(editor.completion.hints[1].insert, "FALSE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Sensors[CurrentIndex].Enabled := TRUE"));
    }
    #[test]
    fn variable_index_struct_field_completion_preserves_index_and_accepts_boolean() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Sensors:ARRAY[0..2] OF Data; Index:INT; END_VAR\n\nEND_PROGRAM"
                .to_owned();
        let mut editor = StEditor {
            project_types: "TYPE Data:STRUCT Enabled:BOOL; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Sensors[Index].".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Sensors[Index].Enabled := TRUE"));
    }
    #[test]
    fn indexed_struct_field_and_boolean_value_complete_with_tab() {
        let ctx = egui::Context::default();
        let mut source =
            "PROGRAM Main\nVAR Sensors:ARRAY[0..2] OF Data; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE Data:STRUCT Enabled:BOOL; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Sensors[0].".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("Sensors[0].Enabled := TRUE"));
    }
    #[test]
    fn project_struct_alias_completes_field_and_boolean_value_with_tab() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:Alias; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE Data:STRUCT Enabled:BOOL; END_STRUCT Alias:Data; END_TYPE".into(),
            ..Default::default()
        };
        let symbols=serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT"}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":""}},
            {"name":"Alias","kind":"type","scope":"GLOBAL","datatype":"Alias","alias_of":"Data","location":{"source":"Types","object":0,"line":2,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        editor.semantic_calls = crate::signature_help::Calls::new(&source, &source, symbols);
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("b.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "Enabled");
        assert!(editor.completion.hints[0]
            .detail
            .contains("analyzed member"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].insert, "TRUE");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("b.Enabled := TRUE"));
    }
    #[test]
    fn separate_struct_and_boolean_assignment_open_without_a_successful_analysis() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:MyType; END_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE MyType: STRUCT Enabled:BOOL; END_STRUCT END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        for text in ["b", "."] {
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![egui::Event::Text(text.into())],
            );
        }
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "Enabled");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("b.Enabled\n"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" := ".into())],
        );
        assert!(editor.open);
        assert_eq!(
            editor
                .completion
                .hints
                .iter()
                .take(2)
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["TRUE", "FALSE"]
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("b.Enabled := TRUE\n"));
    }
    #[test]
    fn typing_dot_on_struct_variable_opens_fields_and_tab_preserves_receiver() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR b:MyType; END_VAR\n\nEND_PROGRAM".to_owned();
        let block = serde_json::from_value(serde_json::json!({"name":"MyType","kind":"type",
            "scope":"GLOBAL","datatype":"type","signature":"STRUCT",
            "parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT"}],
            "location":{"source":"MyType","object":1,"line":1,"column":1,"message":"","code_line":""}})).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, vec![block]),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("b.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "Enabled");
        assert!(editor.completion.hints[0]
            .detail
            .contains("analyzed member"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("\nb.Enabled\nEND_PROGRAM"));
    }

    #[test]
    fn typing_dot_opens_analyzed_members_and_tab_keeps_instance_name() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR Motor:Drive; END_VAR\n\nEND_PROGRAM".to_owned();
        let block = serde_json::from_value(serde_json::json!({"name":"Drive","kind":"functionBlock",
            "scope":"GLOBAL","datatype":"functionBlock","signature":"Drive(READY:BOOL)",
            "parameters":[{"name":"READY","datatype":"BOOL","direction":"VAR_OUTPUT"}],
            "location":{"source":"Drive","object":1,"line":1,"column":1,"message":"","code_line":""}})).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, vec![block]),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Motor.".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "READY");
        assert!(editor.completion.hints[0]
            .detail
            .contains("analyzed member"));
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("\nMotor.READY\nEND_PROGRAM"));
    }

    #[test]
    fn ctrl_space_and_tab_insert_named_argument_in_a_new_call() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR\nEND_VAR\n\nEND_PROGRAM".to_owned();
        let function = serde_json::from_value(serde_json::json!({"name":"Mix","kind":"function",
            "scope":"GLOBAL","datatype":"INT","signature":"Mix(A:INT):INT",
            "parameters":[{"name":"A","datatype":"INT","direction":"VAR_INPUT"}],
            "location":{"source":"Helpers","object":1,"line":1,"column":1,"message":"","code_line":""}})).unwrap();
        let mut editor = StEditor {
            semantic_calls: crate::signature_help::Calls::new(&source, &source, vec![function]),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Mix(".into())],
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Space, egui::Modifiers::CTRL)],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "A :=");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("\nMix(A := \nEND_PROGRAM"));
    }

    #[test]
    fn typing_a_body_identifier_keeps_analyzed_global_and_tab_accepts_it() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR\nEND_VAR\n\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            semantic_globals: Some(crate::semantic_completion::Globals {
                source: source.clone(),
                context: source.clone(),
                hints: vec![st_language::Hint {
                    label: "Shared".into(),
                    insert: "Shared".into(),
                    detail: "BOOL · analyzed global · Globals:2".into(),
                }],
            }),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\n").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Sh".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "Shared");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("\nShared\nEND_PROGRAM"));
    }

    #[test]
    fn semantic_globals_appear_on_ctrl_space_and_disappear_when_context_is_stale() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nEND_PROGRAM\n".to_owned();
        let mut editor = StEditor {
            semantic_globals: Some(crate::semantic_completion::Globals {
                source: source.clone(),
                context: String::new(),
                hints: vec![st_language::Hint {
                    label: "Shared".into(),
                    insert: "Shared".into(),
                    detail: "BOOL · analyzed global · Globals:2".into(),
                }],
            }),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Space, egui::Modifiers::CTRL)],
        );
        assert!(editor.open);
        assert!(editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.label == "Shared"));
        editor.semantic_globals = None;
        frame(&ctx, &mut editor, &mut source, vec![]);
        assert!(!editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.label == "Shared"));
        assert_eq!(source, "PROGRAM Main\nEND_PROGRAM\n");
    }

    #[test]
    fn shift_f12_delegates_references_without_editing_source() {
        let ctx = egui::Context::default();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..Default::default()
        };
        let mut source = "PROGRAM Main\nShared".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F12, egui::Modifiers::SHIFT)],
        );
        assert_eq!(editor.references_request, Some(source.chars().count()));
        assert!(editor.definition_request.is_none());
        assert!(editor.info_request.is_none());
        assert_eq!(source, "PROGRAM Main\nShared");
    }

    #[test]
    fn ctrl_i_can_delegate_to_semantic_model_without_opening_local_info() {
        let ctx = egui::Context::default();
        let mut editor = StEditor {
            semantic_definitions: true,
            ..StEditor::default()
        };
        let mut source = "PROGRAM Main\nShared".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::I, egui::Modifiers::COMMAND)],
        );
        assert_eq!(editor.info_request, Some(source.chars().count()));
        assert!(editor.symbol_info.is_none());
        assert_eq!(source, "PROGRAM Main\nShared");
    }

    #[test]
    fn f12_can_delegate_to_current_semantic_model_without_editing_source() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM Main\nShared".to_owned();
        editor.semantic_definitions = true;
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F12, egui::Modifiers::NONE)],
        );
        assert_eq!(editor.definition_request, Some(source.chars().count()));
        assert_eq!(source, "PROGRAM Main\nShared");
    }

    #[test]
    fn build_diagnostic_reveal_selects_requested_character_position() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "VAR_GLOBAL\n Motor :\nEND_VAR".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        editor.reveal(12..12);
        frame(&ctx, &mut editor, &mut source, vec![]);
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let selection =
                    egui::text_edit::TextEditState::load(ui, ui.make_persistent_id("st-source"))
                        .unwrap()
                        .cursor
                        .char_range()
                        .unwrap();
                assert_eq!(selection.primary.index.0, 12);
                assert_eq!(selection.secondary.index.0, 12);
            });
        });
        assert_eq!(source, "VAR_GLOBAL\n Motor :\nEND_VAR");
    }

    #[test]
    fn f12_navigates_to_source_block_port() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "FUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Motor:Drive; END_VAR Motor.Ready".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F12, egui::Modifiers::NONE)],
        );
        assert!(editor.navigation_history.can_back());
        assert_eq!(source, original);
    }

    #[test]
    fn typing_dot_opens_instance_port_hints_and_tab_inserts_only_member() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM P\nVAR Timer : TON; END_VAR\nTimer".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(".".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "IN");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.ends_with("Timer.IN"));
        assert!(!source.ends_with("Timer.Timer.IN"));
    }
    #[test]
    fn ctrl_i_opens_local_info_without_changing_source() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM P\nVAR Lamp : BOOL := FALSE; END_VAR\nLamp".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::I, egui::Modifiers::COMMAND)],
        );
        let (snapshot, info) = editor.symbol_info.as_ref().unwrap();
        assert_eq!(snapshot, &original);
        assert_eq!(info.as_ref().unwrap().declared_type, "BOOL");
        assert_eq!(source, original);
    }
    #[test]
    fn f12_selects_local_declaration_and_alt_left_returns_without_editing() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM Main\nVAR Lamp : BOOL; END_VAR\nLamp".to_owned();
        let original = source.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::F12, egui::Modifiers::NONE)],
        );
        assert!(editor.navigation_history.can_back());
        let mut selection = None;
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("st-source");
                selection = egui::text_edit::TextEditState::load(ui, id)
                    .and_then(|state| state.cursor.char_range());
            });
        });
        let selection = selection.unwrap();
        assert_eq!(
            chars(selection).len(),
            4
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowLeft, egui::Modifiers::ALT)],
        );
        assert!(!editor.navigation_history.can_back());
        assert!(editor.navigation_history.can_forward());
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::ArrowRight, egui::Modifiers::ALT)],
        );
        assert!(!editor.navigation_history.can_forward());
        assert!(editor.navigation_history.can_back());
        assert_eq!(source, original);
    }
    #[test]
    fn imported_source_can_be_undone_with_the_real_text_editor() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let original = "PROGRAM Original\nEND_PROGRAM\n".to_string();
        let mut source = original.clone();
        frame(&ctx, &mut editor, &mut source, vec![]);
        let replacement = "PROGRAM Imported\n(* æøå *)\nEND_PROGRAM\n".to_string();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("st-source");
                editor.replace_source(ui, id, &mut source, replacement.clone());
                editor.show(ui, &mut source, Dialect::Portable);
            });
        });
        assert_eq!(source, replacement);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert_eq!(source, original);
    }

    fn frame(
        ctx: &egui::Context,
        editor: &mut StEditor,
        source: &mut String,
        events: Vec<egui::Event>,
    ) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events,
            ..Default::default()
        };
        let _ = procerion_ui::preview::run(ctx, input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("st-source");
                if !editor.outline.open
                    && !editor.command_palette.open
                    && !editor.peek.open
                    && editor.spacing_preview.is_none()
                {
                    ui.memory_mut(|m| m.request_focus(id));
                }
                editor.show(ui, source, Dialect::Portable);
            });
        });
    }
    fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }
    #[test]
    fn next_case_branch_completes_enum_with_tab() {
        let ctx = egui::Context::default();
        let mut source = "PROGRAM Main\nVAR state:Mode; Flag:BOOL; END_VAR\nCASE state OF\nManual: Flag := FALSE;\n\nEND_CASE;\nEND_PROGRAM".to_owned();
        let mut editor = StEditor {
            project_types: "TYPE Mode:(Off,Manual,Automatic); END_TYPE".into(),
            ..Default::default()
        };
        frame(&ctx, &mut editor, &mut source, vec![]);
        let cursor = source.find("\n\nEND_CASE").unwrap() + 1;
        editor.reveal(cursor..cursor);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Ma".into())],
        );
        assert!(!editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Manual"));
        for _ in 0..2 {
            frame(
                &ctx,
                &mut editor,
                &mut source,
                vec![key(egui::Key::Backspace, egui::Modifiers::NONE)],
            );
        }
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("Au".into())],
        );
        assert!(editor.open);
        assert!(!editor
            .completion
            .hints
            .iter()
            .any(|hint| hint.insert == "Manual"));
        assert_eq!(editor.completion.hints[0].insert, "Automatic");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.contains("\nAutomatic\nEND_CASE"), "{source}");
    }
    #[test]
    fn keyboard_completion_and_undo_use_real_text_edit_state() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "PROGRAM Main\nVAR Lamp : BOOL; END_VAR\n".to_owned();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("La".into())],
        );
        assert!(editor.open);
        assert_eq!(editor.completion.hints[0].label, "Lamp");
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Tab, egui::Modifiers::NONE)],
        );
        assert!(source.ends_with("\nLamp"), "{source}");
        assert!(!editor.open);
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Z, egui::Modifiers::COMMAND)],
        );
        assert!(
            source.ends_with("\nLa"),
            "Completion must be undoable: {source}"
        );
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(
                egui::Key::Z,
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            )],
        );
        assert!(
            source.ends_with("\nLamp"),
            "Completion must support redo: {source}"
        );
    }
    #[test]
    fn escape_dismisses_popup_and_space_does_not_trigger_all_keywords() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = String::new();
        frame(&ctx, &mut editor, &mut source, vec![]);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text("RETURN".into())],
        );
        assert!(editor.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Escape, egui::Modifiers::NONE)],
        );
        assert!(!editor.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![egui::Event::Text(" ".into())],
        );
        assert!(!editor.open);
        frame(
            &ctx,
            &mut editor,
            &mut source,
            vec![key(egui::Key::Space, egui::Modifiers::CTRL)],
        );
        assert!(editor.open);
        assert!(!source.ends_with("  "));
    }
    #[test]
    fn highlighter_preserves_text_and_distinguishes_token_colors() {
        let text = "IF Lamp THEN (* ø *) Message := 'hi'; END_IF;";
        let job = highlight(text, Dialect::Portable, true);
        assert_eq!(job.text, text);
        assert_ne!(job.sections[0].format.color, job.sections[1].format.color);
        let comment = job
            .sections
            .iter()
            .find(|s| &text[s.byte_range.start.0..s.byte_range.end.0] == "(* ø *)")
            .unwrap();
        assert_ne!(comment.format.color, job.sections[0].format.color);
    }
    #[test]
    fn live_local_diagnostic_gutter_selects_error_without_editing_text() {
        let ctx = egui::Context::default();
        let mut editor = StEditor::default();
        let mut source = "VAR_GLOBAL\n    Motor :\nEND_VAR".to_owned();
        let original = source.clone();
        let render = |editor: &mut StEditor, source: &mut String, events| {
            let mut id = egui::Id::NULL;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        id = ui.make_persistent_id("st-source");
                        editor.show(ui, source, Dialect::Portable);
                    });
                },
            );
            id
        };
        render(&mut editor, &mut source, vec![]);
        let id = render(&mut editor, &mut source, vec![]);
        let finding = crate::semantic::Finding {
            severity: "error".into(),
            suggestion: "Complete the declaration".into(),
            location: crate::build_diagnostics::locate(&source, 3, 1, "Unexpected END_VAR".into()),
        };
        editor.semantic_marks = Some(crate::st_marks::Marks::new(
            &source,
            std::iter::once(&finding),
            false,
        ));
        render(&mut editor, &mut source, vec![]);
        assert!(ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with(("diagnostic-gutter-rect", 2usize))))
            .is_some());
        let marks = &editor.local_marks.as_ref().unwrap().2;
        assert!(!marks.items.is_empty());
        let target = marks.items[0].range.clone();
        let line = source
            .chars()
            .take(target.start)
            .filter(|c| *c == '\n')
            .count();
        let rect = ctx
            .data(|data| data.get_temp::<egui::Rect>(id.with(("diagnostic-gutter-rect", line))))
            .unwrap();
        for pressed in [true, false] {
            render(
                &mut editor,
                &mut source,
                vec![
                    egui::Event::PointerMoved(rect.center()),
                    egui::Event::PointerButton {
                        pos: rect.center(),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        let selection = egui::text_edit::TextEditState::load(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
            .unwrap();
        assert_eq!(chars(selection), target);
        assert_eq!(source, original);
        source = "VAR_GLOBAL\n    Motor : BOOL;\nEND_VAR".into();
        render(&mut editor, &mut source, vec![]);
        assert!(editor.local_marks.as_ref().unwrap().2.items.is_empty());
    }
}
