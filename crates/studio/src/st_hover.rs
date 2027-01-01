//! Semantic identifier tooltips; cached per exact analysis revision and source.
use crate::semantic::{Report, Symbol};
use eframe::egui;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Declaration,
    Write,
    Use,
}
impl Access {
    pub fn label(self) -> &'static str {
        match self {
            Self::Declaration => crate::i18n::tr("Declaration"),
            Self::Write => crate::i18n::tr("Write"),
            Self::Use => "Use",
        }
    }
}
pub struct OccurrenceRow<'a> {
    pub start: usize,
    pub line: usize,
    pub column: usize,
    pub access: Access,
    pub preview: &'a str,
    pub current: bool,
}
fn line_preview(line: &str, column: usize) -> String {
    let start = column.saturating_sub(41);
    let mut text = if start > 0 {
        "…".to_owned()
    } else {
        String::new()
    };
    text.extend(line.chars().skip(start).take(160));
    if line.chars().count() > start + 160 {
        text.push('…');
    }
    text.trim().to_owned()
}
struct Item {
    line: usize,
    column: usize,
    preview: String,
    access: Access,
    range: std::ops::Range<usize>,
    symbol: Symbol,
    details: Option<std::sync::Arc<crate::st_documentation::Details>>,
}
pub struct OccurrenceSummary<'a> {
    pub name: &'a str,
    pub datatype: &'a str,
    pub current: usize,
    pub total: usize,
}
pub struct Model {
    source: String,
    context: String,
    revision: u64,
    task: bool,
    items: Vec<Item>,
}
impl Model {
    pub fn matches(&self, source: &str, context: &str, revision: u64, task: bool) -> bool {
        self.source == source
            && self.context == context
            && self.revision == revision
            && self.task == task
    }
    pub fn new(
        source: &str,
        context: &str,
        revision: u64,
        task: bool,
        object: Option<usize>,
        report: &Report,
        declarations: bool,
    ) -> Self {
        let mut items = std::collections::BTreeMap::new();
        let mut documentation = crate::st_documentation::Index::new(context);
        let mut tokens = std::collections::BTreeMap::new();
        let lines: Vec<_> = source.lines().collect();
        let (mut position, mut line, mut column) = (0, 1, 1);
        for token in st_language::lex(source, st_language::Dialect::Codesys) {
            let text = &source[token.bytes];
            let (start, at_line, at_column) = (position, line, column);
            for character in text.chars() {
                position += 1;
                if character == '\n' {
                    line += 1;
                    column = 1;
                } else {
                    column += 1;
                }
            }
            if token.kind == st_language::Kind::Identifier {
                tokens.insert((at_line, at_column), (start..position, text));
            }
        }
        let mut add = |line: usize, column: usize, symbol: Symbol, access: Access| {
            let local_line = if declarations {
                line.saturating_sub(1)
            } else {
                line
            };
            let Some((range, name)) = tokens.get(&(local_line, column)) else {
                return;
            };
            if name.eq_ignore_ascii_case(&symbol.name) {
                let location = symbol.member_location.as_ref().unwrap_or(&symbol.location);
                let details = if symbol.external {
                    None
                } else {
                    documentation.get(location).or_else(|| {
                        (location.object == object)
                            .then(|| {
                                crate::st_documentation::describe(
                                    source,
                                    location.line.saturating_sub(usize::from(declarations)),
                                    location.column,
                                    &location.code_line,
                                )
                            })
                            .flatten()
                            .map(std::sync::Arc::new)
                    })
                };
                items.insert(
                    range.start,
                    Item {
                        line: local_line,
                        column,
                        preview: line_preview(
                            lines.get(local_line.saturating_sub(1)).unwrap_or(&""),
                            column,
                        ),
                        access,
                        range: range.clone(),
                        symbol,
                        details,
                    },
                );
            }
        };
        for symbol in report.symbols.iter().filter(|symbol| {
            !symbol.external
                && matches!(symbol.kind.as_str(), "variable" | "enumValue")
                && symbol.location.object == object
        }) {
            if let Some(resolved) =
                report.symbol_at(object, symbol.location.line, symbol.location.column)
            {
                add(
                    symbol.location.line,
                    symbol.location.column,
                    resolved,
                    Access::Declaration,
                );
            }
        }
        for usage in report
            .definitions
            .iter()
            .filter(|usage| usage.object == object)
        {
            if let Some(symbol) = report.symbol_at(object, usage.line, usage.column) {
                add(
                    usage.line,
                    usage.column,
                    symbol,
                    if usage.access == "write" {
                        Access::Write
                    } else {
                        Access::Use
                    },
                );
            }
        }
        Self {
            source: source.into(),
            context: context.into(),
            revision,
            task,
            items: items.into_values().collect(),
        }
    }
    pub fn peek(&self, source: &str, cursor: usize) -> Option<crate::st_peek::Definition> {
        if self.source != source {
            return None;
        }
        let item = self.items.iter().find(|item| {
            item.range.start <= cursor && cursor <= item.range.end && !item.symbol.external
        })?;
        let symbol = &item.symbol;
        let location = symbol.member_location.as_ref().unwrap_or(&symbol.location);
        let index = crate::st_documentation::Index::new(&self.context);
        let target = index.source_for(location)?;
        let range = crate::build_diagnostics::range(target, location)?;
        let name = target
            .chars()
            .skip(range.start)
            .take(range.len())
            .collect::<String>();
        if !name.eq_ignore_ascii_case(&symbol.name) {
            return None;
        }
        let mut preview = crate::st_peek::Definition::new(
            target,
            location.line,
            symbol.name.clone(),
            format!("{}:{}:{}", location.source, location.line, location.column),
        )?;
        preview.datatype = symbol.datatype.chars().take(500).collect();
        preview.signature = symbol.signature.chars().take(1000).collect();
        preview.documentation = item
            .details
            .as_ref()
            .map_or_else(String::new, |details| details.documentation.clone());
        preview.stamp = Some((self.context.clone(), self.revision, self.task));
        Some(preview)
    }
    pub fn preview_current(&self, source: &str, preview: &crate::st_peek::Definition) -> bool {
        self.source == source
            && preview
                .stamp
                .as_ref()
                .is_some_and(|(context, revision, task)| {
                    self.context == *context && self.revision == *revision && self.task == *task
                })
    }
    #[cfg(test)]
    pub fn at(&self, source: &str, cursor: usize) -> Option<&Symbol> {
        if self.source != source {
            return None;
        }
        self.items
            .iter()
            .find(|item| item.range.start <= cursor && cursor <= item.range.end)
            .map(|item| &item.symbol)
    }
    fn occurrences<'a>(
        &'a self,
        source: &str,
        cursor: usize,
    ) -> impl Iterator<Item = &'a std::ops::Range<usize>> {
        let selected = (self.source == source)
            .then(|| {
                self.items.iter().find(|item| {
                    item.range.start <= cursor
                        && cursor <= item.range.end
                        && !item.symbol.external
                        && matches!(
                            item.symbol.kind.as_str(),
                            "variable" | "member" | "enumValue"
                        )
                })
            })
            .flatten();
        self.items
            .iter()
            .filter(move |item| {
                selected.is_some_and(|selected| {
                    let left = &selected.symbol;
                    let right = &item.symbol;
                    let a = left.member_location.as_ref().unwrap_or(&left.location);
                    let b = right.member_location.as_ref().unwrap_or(&right.location);
                    left.kind == right.kind
                        && left.name.eq_ignore_ascii_case(&right.name)
                        && a.object == b.object
                        && a.source == b.source
                        && a.line == b.line
                        && a.column == b.column
                })
            })
            .map(|item| &item.range)
    }
    pub fn access_at(&self, source: &str, cursor: usize) -> Option<Access> {
        if self.source != source {
            return None;
        }
        let index = self
            .items
            .partition_point(|item| item.range.start <= cursor)
            .checked_sub(1)?;
        let item = &self.items[index];
        (cursor <= item.range.end).then_some(item.access)
    }
    pub fn occurrence_summary(&self, source: &str, cursor: usize) -> Option<OccurrenceSummary<'_>> {
        let mut total = 0;
        let mut current = 0;
        for range in self.occurrences(source, cursor) {
            total += 1;
            if range.start <= cursor && cursor <= range.end {
                current = total;
            }
        }
        if current == 0 {
            return None;
        }
        let item = self
            .items
            .iter()
            .find(|item| item.range.start <= cursor && cursor <= item.range.end)?;
        Some(OccurrenceSummary {
            name: &item.symbol.name,
            datatype: &item.symbol.datatype,
            current,
            total,
        })
    }
    pub fn occurrence_targets(&self, source: &str, cursor: usize) -> Vec<std::ops::Range<usize>> {
        self.occurrences(source, cursor).cloned().collect()
    }
    pub fn occurrence_rows(
        &self,
        source: &str,
        cursor: usize,
        writes_only: bool,
    ) -> Vec<OccurrenceRow<'_>> {
        self.occurrence_targets(source, cursor)
            .into_iter()
            .filter_map(|range| {
                let item = &self.items[self
                    .items
                    .binary_search_by_key(&range.start, |item| item.range.start)
                    .ok()?];
                if writes_only && item.access != Access::Write {
                    return None;
                }
                Some(OccurrenceRow {
                    start: range.start,
                    line: item.line,
                    column: item.column,
                    access: item.access,
                    preview: &item.preview,
                    current: range.start <= cursor && cursor <= range.end,
                })
            })
            .collect()
    }
    pub fn next_occurrence(&self, source: &str, cursor: usize, previous: bool) -> Option<usize> {
        let ranges: Vec<_> = self.occurrences(source, cursor).collect();
        let current = ranges
            .iter()
            .find(|range| range.start <= cursor && cursor <= range.end)?
            .start;
        if previous {
            ranges
                .iter()
                .rev()
                .find(|range| range.start < current)
                .or_else(|| ranges.last())
        } else {
            ranges
                .iter()
                .find(|range| range.start > current)
                .or_else(|| ranges.first())
        }
        .map(|range| range.start)
    }
    pub fn paint_occurrences(
        &self,
        ui: &egui::Ui,
        output: &egui::text_edit::TextEditOutput,
        source: &str,
    ) {
        if !output.response.has_focus() {
            return;
        }
        let Some(cursor) = output
            .cursor_range
            .filter(|range| range.primary.index == range.secondary.index)
        else {
            return;
        };
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(output.text_clip_rect));
        for range in self.occurrences(source, cursor.primary.index.0) {
            let color = if self.access_at(source, range.start) == Some(Access::Write) {
                crate::theme::accent()
            } else {
                crate::theme::type_color()
            };
            let start = output
                .galley
                .pos_from_cursor(egui::text::CCursor::new(range.start))
                .translate(output.galley_pos.to_vec2());
            let end = output
                .galley
                .pos_from_cursor(egui::text::CCursor::new(range.end))
                .translate(output.galley_pos.to_vec2());
            let rect = egui::Rect::from_min_max(start.min, egui::pos2(end.left(), start.bottom()));
            if painter.clip_rect().intersects(rect) {
                painter.rect_filled(rect, 2., color.linear_multiply(0.09));
                painter.rect_stroke(
                    rect,
                    2.,
                    egui::Stroke::new(0.7_f32, color.linear_multiply(0.55)),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        output: &egui::text_edit::TextEditOutput,
        source: &str,
        id: egui::Id,
    ) -> Option<usize> {
        if self.source != source {
            return None;
        }
        let pointer = ui.ctx().pointer_hover_pos().filter(|point| {
            output.response.rect.contains(*point) && ui.clip_rect().contains(*point)
        })?;
        let cursor = output
            .galley
            .cursor_from_pos(pointer - output.galley_pos)
            .index
            .0;
        let item = self
            .items
            .iter()
            .find(|item| item.range.start <= cursor && cursor <= item.range.end)?;
        let start = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(item.range.start))
            .translate(output.galley_pos.to_vec2());
        let end = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(item.range.end))
            .translate(output.galley_pos.to_vec2());
        let rect = egui::Rect::from_min_max(start.min, egui::pos2(end.left(), start.bottom()));
        if !rect.contains(pointer) {
            return None;
        }
        let command = ui.input(|input| input.modifiers.command);
        if command && !item.symbol.external {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            ui.painter().line_segment(
                [start.left_bottom(), egui::pos2(end.left(), start.bottom())],
                egui::Stroke::new(1_f32, crate::theme::accent()),
            );
            if ui.input(|input| input.pointer.button_clicked(egui::PointerButton::Primary)) {
                return Some(item.range.start);
            }
        }
        ui.interact(
            rect,
            id.with(("semantic-hover", item.range.start)),
            egui::Sense::hover(),
        )
        .on_hover_ui(|ui| {
            let symbol = &item.symbol;
            ui.set_max_width(560.);
            ui.horizontal(|ui| {
                ui.weak(&symbol.kind);
                ui.strong(&symbol.name);
            });
            ui.monospace(format!("{} : {}", symbol.name, symbol.datatype));
            ui.weak(crate::i18n::format("Scope: {}", &[&symbol.scope.to_string()]));
            ui.weak(crate::i18n::format("Access: {}", &[(item.access.label())]));
            if let Some(details) = &item.details {
                ui.separator();
                ui.monospace(&details.declaration);
                if !details.documentation.is_empty() {
                    ui.add_space(5.);
                    ui.label(&details.documentation);
                }
            }
            if !symbol.signature.is_empty() {
                ui.monospace(&symbol.signature);
            }
            let location = symbol.member_location.as_ref().unwrap_or(&symbol.location);
            ui.label(format!(
                "{}:{}:{}",
                location.source, location.line, location.column
            ));
            if !symbol.external {
                ui.separator();
                ui.weak(crate::i18n::tr("Ctrl/Cmd+click · Go to Definition"));
            }
        });
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peek_resolves_verified_cross_source_declarations_and_checks_analysis_revision() {
        let source = "PROGRAM Main\nGlobalReady := TRUE;\nEND_PROGRAM";
        let globals = "VAR_GLOBAL\n    GlobalReady : BOOL; // Enables the machine.\nEND_VAR\n";
        let target = serde_json::json!({"source":"Globals","object":2,"line":2,"column":5,"message":"Declaration","code_line":"    GlobalReady : BOOL; // Enables the machine."});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"GLOBALREADY","kind":"variable","scope":"Globals","datatype":"BOOL","location":target}],
            "definitions":[{"name":"GLOBALREADY","access":"write","object":null,"line":2,"column":1,"end_column":12,"target":target}]
        })).unwrap();
        let context = format!(
            "{}{globals}(* @procerion-end-source *)\n{}{source}\n(* @procerion-end-source *)",
            crate::build_diagnostics::marker("Globals", Some(2)),
            crate::build_diagnostics::marker("Main", None)
        );
        let model = Model::new(source, &context, 7, false, None, &report, false);
        let cursor = source.find("GlobalReady").unwrap() + 2;
        let preview = model.peek(source, cursor).unwrap();
        assert_eq!(preview.location, "Globals:2:5");
        assert_eq!(preview.datatype, "BOOL");
        assert_eq!(preview.documentation, "Enables the machine.");
        assert_eq!(
            preview
                .rows
                .iter()
                .find(|(_, _, marked)| *marked)
                .unwrap()
                .1,
            "    GlobalReady : BOOL; // Enables the machine."
        );
        assert!(model.preview_current(source, &preview));
        assert!(model.peek(&format!("{source} "), cursor).is_none());
        let newer = Model::new(source, &context, 8, false, None, &report, false);
        assert!(!newer.preview_current(source, &preview));
        let changed = context.replace("GlobalReady : BOOL;", "Other : BOOL;");
        let stale = Model::new(source, &changed, 7, false, None, &report, false);
        assert!(stale.peek(source, cursor).is_none());
        assert!(!stale.preview_current(source, &preview));
    }
    #[test]
    fn occurrence_preview_keeps_far_right_unicode_identifier_visible() {
        let line = format!("{}Måling := TRUE;{}", " ".repeat(400), "x".repeat(200));
        let preview = line_preview(&line, 401);
        assert!(preview.starts_with('…'));
        assert!(preview.ends_with('…'));
        assert!(preview.contains("Måling := TRUE;"));
        assert!(preview.chars().count() <= 162);
    }
    #[test]
    fn occurrence_access_uses_analyzed_assignment_targets_and_preserves_generic_uses() {
        let source = "PROGRAM P\nVAR Flag:BOOL; END_VAR\nFlag:=Flag; // Flag\nEND_PROGRAM";
        let target = serde_json::json!({"source":"P","object":null,"line":2,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":target}],
            "definitions":[{"name":"FLAG","access":"write","object":null,"line":3,"column":1,"end_column":5,"target":target},{"name":"FLAG","access":"use","object":null,"line":3,"column":7,"end_column":11,"target":target}]
        })).unwrap();
        let model = Model::new(source, "context", 1, false, None, &report, false);
        let declaration = source.find("Flag").unwrap();
        let write = source.find("Flag:=").unwrap();
        let read = write + 6;
        assert_eq!(
            model.access_at(source, declaration),
            Some(Access::Declaration)
        );
        assert_eq!(model.access_at(source, write + 2), Some(Access::Write));
        assert_eq!(model.access_at(source, read + 2), Some(Access::Use));
        assert_eq!(
            model.access_at(source, source.find("// Flag").unwrap() + 4),
            None
        );
        assert_eq!(model.access_at(&format!("{source} "), write), None);
        assert_eq!(model.occurrence_targets(source, write).len(), 3);
        let rows = model.occurrence_rows(source, write, false);
        assert_eq!(rows.len(), 3);
        assert_eq!((rows[0].line, rows[0].column), (2, 5));
        assert!(rows[1].current);
        assert_eq!(rows[1].preview, "Flag:=Flag; // Flag");
        let writes = model.occurrence_rows(source, read, true);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].start, write);
        assert_eq!(writes[0].access, Access::Write);
        assert!(!writes[0].current);
        assert!(model
            .occurrence_rows(&format!("{source} "), write, false)
            .is_empty());
        assert_eq!(model.next_occurrence(source, write, false), Some(read));
        let ctx = egui::Context::default();
        let mut text = source.to_owned();
        let output = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("write-occurrence-test");
                ui.memory_mut(|memory| memory.request_focus(id));
                let mut state = egui::text_edit::TextEditState::load(ui, id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(
                        egui::text::CCursor::new(write + 2),
                    )));
                state.store(ui, id);
                let output = egui::TextEdit::multiline(&mut text)
                    .id(id)
                    .code_editor()
                    .show(ui);
                model.paint_occurrences(ui, &output, &text);
            });
        });
        for (color, expected) in [
            (crate::theme::accent(), 1),
            (crate::theme::type_color(), 2),
        ] {
            let highlight = color.linear_multiply(0.55);
            assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == highlight)).count(), expected);
        }
        assert_eq!(text, source);
    }
    #[test]
    fn occurrence_highlights_follow_declaration_identity_and_ignore_comments_and_stale_text() {
        let source = "PROGRAM P\nVAR Flag:BOOL; END_VAR\nFlag:=TRUE; // Flag\nEND_PROGRAM\nPROGRAM Q\nVAR Flag:BOOL; END_VAR\nFlag:=FALSE;\nEND_PROGRAM";
        let p = serde_json::json!({"source":"Combined","object":null,"line":2,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let q = serde_json::json!({"source":"Combined","object":null,"line":6,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":p},{"name":"FLAG","kind":"variable","scope":"Q","datatype":"BOOL","location":q}],
            "definitions":[{"name":"FLAG","object":null,"line":3,"column":1,"end_column":5,"target":p},{"name":"FLAG","object":null,"line":7,"column":1,"end_column":5,"target":q}]
        })).unwrap();
        let model = Model::new(source, "context", 1, false, None, &report, false);
        let at = source.find("Flag:=TRUE").unwrap();
        let ranges: Vec<_> = model.occurrences(source, at + 2).cloned().collect();
        assert_eq!(ranges.len(), 2);
        let summary = model.occurrence_summary(source, at + 2).unwrap();
        assert_eq!(summary.name, "FLAG");
        assert_eq!(summary.datatype, "BOOL");
        assert_eq!((summary.current, summary.total), (2, 2));
        assert_eq!(model.occurrence_targets(source, at), ranges);
        assert!(model
            .occurrence_summary(&format!("{source} "), at)
            .is_none());
        assert_eq!(ranges[1], at..at + 4);
        assert_eq!(
            model.next_occurrence(source, ranges[0].start + 2, false),
            Some(at)
        );
        assert_eq!(
            model.next_occurrence(source, at + 2, false),
            Some(ranges[0].start)
        );
        assert_eq!(model.next_occurrence(source, ranges[0].end, true), Some(at));
        assert_eq!(
            model.next_occurrence(&format!("{source} "), at, false),
            None
        );
        assert!(ranges
            .iter()
            .all(|range| range.start < source.find("PROGRAM Q").unwrap()));
        assert_eq!(
            model
                .occurrences(source, source.find("Flag:=FALSE").unwrap() + 2)
                .count(),
            2
        );
        assert_eq!(
            model
                .occurrences(source, source.find("// Flag").unwrap() + 4)
                .count(),
            0
        );
        assert_eq!(model.occurrences(&format!("{source} "), at).count(), 0);
        let ctx = egui::Context::default();
        let mut text = source.to_owned();
        let output = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let id = ui.make_persistent_id("occurrence-test");
                ui.memory_mut(|memory| memory.request_focus(id));
                let mut state = egui::text_edit::TextEditState::load(ui, id).unwrap_or_default();
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(
                        egui::text::CCursor::new(at + 2),
                    )));
                state.store(ui, id);
                let output = egui::TextEdit::multiline(&mut text)
                    .id(id)
                    .code_editor()
                    .show(ui);
                model.paint_occurrences(ui, &output, &text);
            });
        });
        let highlight = crate::theme::type_color().linear_multiply(0.55);
        assert_eq!(output.shapes.iter().filter(|shape| matches!(&shape.shape, egui::Shape::Rect(rect) if rect.stroke.color == highlight)).count(), 2);
        assert_eq!(text, source);
    }
    #[test]
    fn hover_resolves_semantic_locations_and_rejects_comments_stale_text_and_other_objects() {
        let source = "// m\u{00e5}ling\r\nPROGRAM P\r\nVAR Flag:BOOL; END_VAR\r\nFlag:=TRUE;\r\n// Flag\r\nEND_PROGRAM";
        let declaration = serde_json::json!({"source":"P","object":1,"line":3,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let report: Report = serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":declaration}],
            "definitions":[{"name":"FLAG","object":1,"line":4,"column":1,"end_column":5,"target":declaration}]
        })).unwrap();
        let model = Model::new(source, "context", 7, false, Some(1), &report, false);
        let byte = source.find("Flag:=TRUE").unwrap();
        let cursor = source[..byte].chars().count();
        let symbol = model.at(source, cursor + 2).unwrap();
        assert_eq!(symbol.datatype, "BOOL");
        assert_eq!(symbol.location.line, 3);
        let comment = source.rfind("// Flag").unwrap();
        assert!(model
            .at(source, source[..comment].chars().count() + 4)
            .is_none());
        assert!(model.at(&format!("{source} "), cursor).is_none());
        assert!(model.matches(source, "context", 7, false));
        assert!(!model.matches(source, "context", 8, false));
        assert!(!model.matches(source, "new context", 7, false));
        let other = Model::new(source, "context", 7, false, Some(42), &report, false);
        assert!(other.at(source, cursor).is_none());
    }
    #[test]
    fn command_click_navigates_only_current_resolved_identifier_geometry() {
        let source = "PROGRAM Main\nVAR Flag:BOOL; END_VAR\nFlag:=TRUE;\n// Flag\nEND_PROGRAM";
        let declaration = serde_json::json!({"source":"Main","object":null,"line":2,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        let report:Report=serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,"symbols":[{"name":"FLAG","kind":"variable","scope":"MAIN","datatype":"BOOL","location":declaration}],"definitions":[{"name":"FLAG","object":null,"line":3,"column":1,"end_column":5,"target":declaration}]})).unwrap();
        let model = Model::new(source, "context", 1, false, None, &report, false);
        let cursor = source[..source.find("Flag:=TRUE").unwrap()].chars().count();
        let ctx = egui::Context::default();
        let render = |text: &str, events, modifiers| {
            let mut request = None;
            let mut position = egui::Pos2::ZERO;
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(900., 600.),
                    )),
                    events: procerion_ui::preview::held(modifiers, events),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut text = text.to_owned();
                        let id = ui.make_persistent_id("test-st");
                        let output = egui::TextEdit::multiline(&mut text)
                            .id(id)
                            .code_editor()
                            .show(ui);
                        position = output
                            .galley
                            .pos_from_cursor(egui::text::CCursor::new(cursor + 1))
                            .translate(output.galley_pos.to_vec2())
                            .center();
                        request = model.show(ui, &output, &text, id);
                    });
                },
            );
            (request, position)
        };
        let (_, position) = render(source, vec![], egui::Modifiers::NONE);
        for modifiers in [egui::Modifiers::NONE, egui::Modifiers::COMMAND] {
            render(source, vec![egui::Event::PointerMoved(position)], modifiers);
            render(
                source,
                vec![egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers,
                }],
                modifiers,
            );
            let (request, _) = render(
                source,
                vec![egui::Event::PointerButton {
                    pos: position,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers,
                }],
                modifiers,
            );
            assert_eq!(
                request,
                if modifiers.command {
                    Some(cursor)
                } else {
                    None
                }
            );
        }
        let stale = format!("{source} ");
        render(
            &stale,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::COMMAND,
            }],
            egui::Modifiers::COMMAND,
        );
        assert!(render(
            &stale,
            vec![egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::COMMAND
            }],
            egui::Modifiers::COMMAND
        )
        .0
        .is_none());
    }
    #[test]
    fn hover_documentation_follows_the_resolved_gvl_declaration() {
        let source = "PROGRAM Consumer\nShared := TRUE;\nEND_PROGRAM";
        let target = serde_json::json!({"source":"Signals","object":1,"line":3,"column":1,"message":"Declaration","code_line":"Shared : BOOL;"});
        let report:Report=serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,"symbols":[{"name":"SHARED","kind":"variable","scope":"GVL","datatype":"BOOL","location":target}],"definitions":[{"name":"SHARED","object":2,"line":2,"column":1,"end_column":7,"target":target}]})).unwrap();
        let context=format!("{}VAR_GLOBAL\n// Enables the pump.\nShared : BOOL;\nEND_VAR\n(* @procerion-end-source *)\n{}{}",crate::build_diagnostics::marker("Signals",Some(1)),crate::build_diagnostics::marker("Consumer",Some(2)),source);
        let model = Model::new(source, &context, 1, false, Some(2), &report, false);
        let item = model
            .items
            .iter()
            .find(|item| item.symbol.name == "SHARED")
            .unwrap();
        let details = item.details.as_ref().unwrap();
        assert_eq!(details.documentation, "Enables the pump.");
        assert_eq!(details.declaration, "Shared : BOOL;");
        assert!(!model.matches(
            source,
            &context.replace("Enables the pump.", "Changed comment."),
            1,
            false
        ));
    }
}

#[cfg(test)]
mod enum_hover_tests {
    use super::*;
    #[test]
    fn enum_hover_and_peek_link_to_project_type_and_reject_stale_source() {
        let target = serde_json::json!({"source":"Modes","object":3,"line":1,"column":23,"message":"Enum declaration","code_line":"TYPE Mode:(Stopped:=0,Manual:=10,Automatic:=20); END_TYPE"});
        let report:Report=serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"MANUAL","kind":"enumValue","scope":"GLOBAL","datatype":"MODE","signature":"Manual:=10 · declared enum value · MODE","location":target}],
            "definitions":[{"name":"MANUAL","access":"use","object":null,"line":3,"column":1,"end_column":7,"target":target}]})).unwrap();
        let source = "PROGRAM Main\nCASE state OF\nManual: state:=Stopped;\nEND_CASE;\nEND_PROGRAM";
        let declaration = "TYPE Mode:(Stopped:=0,Manual:=10,Automatic:=20); END_TYPE";
        let context = format!(
            "{}{declaration}\n(* @procerion-end-source *)\n{}{source}\n(* @procerion-end-source *)",
            crate::build_diagnostics::marker("Modes", Some(3)),
            crate::build_diagnostics::marker("Main", None)
        );
        let model = Model::new(source, &context, 1, false, None, &report, false);
        let cursor = source.find("Manual").unwrap() + 2;
        let symbol = model.at(source, cursor).unwrap();
        assert_eq!(symbol.datatype, "MODE");
        assert_eq!(symbol.location.object, Some(3));
        assert_eq!(report.definition(None, 3, 2).unwrap().column, 23);
        let preview = model.peek(source, cursor).unwrap();
        assert_eq!(preview.name, "MANUAL");
        assert_eq!(preview.signature, "Manual:=10 · declared enum value · MODE");
        assert!(model.at(&format!("{source} "), cursor).is_none());
        let declaration = "TYPE Mode:(Stopped:=0,Manual:=10,Automatic:=20); END_TYPE";
        let model = Model::new(declaration, "", 1, false, Some(3), &report, false);
        assert_eq!(model.at(declaration, 24).unwrap().name, "MANUAL");
    }
}

#[cfg(test)]
mod indexed_hover_tests {
    use super::*;
    #[test]
    fn indexed_field_hover_and_preview_resolve_the_original_project_field() {
        let source = "PROGRAM Main\nSensors[0].Enabled:=TRUE;\nEND_PROGRAM";
        let types = "TYPE Data:STRUCT\n    Enabled:BOOL;\nEND_STRUCT END_TYPE";
        let target = serde_json::json!({"source":"Types","object":0,"line":2,"column":5,"message":"Field declaration","code_line":"    Enabled:BOOL;"});
        let report:Report=serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT","location":target}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":"TYPE Data:STRUCT"}}],
            "definitions":[{"name":"Enabled","kind":"member","access":"write","object":null,"line":2,"column":12,"end_column":19,"target":target}]})).unwrap();
        let context = format!(
            "{}{types}\n(* @procerion-end-source *)\n{}{source}\n(* @procerion-end-source *)",
            crate::build_diagnostics::marker("Types", Some(0)),
            crate::build_diagnostics::marker("Main", None)
        );
        let model = Model::new(source, &context, 1, false, None, &report, false);
        let cursor = source.find("Enabled").unwrap() + 2;
        let symbol = model.at(source, cursor).unwrap();
        assert_eq!(symbol.datatype, "BOOL");
        assert_eq!(symbol.member_location.as_ref().unwrap().object, Some(0));
        assert_eq!(report.definition(None, 2, 13).unwrap().column, 5);
        assert_eq!(model.peek(source, cursor).unwrap().location, "Types:2:5");
        assert!(model.peek(&format!("{source} "), cursor).is_none());
    }
}
