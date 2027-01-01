use eframe::egui;
use st_language::{Dialect, Kind};
use std::ops::Range;
struct Symbol {
    name: String,
    kind: String,
    datatype: String,
    scope: String,
    line: usize,
    range: Range<usize>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Category {
    #[default]
    All,
    Variables,
    Types,
    Members,
    Pous,
}
impl Category {
    fn accepts(self, symbol: &Symbol) -> bool {
        match self {
            Self::All => true,
            Self::Variables => symbol.kind == "VAR" || symbol.kind.starts_with("VAR_"),
            Self::Types => symbol.kind == "TYPE",
            Self::Members => matches!(symbol.kind.as_str(), "STRUCT FIELD" | "ENUM VALUE"),
            Self::Pous => matches!(
                symbol.kind.as_str(),
                "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK"
            ),
        }
    }
}
#[derive(Default)]
pub struct Outline {
    cache: Option<(String, Dialect, Vec<Symbol>)>,
    filter: String,
    alphabetical: bool,
    pub open: bool,
    focus_search: bool,
    selected: usize,
    category: Category,
}
/// Source-only declaration name ranges, shared with project search.
/// These are navigation locations, not resolved symbol identities.
pub(crate) fn declaration_ranges(source: &str, dialect: Dialect) -> Vec<Range<usize>> {
    symbols_with_limit(source, dialect, usize::MAX)
        .into_iter()
        .map(|symbol| symbol.range)
        .collect()
}
pub(crate) fn named_type_choices(source: &str, dialect: Dialect) -> Vec<(String, String)> {
    symbols(source, dialect)
        .into_iter()
        .filter(|symbol| symbol.kind == "TYPE")
        .map(|symbol| (symbol.name, symbol.datatype))
        .collect()
}
fn symbols(source: &str, dialect: Dialect) -> Vec<Symbol> {
    symbols_with_limit(source, dialect, usize::MAX)
}
fn symbols_with_limit(source: &str, dialect: Dialect, limit: usize) -> Vec<Symbol> {
    let mut result = Vec::new();
    let mut pending = None;
    let mut offset = 0;
    let mut line = 1;
    let mut type_section = false;
    let mut type_name_expected = false;
    let mut struct_depth = 0usize;
    let mut bracket_depth = 0usize;
    let tokens = st_language::lex(source, dialect);
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        let start = offset;
        let at_line = line;
        offset += text.chars().count();
        line += text.bytes().filter(|c| *c == b'\n').count();
        if matches!(token.kind, Kind::Whitespace | Kind::Comment) {
            continue;
        }
        let keyword = text.to_ascii_uppercase();
        if keyword == "END_TYPE" && token.kind == Kind::Keyword {
            type_section = false;
            type_name_expected = false;
            struct_depth = 0;
            bracket_depth = 0;
            pending = None;
            continue;
        }
        if type_section {
            match text {
                "(" | "[" => bracket_depth += 1,
                ")" | "]" => bracket_depth = bracket_depth.saturating_sub(1),
                _ => {}
            }
            if token.kind == Kind::Keyword {
                match keyword.as_str() {
                    "STRUCT" | "UNION" => struct_depth += 1,
                    "END_STRUCT" | "END_UNION" => {
                        struct_depth = struct_depth.saturating_sub(1);
                        if struct_depth == 0 && bracket_depth == 0 {
                            type_name_expected = true;
                        }
                    }
                    _ => {}
                }
            }
            if text == ";" && struct_depth == 0 && bracket_depth == 0 {
                type_name_expected = true;
            }
            if type_name_expected && token.kind == Kind::Identifier {
                let next = tokens[index + 1..]
                    .iter()
                    .find(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment));
                if next.is_some_and(|t| &source[t.bytes.clone()] == ":") {
                    result.push(Symbol {
                        name: text.into(),
                        kind: "TYPE".into(),
                        datatype: String::new(),
                        scope: String::new(),
                        line: at_line,
                        range: start..offset,
                    });
                    type_name_expected = false;
                    if result.len() == limit {
                        break;
                    }
                    continue;
                }
            }
        }
        if let Some(kind) = pending.take() {
            if token.kind == Kind::Identifier {
                result.push(Symbol {
                    name: text.into(),
                    kind,
                    datatype: String::new(),
                    scope: String::new(),
                    line: at_line,
                    range: start..offset,
                });
                if result.len() == limit {
                    break;
                }
                continue;
            }
        }
        if matches!(token.kind, Kind::Keyword | Kind::Extension) {
            if keyword == "TYPE" {
                type_section = true;
                type_name_expected = true;
            } else if matches!(keyword.as_str(), "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK") {
                pending = Some(keyword);
            }
        }
    }
    declaration_summaries(source, &tokens, &mut result);
    let members = type_member_symbols(source, &tokens, &result, limit);
    result.extend(members);
    result.extend(variable_symbols(source, &tokens, limit));
    result.sort_by_key(|symbol| symbol.range.start);
    result.truncate(limit);
    result
}

impl Symbol {
    fn qualified_name(&self) -> String {
        if self.scope.is_empty() {
            self.name.clone()
        } else {
            format!("{}.{}", self.scope, self.name)
        }
    }
    fn label(&self) -> String {
        let name = self.qualified_name();
        if self.datatype.is_empty() {
            format!("{name} · {} · {}", self.kind, self.line)
        } else {
            format!("{name} : {} · {} · {}", self.datatype, self.kind, self.line)
        }
    }
    fn search_rank(&self, query: &str) -> Option<usize> {
        let name = self.name.to_lowercase();
        let qualified = self.qualified_name().to_lowercase();
        let metadata = format!("{} {}", self.kind, self.datatype).to_lowercase();
        let query = query.to_lowercase();
        if query.trim().is_empty() {
            return Some(0);
        }
        let mut rank = 0;
        for word in query.split_whitespace() {
            rank += if name == word || qualified == word {
                0
            } else if name.starts_with(word) {
                1
            } else if name.contains(word) {
                2
            } else if qualified.contains(word) {
                3
            } else if metadata.contains(word) {
                4
            } else {
                return None;
            };
        }
        Some(rank)
    }
    fn matches(&self, query: &str) -> bool {
        self.search_rank(query).is_some()
    }
}

type Positioned<'a> = (&'a st_language::Token, Range<usize>, usize);
fn positioned_tokens<'a>(source: &str, tokens: &'a [st_language::Token]) -> Vec<Positioned<'a>> {
    // Keep character ranges and line numbers from one linear token pass.
    let (mut offset, mut line) = (0, 1);
    tokens
        .iter()
        .filter_map(|token| {
            let text = &source[token.bytes.clone()];
            let start = offset;
            let at_line = line;
            offset += text.chars().count();
            line += text.bytes().filter(|b| *b == b'\n').count();
            (!matches!(token.kind, Kind::Whitespace | Kind::Comment)).then_some((
                token,
                start..offset,
                at_line,
            ))
        })
        .collect()
}

fn declaration_summaries(source: &str, tokens: &[st_language::Token], roots: &mut [Symbol]) {
    let positioned = positioned_tokens(source, tokens);
    let starts: std::collections::BTreeMap<_, _> = positioned
        .iter()
        .enumerate()
        .map(|(index, (_, range, _))| (range.start, index))
        .collect();
    let text = |index: usize| &source[positioned[index].0.bytes.clone()];
    for root in roots
        .iter_mut()
        .filter(|symbol| matches!(symbol.kind.as_str(), "TYPE" | "FUNCTION"))
    {
        let Some(&name) = starts.get(&root.range.start) else {
            continue;
        };
        let rhs = name + 2;
        if rhs >= positioned.len() || text(name + 1) != ":" {
            continue;
        }
        if root.kind == "FUNCTION" {
            // Only the return type belongs to the outline; never scan into the body.
            if matches!(positioned[rhs].0.kind, Kind::Type | Kind::Identifier) {
                root.datatype = text(rhs).into();
                if matches!(
                    text(rhs).to_ascii_uppercase().as_str(),
                    "STRING" | "WSTRING"
                ) && rhs + 3 < positioned.len()
                    && text(rhs + 1) == "["
                    && positioned[rhs + 2].0.kind == Kind::Number
                    && text(rhs + 3) == "]"
                {
                    root.datatype = (rhs..=rhs + 3).map(text).collect::<String>();
                }
            }
            continue;
        }
        if text(rhs).is_struct() {
            root.datatype = "STRUCT".into();
            continue;
        }
        let integer = matches!(
            text(rhs).to_ascii_uppercase().as_str(),
            "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
        );
        if text(rhs) == "(" {
            root.datatype = "ENUM".into();
            continue;
        }
        if integer
            && rhs + 2 < positioned.len()
            && text(rhs + 1) == "("
            && positioned[rhs + 2].0.kind == Kind::Identifier
        {
            root.datatype = format!("ENUM : {}", text(rhs));
            continue;
        }
        let mut summary = String::new();
        let mut previous_end = positioned[rhs].0.bytes.start;
        for index in rhs..positioned.len().min(rhs.saturating_add(256)) {
            let token = positioned[index].0;
            let word = text(index);
            if word == ";"
                || word.eq_ignore_ascii_case("END_TYPE")
                || word == ":" && index + 1 < positioned.len() && text(index + 1) == "="
            {
                break;
            }
            if !summary.is_empty() && token.bytes.start > previous_end {
                summary.push(' ');
            }
            summary.push_str(word);
            previous_end = token.bytes.end;
            // Show inline STRUCT as a shape, without including its field body.
            if word.is_struct() || summary.chars().count() > 160 {
                break;
            }
        }
        root.datatype = summary.chars().take(160).collect();
    }
}

fn struct_statement(source: &str, statement: &[Positioned<'_>], scope: &str) -> Vec<Symbol> {
    let Some(colon) = statement
        .iter()
        .position(|(token, _, _)| &source[token.bytes.clone()] == ":")
    else {
        return Vec::new();
    };
    let names = &statement[..colon];
    if names.is_empty()
        || names.len().is_multiple_of(2)
        || !names.iter().enumerate().all(|(i, (token, _, _))| {
            if i.is_multiple_of(2) {
                token.kind == Kind::Identifier
            } else {
                &source[token.bytes.clone()] == ","
            }
        })
    {
        return Vec::new();
    }
    let end = (colon + 1..statement.len())
        .find(|&i| {
            let text = &source[statement[i].0.bytes.clone()];
            text == ":" || text.is_struct()
        })
        .map_or(statement.len(), |i| {
            if source[statement[i].0.bytes.clone()].is_struct() {
                i + 1
            } else {
                i
            }
        });
    if end <= colon + 1 {
        return Vec::new();
    }
    let datatype: String = source
        [statement[colon + 1].0.bytes.start..statement[end - 1].0.bytes.end]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(160)
        .collect();
    names
        .iter()
        .step_by(2)
        .map(|(token, range, line)| Symbol {
            name: source[token.bytes.clone()].into(),
            kind: "STRUCT FIELD".into(),
            datatype: datatype.clone(),
            scope: scope.into(),
            line: *line,
            range: range.clone(),
        })
        .collect()
}
fn nested_struct_fields(
    source: &str,
    positioned: &[Positioned<'_>],
    rhs: usize,
    root: &str,
    limit: usize,
) -> Vec<Symbol> {
    let mut result = Vec::new();
    // Each stack frame tracks the anonymous STRUCT's actual parent field paths.
    let mut stack = vec![(vec![root.to_owned()], rhs + 1)];
    for index in rhs + 1..positioned.len() {
        let word = &source[positioned[index].0.bytes.clone()];
        if positioned[index].0.kind == Kind::Keyword && word.eq_ignore_ascii_case("END_TYPE") {
            break;
        }
        if positioned[index].0.kind == Kind::Keyword && word.is_end_struct() {
            stack.pop();
            let Some(parent) = stack.last_mut() else {
                break;
            };
            parent.1 = index + 1;
            continue;
        }
        let nested =
            positioned[index].0.kind == Kind::Keyword && word.is_struct();
        if nested || word == ";" {
            let Some((scopes, start)) = stack.last_mut() else {
                break;
            };
            let end = if nested { index + 1 } else { index };
            let mut children = Vec::new();
            for scope in scopes.iter() {
                for field in struct_statement(source, &positioned[*start..end], scope) {
                    if nested && field.datatype.is_struct() {
                        children.push(field.qualified_name());
                    }
                    if result.len() == limit {
                        return result;
                    }
                    result.push(field);
                }
            }
            *start = index + 1;
            if nested {
                stack.push((children, index + 1));
            }
        }
    }
    result
}

fn type_member_symbols(
    source: &str,
    tokens: &[st_language::Token],
    roots: &[Symbol],
    limit: usize,
) -> Vec<Symbol> {
    let positioned = positioned_tokens(source, tokens);
    let starts: std::collections::BTreeMap<_, _> = positioned
        .iter()
        .enumerate()
        .map(|(index, (_, range, _))| (range.start, index))
        .collect();
    let text = |index: usize| &source[positioned[index].0.bytes.clone()];
    let mut result = Vec::new();
    for root in roots.iter().filter(|symbol| symbol.kind == "TYPE") {
        let Some(&name) = starts.get(&root.range.start) else {
            continue;
        };
        let rhs = name + 2;
        if rhs >= positioned.len() || text(name + 1) != ":" {
            continue;
        }
        if text(rhs).is_struct() {
            result.extend(nested_struct_fields(
                source,
                &positioned,
                rhs,
                &root.name,
                limit.saturating_sub(result.len()),
            ));
        } else {
            let open = if text(rhs) == "(" {
                rhs
            } else if matches!(
                text(rhs).to_ascii_uppercase().as_str(),
                "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
            ) && rhs + 1 < positioned.len()
                && text(rhs + 1) == "("
            {
                rhs + 1
            } else {
                continue;
            };
            let mut depth = 1usize;
            let mut group = open + 1;
            for index in open + 1..positioned.len() {
                let word = text(index);
                if positioned[index].0.kind == Kind::Keyword
                    && word.eq_ignore_ascii_case("END_TYPE")
                {
                    break;
                }
                if word == "(" {
                    depth += 1;
                }
                if word == ")" {
                    depth -= 1;
                }
                if (word == "," && depth == 1) || depth == 0 {
                    let valid = group < index
                        && positioned[group].0.kind == Kind::Identifier
                        && (index == group + 1
                            || (index >= group + 4
                                && text(group + 1) == ":"
                                && text(group + 2) == "="));
                    if valid {
                        let (token, range, line) = &positioned[group];
                        result.push(Symbol {
                            name: source[token.bytes.clone()].into(),
                            kind: "ENUM VALUE".into(),
                            datatype: root.name.clone(),
                            scope: root.name.clone(),
                            line: *line,
                            range: range.clone(),
                        });
                        if result.len() == limit {
                            return result;
                        }
                    }
                    group = index + 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
        }
    }
    result
}

fn variable_symbols(source: &str, tokens: &[st_language::Token], limit: usize) -> Vec<Symbol> {
    let positioned = positioned_tokens(source, tokens);
    let text = |index: usize| &source[positioned[index].0.bytes.clone()];
    let mut result = Vec::new();
    let mut owner = String::new();
    let mut pending_owner = false;
    let mut section = None;
    let mut statement = 0;
    let mut structs = 0usize;
    for index in 0..positioned.len() {
        let word = text(index).to_ascii_uppercase();
        let token = positioned[index].0;
        if token.kind == Kind::Keyword {
            if matches!(word.as_str(), "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK") {
                pending_owner = true;
                section = None;
                continue;
            }
            if matches!(
                word.as_str(),
                "END_PROGRAM" | "END_FUNCTION" | "END_FUNCTION_BLOCK"
            ) {
                owner.clear();
                section = None;
                pending_owner = false;
                continue;
            }
            if matches!(
                word.as_str(),
                "VAR"
                    | "VAR_INPUT"
                    | "VAR_OUTPUT"
                    | "VAR_IN_OUT"
                    | "VAR_TEMP"
                    | "VAR_GLOBAL"
                    | "VAR_EXTERNAL"
            ) {
                section = Some(word);
                statement = index + 1;
                structs = 0;
                continue;
            }
        }
        if pending_owner {
            if token.kind == Kind::Identifier {
                owner = text(index).to_owned();
            }
            pending_owner = false;
            continue;
        }
        let Some(kind) = &section else {
            continue;
        };
        if token.kind == Kind::Keyword {
            if word == "STRUCT" || word == "UNION" {
                structs += 1;
            }
            if word == "END_STRUCT" || word == "END_UNION" {
                structs = structs.saturating_sub(1);
            }
        }
        let closing = token.kind == Kind::Keyword && word == "END_VAR";
        if (text(index) == ";" && structs == 0) || closing {
            let mut start = statement;
            while start < index
                && matches!(
                    text(start).to_ascii_uppercase().as_str(),
                    "CONSTANT" | "RETAIN" | "NON_RETAIN" | "PERSISTENT"
                )
            {
                start += 1;
            }
            if let Some(colon) = (start..index).find(|&i| text(i) == ":") {
                let names_end = (start..colon)
                    .find(|&i| text(i).eq_ignore_ascii_case("AT"))
                    .unwrap_or(colon);
                let names = &positioned[start..names_end];
                let valid = !names.is_empty()
                    && !names.len().is_multiple_of(2)
                    && names.iter().enumerate().all(|(i, (token, _, _))| {
                        if i.is_multiple_of(2) {
                            token.kind == Kind::Identifier
                        } else {
                            &source[token.bytes.clone()] == ","
                        }
                    });
                let type_end = (colon + 1..index)
                    .find(|&i| text(i) == ":" || text(i).is_struct());
                let type_end = match type_end {
                    Some(i) if text(i).is_struct() => i + 1,
                    Some(i) => i,
                    None => index,
                };
                if valid && type_end > colon + 1 {
                    let datatype = source
                        [positioned[colon + 1].0.bytes.start..positioned[type_end - 1].0.bytes.end]
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(160)
                        .collect::<String>();
                    let scope = if kind == "VAR_GLOBAL" {
                        "Global".to_owned()
                    } else {
                        owner.clone()
                    };
                    for (token, range, line) in names.iter().step_by(2) {
                        let parent = Symbol {
                            name: source[token.bytes.clone()].to_owned(),
                            kind: kind.clone(),
                            datatype: datatype.clone(),
                            scope: scope.clone(),
                            line: *line,
                            range: range.clone(),
                        };
                        let path = parent.qualified_name();
                        result.push(parent);
                        if result.len() == limit {
                            return result;
                        }
                        if datatype.is_struct() {
                            result.extend(nested_struct_fields(
                                source,
                                &positioned,
                                colon + 1,
                                &path,
                                limit.saturating_sub(result.len()),
                            ));
                            if result.len() == limit {
                                return result;
                            }
                        }
                    }
                }
            }
            statement = index + 1;
            if closing {
                section = None;
            }
        }
    }
    result
}
fn nearest_symbol(symbols: &[&Symbol], caret: usize) -> usize {
    symbols
        .iter()
        .enumerate()
        .min_by_key(|(_, symbol)| {
            if caret < symbol.range.start {
                symbol.range.start - caret
            } else {
                caret.saturating_sub(symbol.range.end)
            }
        })
        .map_or(0, |(index, _)| index)
}
impl Outline {
    pub fn open_symbols(&mut self) {
        self.open = true;
        self.focus_search = true;
        self.filter.clear();
        self.category = Category::All;
        self.selected = 0;
    }
    fn dialog(&mut self, ui: &mut egui::Ui, caret: usize, source: &str) -> Option<Range<usize>> {
        if !self.open {
            return None;
        }
        let mut chosen = None;
        // Consume navigation before the search TextEdit can handle these keys.
        let (down, up, page_down, page_up, enter, escape) = ui.input_mut(|input| {
            (
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                input.consume_key(egui::Modifiers::NONE, egui::Key::PageDown),
                input.consume_key(egui::Modifiers::NONE, egui::Key::PageUp),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                input.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        let mut close = escape;
        egui::Window::new(crate::i18n::tr("Go to Symbol"))
            .id(ui.scope_id().with("go-to-symbol"))
            .collapsible(false)
            .resizable(true)
            .default_width(520.)
            .show(ui.ctx(), |ui| {
                let search = ui.add(
                    crate::theme::field(&mut self.filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Search declarations…")))
                        .desired_width(f32::INFINITY),
                );
                let opening = self.focus_search;
                if self.focus_search {
                    search.request_focus();
                    self.focus_search = false;
                }
                if search.changed() {
                    self.selected = 0;
                }
                let previous_category = self.category;
                ui.horizontal_wrapped(|ui| {
                    for (category, label) in [
                        (Category::All, "All"),
                        (Category::Variables, "Variables"),
                        (Category::Types, "Types"),
                        (Category::Members, "Fields / enum values"),
                        (Category::Pous, "POUs"),
                    ] {
                        ui.selectable_value(&mut self.category, category, label);
                    }
                });
                let category_changed = previous_category != self.category;
                if category_changed {
                    self.selected = 0;
                    search.request_focus();
                }
                let query = self.filter.trim().to_lowercase();
                let mut ranked: Vec<_> = self
                    .cache
                    .as_ref()
                    .unwrap()
                    .2
                    .iter()
                    .filter(|symbol| self.category.accepts(symbol))
                    .filter_map(|symbol| symbol.search_rank(&query).map(|rank| (rank, symbol)))
                    .collect();
                ranked.sort_by_key(|(rank, symbol)| (*rank, symbol.range.start));
                let visible: Vec<_> = ranked.into_iter().map(|(_, symbol)| symbol).collect();
                if opening && !search.changed() && !category_changed {
                    self.selected = nearest_symbol(&visible, caret);
                }
                ui.label(crate::i18n::format("{} matching declarations", &[&(visible.len()).to_string()]));
                self.selected = self.selected.min(visible.len().saturating_sub(1));
                if down {
                    self.selected = (self.selected + 1).min(visible.len().saturating_sub(1));
                }
                if up {
                    self.selected = self.selected.saturating_sub(1);
                }
                if page_down {
                    self.selected = self
                        .selected
                        .saturating_add(7)
                        .min(visible.len().saturating_sub(1));
                }
                if page_up {
                    self.selected = self.selected.saturating_sub(7);
                }
                if enter && !escape {
                    chosen = visible
                        .get(self.selected)
                        .map(|symbol| symbol.range.clone());
                }
                let moved = opening
                    || down
                    || up
                    || page_down
                    || page_up
                    || search.changed()
                    || category_changed;
                if visible.is_empty() {
                    ui.label(crate::i18n::tr("No matching declarations"));
                }
                let row_height = 42.;
                let pitch = row_height + ui.spacing().item_spacing.y;
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt("go-to-symbol-results")
                    .max_height(320.);
                if moved {
                    scroll = scroll
                        .vertical_scroll_offset((self.selected as f32 * pitch - 130.).max(0.));
                }
                scroll.show_rows(ui, row_height, visible.len(), |ui, rows| {
                    for index in rows {
                        let symbol = visible[index];
                        let mut text = egui::text::LayoutJob::default();
                        text.append(
                            &symbol.qualified_name(),
                            0.,
                            egui::TextFormat {
                                font_id: egui::TextStyle::Monospace.resolve(ui.style()),
                                color: ui.visuals().text_color(),
                                ..Default::default()
                            },
                        );
                        if !symbol.datatype.is_empty() {
                            text.append(
                                &format!(" : {}", symbol.datatype),
                                0.,
                                egui::TextFormat {
                                    font_id: egui::TextStyle::Monospace.resolve(ui.style()),
                                    color: ui.visuals().weak_text_color(),
                                    ..Default::default()
                                },
                            );
                        }
                        text.append(
                            &format!("\n{} · Line {}", symbol.kind, symbol.line),
                            0.,
                            egui::TextFormat {
                                font_id: egui::TextStyle::Small.resolve(ui.style()),
                                color: ui.visuals().weak_text_color(),
                                ..Default::default()
                            },
                        );
                        text.wrap.max_rows = 2;
                        let row = ui.add_sized(
                            [ui.available_width(), row_height],
                            egui::Button::new(text)
                                .selected(index == self.selected)
                                .frame(index == self.selected),
                        );
                        let row = row.on_hover_ui(|ui| {
                            ui.label(egui::RichText::new(symbol.label()).strong());
                            if let Some(line) = source.lines().nth(symbol.line.saturating_sub(1)) {
                                // Bound the preview even for generated single-line sources.
                                let preview: String = line.chars().take(400).collect();
                                ui.monospace(preview.trim());
                            }
                            ui.label(crate::i18n::tr("Click or press Enter to go to this declaration"));
                        });
                        if row.clicked() {
                            chosen = Some(symbol.range.clone());
                        }
                    }
                });
                ui.separator();
                ui.label(crate::i18n::tr("↑ ↓ Select · PgUp/PgDn Jump · Enter Open · Esc Cancel"));
                close |= ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        if close || chosen.is_some() {
            self.open = false;
        }
        chosen
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        dialect: Dialect,
        caret: usize,
    ) -> Option<Range<usize>> {
        if self
            .cache
            .as_ref()
            .is_none_or(|(text, profile, _)| text != source || *profile != dialect)
        {
            self.cache = Some((source.into(), dialect, symbols(source, dialect)));
        }
        let mut selected = self.dialog(ui, caret, source);
        egui::ComboBox::from_id_salt("st-outline")
            .selected_text(crate::i18n::tr("Deklarasjoner …"))
            .width(170.)
            .show_ui(ui, |ui| {
                if ui.button(crate::i18n::tr("Go to Symbol…  Ctrl+Shift+O")).clicked() {
                    self.open_symbols();
                    procerion_ui::menu::close(ui);
                }
                ui.add(
                    crate::theme::field(&mut self.filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Søk i deklarasjoner …")))
                        .desired_width(262.),
                );
                ui.checkbox(
                    &mut self.alphabetical,
                    crate::i18n::tr("Alfabetisk rekkefølge"),
                );
                ui.separator();
                let symbols = &self.cache.as_ref().unwrap().2;
                if symbols.is_empty() {
                    ui.label(crate::i18n::tr("Ingen deklarasjoner i dette feltet"));
                }
                let query = self.filter.trim().to_lowercase();
                let mut visible: Vec<_> = symbols
                    .iter()
                    .filter(|symbol| symbol.matches(&query))
                    .collect();
                if self.alphabetical {
                    visible.sort_by_cached_key(|symbol| (symbol.name.to_lowercase(), symbol.line));
                }
                if !symbols.is_empty() && visible.is_empty() {
                    ui.label(crate::i18n::tr("Ingen treff"));
                }
                let row_height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical()
                    .id_salt("st-outline-results")
                    .max_height(240.)
                    .show_rows(ui, row_height, visible.len(), |ui, rows| {
                        for index in rows {
                            let symbol = visible[index];
                            if ui
                                .add_sized(
                                    [ui.available_width(), row_height],
                                    egui::Button::new(symbol.label())
                                        .frame(false)
                                        .wrap_mode(egui::TextWrapMode::Truncate),
                                )
                                .clicked()
                            {
                                selected = Some(symbol.range.clone());
                            }
                        }
                    });
            });
        selected
    }
}
/// A UNION is laid out like a STRUCT here: its members are listed and completed the same way.
trait StructWord {
    fn is_struct(&self) -> bool;
    fn is_end_struct(&self) -> bool;
}

impl StructWord for str {
    fn is_struct(&self) -> bool {
        self.eq_ignore_ascii_case("STRUCT") || self.eq_ignore_ascii_case("UNION")
    }

    fn is_end_struct(&self) -> bool {
        self.eq_ignore_ascii_case("END_STRUCT") || self.eq_ignore_ascii_case("END_UNION")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn function_outline_shows_declared_return_types_without_body_or_input_names() {
        let source = "// ø\r\nFUNCTION IsReady : (* documented *) BOOL\nVAR_INPUT Enable:BOOL; END_VAR IsReady := Enable; END_FUNCTION\n\
            FUNCTION Scale : REAL VAR_INPUT Raw:INT; END_VAR Scale := 1.0; END_FUNCTION\n\
            FUNCTION ReadState : MyState END_FUNCTION\n\
            FUNCTION Display : STRING[(* length *)80] END_FUNCTION\n\
            FUNCTION Incomplete : VAR_INPUT Missing:BOOL; END_VAR END_FUNCTION\n\
            FUNCTION_BLOCK Control VAR_INPUT Input:BOOL; END_VAR END_FUNCTION_BLOCK";
        let entries = symbols(source, Dialect::Portable);
        let functions: Vec<_> = entries.iter().filter(|s| s.kind == "FUNCTION").collect();
        assert_eq!(
            functions
                .iter()
                .map(|s| s.datatype.as_str())
                .collect::<Vec<_>>(),
            vec!["BOOL", "REAL", "MyState", "STRING[80]", ""]
        );
        assert!(functions[0].matches("isready bool"));
        assert!(functions[2].matches("readstate mystate"));
        assert!(!functions[0].matches("enable"));
        for symbol in functions {
            assert_eq!(
                source
                    .chars()
                    .skip(symbol.range.start)
                    .take(symbol.range.len())
                    .collect::<String>(),
                symbol.name
            );
        }
        assert!(entries
            .iter()
            .find(|s| s.name == "Control")
            .unwrap()
            .datatype
            .is_empty());
    }
    #[test]
    fn named_type_summaries_are_searchable_without_initializers_or_field_bodies() {
        let source = "// ø\r\nTYPE Flag: BOOL := FALSE; Signals: ARRAY[0..3] OF (* note *) Flag; \
            Label:STRING[80]; Window:INT(0..100); State:STRUCT Ready:BOOL; END_STRUCT \
            Mode:(IdleMode,RunMode); TypedMode:INT(IdleTyped,RunTyped); END_TYPE";
        let entries = symbols(source, Dialect::Portable);
        let types: Vec<_> = entries.iter().filter(|s| s.kind == "TYPE").collect();
        assert_eq!(
            types
                .iter()
                .map(|s| s.datatype.as_str())
                .collect::<Vec<_>>(),
            vec![
                "BOOL",
                "ARRAY[0..3] OF Flag",
                "STRING[80]",
                "INT(0..100)",
                "STRUCT",
                "ENUM",
                "ENUM : INT"
            ]
        );
        assert!(types[0].matches("flag bool"));
        assert!(types[1].matches("signals array flag"));
        assert!(!types[0].matches("false"));
        assert!(!types[4].matches("ready"));
        for symbol in types {
            assert_eq!(
                source
                    .chars()
                    .skip(symbol.range.start)
                    .take(symbol.range.len())
                    .collect::<String>(),
                symbol.name
            );
        }
    }
    #[test]
    fn symbol_dialog_can_reveal_and_search_declarations_beyond_two_thousand() {
        let mut source = String::from("// ø\r\nPROGRAM Main VAR\n");
        for i in 0..2100 {
            source.push_str(&format!("Variable{i}:BOOL;\n"));
        }
        let start = source.chars().count();
        source.push_str("LateVariable:BOOL; END_VAR END_PROGRAM");
        assert!(symbols(&source, Dialect::Portable).len() > 2000);
        let ctx = egui::Context::default();
        let mut outline = Outline::default();
        let frame = |outline: &mut Outline, events| {
            let mut chosen = None;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        chosen = outline.show(ui, &source, Dialect::Portable, start + 2);
                    });
                },
            );
            chosen
        };
        let enter = || egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        outline.open_symbols();
        frame(&mut outline, vec![]);
        assert_eq!(frame(&mut outline, vec![enter()]), Some(start..start + 12));
        outline.open_symbols();
        frame(&mut outline, vec![]);
        frame(&mut outline, vec![egui::Event::Text("LateVariable".into())]);
        assert_eq!(frame(&mut outline, vec![enter()]), Some(start..start + 12));
    }
    #[test]
    fn categories_separate_types_members_variables_and_pous() {
        let source =
            "TYPE State:STRUCT Enabled:BOOL; END_STRUCT Mode:(IdleMode,RunMode); END_TYPE \
            PROGRAM Main VAR_LOCAL:BOOL; VAR Flag:BOOL; END_VAR END_PROGRAM \
            FUNCTION_BLOCK Control VAR_INPUT Start:BOOL; END_VAR END_FUNCTION_BLOCK \
            FUNCTION Read:BOOL END_FUNCTION VAR_GLOBAL Shared:INT; END_VAR";
        let items = symbols(source, Dialect::Portable);
        let names = |category: Category| {
            items
                .iter()
                .filter(|s| category.accepts(s))
                .map(|s| s.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(Category::Types), vec!["State", "Mode"]);
        assert_eq!(
            names(Category::Members),
            vec!["Enabled", "IdleMode", "RunMode"]
        );
        assert_eq!(names(Category::Variables), vec!["Flag", "Start", "Shared"]);
        assert_eq!(names(Category::Pous), vec!["Main", "Control", "Read"]);
        assert_eq!(names(Category::All).len(), 11);
        let mut outline = Outline {
            category: Category::Members,
            ..Default::default()
        };
        outline.open_symbols();
        assert!(outline.category == Category::All);
    }
    #[test]
    fn initial_symbol_tracks_character_position_and_empty_sources() {
        let source = "// ø Unicode\r\nPROGRAM Main VAR Ready:BOOL; Count:INT; END_VAR END_PROGRAM";
        let items = symbols(source, Dialect::Portable);
        let refs: Vec<_> = items.iter().collect();
        let count = refs.iter().position(|s| s.name == "Count").unwrap();
        for caret in refs[count].range.clone() {
            assert_eq!(nearest_symbol(&refs, caret), count);
        }
        assert_eq!(nearest_symbol(&refs, 0), 0);
        assert_eq!(nearest_symbol(&refs, source.chars().count()), count);
        assert_eq!(nearest_symbol(&[], usize::MAX), 0);
    }
    #[test]
    fn symbol_search_combines_words_and_prefers_names_to_metadata() {
        let source = "PROGRAM Main VAR Count:BOOL; Counter:INT; TotalCount:INT; Other:Count; END_VAR END_PROGRAM";
        let items = symbols(source, Dialect::Portable);
        let exact = items.iter().find(|s| s.name == "Count").unwrap();
        let prefix = items.iter().find(|s| s.name == "Counter").unwrap();
        let contains = items.iter().find(|s| s.name == "TotalCount").unwrap();
        let metadata = items.iter().find(|s| s.name == "Other").unwrap();
        assert!(exact.search_rank("count") < prefix.search_rank("count"));
        assert!(prefix.search_rank("count") < contains.search_rank("count"));
        assert!(contains.search_rank("count") < metadata.search_rank("count"));
        assert!(exact.matches("  MAIN  bool count "));
        assert!(!exact.matches("count int"));
        assert!(prefix.matches("INT main counter"));
        assert!(exact.matches("   "));
        assert!(exact.search_rank("absent").is_none());
    }
    #[test]
    fn keyboard_symbol_navigation_and_cancel_leave_source_unchanged() {
        let ctx = egui::Context::default();
        let source = "PROGRAM Main VAR Ready:BOOL; Count:INT; END_VAR END_PROGRAM";
        let mut outline = Outline::default();
        outline.open_symbols();
        let navigate = |outline: &mut Outline, events| {
            let mut selected = None;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        selected = outline.show(ui, source, Dialect::Portable, 0);
                    });
                },
            );
            selected
        };
        assert!(navigate(&mut outline, vec![]).is_none());
        outline.filter = "count".into();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let range = navigate(&mut outline, vec![key(egui::Key::Enter)]).unwrap();
        assert_eq!(
            source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Count"
        );
        assert!(!outline.open);
        outline.open_symbols();
        assert!(navigate(&mut outline, vec![key(egui::Key::Escape)]).is_none());
        assert!(!outline.open);
    }
    #[test]
    fn includes_all_types_without_treating_nested_fields_or_enum_values_as_types() {
        let source = "TYPE\r\nTAlias:INT;\r\nTData:STRUCT Field:BOOL; Nested:STRUCT Hidden:INT; END_STRUCT; END_STRUCT;\r\nTMode:(Off, On);\r\nTValues:ARRAY[0..3] OF INT;\r\nEND_TYPE\r\nPROGRAM Main END_PROGRAM";
        let items: Vec<_> = symbols(source, Dialect::Portable)
            .into_iter()
            .filter(|symbol| matches!(symbol.kind.as_str(), "TYPE" | "PROGRAM"))
            .collect();
        assert_eq!(
            items.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["TAlias", "TData", "TMode", "TValues", "Main"]
        );
        assert_eq!(
            items.iter().map(|s| s.line).collect::<Vec<_>>(),
            vec![2, 3, 4, 5, 7]
        );
        for item in items {
            assert_eq!(
                source
                    .chars()
                    .skip(item.range.start)
                    .take(item.range.len())
                    .collect::<String>(),
                item.name
            );
        }
    }
    #[test]
    fn ignores_comments_strings_and_counts_unicode_and_crlf() {
        let source = "(* PROGRAM Fake *)\r\nPROGRAM Øvelse\nVAR s: STRING := 'FUNCTION fake'; END_VAR\nEND_PROGRAM\nFUNCTION (* doc *) Calc : BOOL\nEND_FUNCTION\nTYPE TState : INT; END_TYPE";
        let items = symbols(source, Dialect::Portable);
        assert_eq!(
            items.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["Øvelse", "s", "Calc", "TState"]
        );
        assert_eq!(items[0].line, 2);
        assert_eq!(
            source
                .chars()
                .skip(items[0].range.start)
                .take(items[0].range.len())
                .collect::<String>(),
            "Øvelse"
        );
        assert_eq!(
            items.iter().find(|item| item.name == "Calc").unwrap().line,
            5
        );
    }
}

#[cfg(test)]
mod variable_outline_tests {
    use super::*;
    #[test]
    fn grouped_globals_located_variables_and_scopes_have_precise_navigation_ranges() {
        let source="(* ø *)\r\nVAR_GLOBAL CONSTANT Shared : INT := 2; END_VAR\r\nPROGRAM Main\r\nVAR Enable, Permit:BOOL; Output AT %QX0.0:BOOL; Sensors:ARRAY[0..2] OF INT; END_VAR\r\nEND_PROGRAM\r\nFUNCTION_BLOCK Drive VAR_INPUT Enable:BOOL; END_VAR END_FUNCTION_BLOCK";
        let entries = symbols(source, Dialect::Portable);
        let names: Vec<_> = entries.iter().map(|s| s.qualified_name()).collect();
        assert_eq!(
            names,
            vec![
                "Global.Shared",
                "Main",
                "Main.Enable",
                "Main.Permit",
                "Main.Output",
                "Main.Sensors",
                "Drive",
                "Drive.Enable"
            ]
        );
        for entry in &entries {
            assert_eq!(
                source
                    .chars()
                    .skip(entry.range.start)
                    .take(entry.range.len())
                    .collect::<String>(),
                entry.name
            );
        }
        let sensors = entries.iter().find(|s| s.name == "Sensors").unwrap();
        assert_eq!(sensors.datatype, "ARRAY[0..2] OF INT");
        assert!(sensors.matches("array"));
        assert!(sensors.matches("main.sensors"));
        assert_eq!(entries.iter().filter(|s| s.name == "Enable").count(), 2);
    }
    #[test]
    fn initializers_and_comments_are_ignored_while_inline_struct_fields_are_navigable() {
        let source="PROGRAM Main VAR S:STRING:='VAR Fake:BOOL; END_VAR'; State:STRUCT Field:BOOL; Nested:STRUCT Hidden:INT; END_STRUCT; END_STRUCT; Incomplete:; END_VAR // VAR Ghost:BOOL;\nEND_PROGRAM";
        let entries = symbols(source, Dialect::Portable);
        assert_eq!(
            entries.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["Main", "S", "State", "Field", "Nested", "Hidden"]
        );
        assert_eq!(entries[2].datatype, "STRUCT");
    }
    #[test]
    fn types_after_struct_without_semicolon_remain_in_the_outline() {
        let entries = symbols(
            "TYPE Data:STRUCT Flag:BOOL; END_STRUCT Alias:Data; END_TYPE",
            Dialect::Portable,
        );
        assert_eq!(
            entries.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            vec!["Data", "Flag", "Alias"]
        );
    }
}

#[cfg(test)]
mod type_member_outline_tests {
    use super::*;
    #[test]
    fn a_union_lists_its_members_like_a_struct() {
        let source = "TYPE Word32 : UNION Bits : DWORD; Value : REAL; END_UNION; END_TYPE
            PROGRAM Main VAR Raw : UNION Low : BYTE; High : WORD; END_UNION; Count : INT; END_VAR END_PROGRAM";
        let entries = symbols(source, Dialect::Portable);
        let fields: Vec<_> = entries.iter().filter(|s| s.kind == "STRUCT FIELD").map(|s| s.qualified_name()).collect();
        assert!(fields.contains(&"Word32.Bits".to_string()), "{fields:?}");
        assert!(fields.contains(&"Word32.Value".to_string()), "{fields:?}");
        assert!(fields.contains(&"Main.Raw.Low".to_string()), "{fields:?}");
        assert!(entries.iter().any(|s| s.name == "Count"));
        assert!(st_language::structure::check(source, Dialect::Portable).is_empty());
    }
    #[test]
    fn inline_struct_variables_keep_program_global_and_declaration_only_paths() {
        let source = "// ø\r\nPROGRAM Main VAR Left,Right:STRUCT Enabled:BOOL; \
            State:STRUCT Count:INT; END_STRUCT; END_STRUCT; END_VAR END_PROGRAM \
            VAR_GLOBAL Shared:STRUCT Ready:BOOL; END_STRUCT; END_VAR";
        let entries = symbols(source, Dialect::Portable);
        let fields: Vec<_> = entries
            .iter()
            .filter(|s| s.kind == "STRUCT FIELD")
            .collect();
        let names: Vec<_> = fields.iter().map(|s| s.qualified_name()).collect();
        assert_eq!(
            names,
            vec![
                "Main.Left.Enabled",
                "Main.Right.Enabled",
                "Main.Left.State",
                "Main.Right.State",
                "Main.Left.State.Count",
                "Main.Right.State.Count",
                "Global.Shared.Ready"
            ]
        );
        assert!(fields
            .iter()
            .find(|s| s.qualified_name() == "Main.Right.State.Count")
            .unwrap()
            .matches("main.right.state.count int"));
        for field in fields {
            assert_eq!(
                source
                    .chars()
                    .skip(field.range.start)
                    .take(field.range.len())
                    .collect::<String>(),
                field.name
            );
        }
        let declarations = symbols(
            "VAR State:STRUCT Ready:BOOL; END_STRUCT; END_VAR",
            Dialect::Portable,
        );
        assert!(declarations
            .iter()
            .any(|s| s.qualified_name() == "State.Ready"));
        let arrays = symbols(
            "VAR Values:ARRAY[0..3] OF STRUCT Sample:BOOL; END_STRUCT; END_VAR",
            Dialect::Portable,
        );
        assert!(!arrays.iter().any(|s| s.name == "Sample"));
    }
    #[test]
    fn nested_anonymous_struct_fields_keep_parent_paths_and_source_identity() {
        let source = "// ø\r\nTYPE Plant:STRUCT Unit:STRUCT Enabled,Ready:BOOL; \
            State:STRUCT Count:INT := InitialCount; END_STRUCT; END_STRUCT; \
            Left,Right:STRUCT Alarm:BOOL; END_STRUCT; \
            Values:ARRAY[0..2] OF STRUCT Sample:INT; END_STRUCT; END_STRUCT END_TYPE";
        let entries = symbols(source, Dialect::Portable);
        let fields: Vec<_> = entries
            .iter()
            .filter(|s| s.kind == "STRUCT FIELD")
            .collect();
        assert_eq!(
            fields
                .iter()
                .map(|s| s.qualified_name())
                .collect::<Vec<_>>(),
            vec![
                "Plant.Unit",
                "Plant.Unit.Enabled",
                "Plant.Unit.Ready",
                "Plant.Unit.State",
                "Plant.Unit.State.Count",
                "Plant.Left",
                "Plant.Right",
                "Plant.Left.Alarm",
                "Plant.Right.Alarm",
                "Plant.Values"
            ]
        );
        let count = fields.iter().find(|s| s.name == "Count").unwrap();
        assert!(count.matches("plant.unit.state.count int"));
        assert!(!count.matches("initialcount"));
        for field in fields {
            assert_eq!(
                source
                    .chars()
                    .skip(field.range.start)
                    .take(field.range.len())
                    .collect::<String>(),
                field.name
            );
        }
    }
    #[test]
    fn struct_fields_and_enum_values_keep_qualified_names_and_exact_ranges() {
        let source="(* ø *)\r\nTYPE\r\nData:STRUCT\r\n    Enabled, Ready:BOOL;\r\n    Nested:STRUCT Hidden:INT; END_STRUCT;\r\nEND_STRUCT\r\nMode:(Stopped:=0, Manual:=10, Automatic:=20);\r\nEND_TYPE";
        let entries = symbols(source, Dialect::Portable);
        assert_eq!(
            entries
                .iter()
                .map(|s| s.qualified_name())
                .collect::<Vec<_>>(),
            vec![
                "Data",
                "Data.Enabled",
                "Data.Ready",
                "Data.Nested",
                "Data.Nested.Hidden",
                "Mode",
                "Mode.Stopped",
                "Mode.Manual",
                "Mode.Automatic"
            ]
        );
        for entry in &entries {
            assert_eq!(
                source
                    .chars()
                    .skip(entry.range.start)
                    .take(entry.range.len())
                    .collect::<String>(),
                entry.name
            );
        }
        let enabled = entries.iter().find(|s| s.name == "Enabled").unwrap();
        assert_eq!(enabled.datatype, "BOOL");
        assert_eq!(enabled.line, 4);
        assert!(enabled.matches("data.enabled"));
        assert!(enabled.matches("bool"));
        assert!(entries
            .iter()
            .find(|s| s.name == "Manual")
            .unwrap()
            .matches("enum value"));
    }
    #[test]
    fn initializer_identifiers_nested_enum_expressions_and_subranges_are_not_members() {
        let source="TYPE Data:STRUCT Name:STRING:='Hidden:BOOL;'; Value:INT:=DefaultValue; END_STRUCT Mode:INT(Stopped:=0,Manual:=Lookup(1,2),Automatic:=20); Count:INT(0..3); END_TYPE";
        let members: Vec<_> = symbols(source, Dialect::Portable)
            .into_iter()
            .filter(|s| !s.scope.is_empty())
            .map(|s| s.name)
            .collect();
        assert_eq!(
            members,
            vec!["Name", "Value", "Stopped", "Manual", "Automatic"]
        );
    }
}
