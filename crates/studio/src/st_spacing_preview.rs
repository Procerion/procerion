//! Review line-preserving editor changes against the exact source snapshot.
use eframe::egui;
pub enum Decision {
    Apply,
    Cancel,
    Reveal(std::ops::Range<usize>),
}
#[derive(Clone, Copy)]
enum Kind {
    AssignmentSpacing,
    Reindent,
    Replacement(usize),
}
pub struct Preview {
    pub source: String,
    pub edit: crate::st_spacing::Edit,
    rows: Vec<(usize, String, String)>,
    total: usize,
    selection_only: bool,
    changed_lines: Vec<usize>,
    selected: usize,
    page: usize,
    reveal: bool,
    included: Vec<bool>,
    original_selection: std::ops::Range<usize>,
    kind: Kind,
}
fn excerpt(text: &str) -> String {
    let mut result = text
        .trim_end_matches('\r')
        .chars()
        .take(800)
        .collect::<String>();
    if text.chars().count() > 800 {
        result.push('…');
    }
    result
}
impl Preview {
    pub fn new(
        source: &str,
        edit: crate::st_spacing::Edit,
        selection_only: bool,
        original_selection: std::ops::Range<usize>,
    ) -> Self {
        let mut rows = Vec::new();
        let mut total = 0;
        let mut changed_lines = Vec::new();
        for (index, (before, after)) in source.split('\n').zip(edit.text.split('\n')).enumerate() {
            if before != after {
                total += 1;
                changed_lines.push(index + 1);
                if rows.len() < 200 {
                    rows.push((index + 1, excerpt(before), excerpt(after)));
                }
            }
        }
        Self {
            source: source.into(),
            edit,
            rows,
            total,
            selection_only,
            changed_lines,
            selected: 0,
            page: 0,
            reveal: true,
            included: vec![true; total],
            original_selection,
            kind: Kind::AssignmentSpacing,
        }
    }
    pub fn reindent(
        source: &str,
        edit: crate::st_spacing::Edit,
        selection_only: bool,
        original_selection: std::ops::Range<usize>,
    ) -> Self {
        let mut preview = Self::new(source, edit, selection_only, original_selection);
        preview.kind = Kind::Reindent;
        preview
    }
    pub fn replacement(
        source: &str,
        edit: crate::st_spacing::Edit,
        original_selection: std::ops::Range<usize>,
        count: usize,
    ) -> Result<Self, &'static str> {
        if edit.text.len() > 1_000_000 {
            return Err("Replacement exceeds the 1 MB editor limit.");
        }
        if count == 0 || source.split('\n').count() != edit.text.split('\n').count() {
            return Err("Replacement preview requires line-preserving changes.");
        }
        let mut preview = Self::new(source, edit, false, original_selection);
        preview.kind = Kind::Replacement(count);
        Ok(preview)
    }
    pub fn is_replacement(&self) -> bool {
        matches!(self.kind, Kind::Replacement(_))
    }
    pub fn requires_analysis(&self) -> bool {
        matches!(self.kind, Kind::AssignmentSpacing)
    }
    fn select(&mut self, index: usize) {
        if self.total == 0 {
            return;
        }
        self.selected = index.min(self.total - 1);
        let page = self.selected / 200;
        if page != self.page {
            self.page = page;
            self.rows = self
                .source
                .split('\n')
                .zip(self.edit.text.split('\n'))
                .enumerate()
                .filter(|(index, _)| self.changed_lines.binary_search(&(index + 1)).is_ok())
                .skip(page * 200)
                .take(200)
                .map(|(index, (before, after))| (index + 1, excerpt(before), excerpt(after)))
                .collect();
        }
        self.reveal = true;
    }
    fn advance(&mut self, previous: bool) {
        if self.total > 0 {
            self.select(if previous {
                (self.selected + self.total - 1) % self.total
            } else {
                (self.selected + 1) % self.total
            });
        }
    }
    fn source_range(&self) -> Option<std::ops::Range<usize>> {
        let line = *self.changed_lines.get(self.selected)?;
        let start = self
            .source
            .split_inclusive('\n')
            .take(line - 1)
            .map(|text| text.chars().count())
            .sum::<usize>();
        let length = self
            .source
            .split('\n')
            .nth(line - 1)?
            .trim_end_matches('\r')
            .chars()
            .count();
        Some(start..start + length)
    }
    fn included_count(&self) -> usize {
        self.included.iter().filter(|included| **included).count()
    }
    pub fn reviewed_edit(
        &self,
        dialect: st_language::Dialect,
    ) -> Result<crate::st_spacing::Edit, &'static str> {
        let lines: std::collections::BTreeSet<_> = self
            .changed_lines
            .iter()
            .zip(&self.included)
            .filter_map(|(line, included)| included.then_some(*line))
            .collect();
        if self.is_replacement() && self.included_count() == self.total {
            return Ok(crate::st_spacing::Edit {
                text: self.edit.text.clone(),
                selection: self.edit.selection.clone(),
            });
        }
        if matches!(self.kind, Kind::Reindent | Kind::Replacement(_)) {
            let before = self.source.split_inclusive('\n').collect::<Vec<_>>();
            let after = self.edit.text.split_inclusive('\n').collect::<Vec<_>>();
            if before.len() != after.len() {
                return Err("Reviewed edit changed the line structure.");
            }
            let text = before
                .iter()
                .zip(after)
                .enumerate()
                .map(|(index, (before, after))| {
                    if lines.contains(&(index + 1)) {
                        after
                    } else {
                        *before
                    }
                })
                .collect::<String>();
            if text.len() > 1_000_000 {
                return Err("Reviewed source exceeds the 1 MB editor limit.");
            }
            let selection =
                crate::st_reindent::cursor(&self.source, &text, self.original_selection.start)
                    ..crate::st_reindent::cursor(&self.source, &text, self.original_selection.end);
            return Ok(crate::st_spacing::Edit { text, selection });
        }
        crate::st_spacing::normalize_chosen_lines(
            &self.source,
            self.original_selection.clone(),
            dialect,
            &lines,
        )
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        id: egui::Id,
        current: bool,
        dialect: st_language::Dialect,
    ) -> Option<Decision> {
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            return Some(Decision::Cancel);
        }
        let apply =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let open_source =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)) {
            self.advance(true);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)) {
            self.advance(false);
        }
        if current
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            if let Some(included) = self.included.get_mut(self.selected) {
                *included = !*included;
            }
        }
        let mut decision =
            (apply && current && self.included_count() > 0).then_some(Decision::Apply);
        if !apply && open_source && current {
            decision = self.source_range().map(Decision::Reveal);
        }
        let reveal = std::mem::take(&mut self.reveal);
        let mut clicked = None;
        let response = egui::Modal::new(id.with("spacing-preview")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 60.).clamp(220., 850.));
            ui.heading(match self.kind { Kind::AssignmentSpacing => crate::i18n::tr("Preview Assignment Spacing"), Kind::Reindent => "Preview Reindentation", Kind::Replacement(_) => "Preview Replace All" });
            ui.weak(if self.selection_only { crate::i18n::tr("Scope: complete selected lines") } else { "Scope: entire document" });
            if let Kind::Replacement(count)=self.kind {ui.weak(crate::i18n::format("{} proposed replacements before line selection. Included lines apply all their proposed replacements.", &[&count.to_string()]));}
            if !current { ui.label(crate::i18n::tr("Source or analysis changed. Close and generate a new preview.")); }
            else {
                ui.label(crate::i18n::format("{} of {} changed lines selected", &[&(self.included_count()).to_string(), &self.total.to_string()]));
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Select All")).clicked() { self.included.fill(true); }
                    if ui.button(crate::i18n::tr("Select None")).clicked() { self.included.fill(false); }
                });
                if self.total == 0 { ui.weak(crate::i18n::tr("No changes are needed.")); }
                ui.horizontal(|ui| {
                    if ui.add_enabled(self.total > 1, egui::Button::new(crate::i18n::tr("Previous"))).clicked() { self.advance(true); }
                    if ui.add_enabled(self.total > 1, egui::Button::new(crate::i18n::tr("Next"))).clicked() { self.advance(false); }
                    if self.total > 0 { ui.label(crate::i18n::format("Change {} / {}", &[&(self.selected + 1).to_string(), &self.total.to_string()])); }
                });
                if self.total > 200 { ui.weak(crate::i18n::format("Showing changes {}–{} of {}. Navigation loads further changes.", &[&(self.page * 200 + 1).to_string(), &((self.page * 200 + self.rows.len()).min(self.total)).to_string(), &self.total.to_string()])); }
                ui.weak(crate::i18n::tr("↑ / ↓ navigate · Space includes/excludes · Enter opens source"));
                egui::ScrollArea::both().max_height((ctx.content_rect().height() * 0.55).min(480.)).show(ui, |ui| {
                    for (offset, (line, before, after)) in self.rows.iter().enumerate() {
                        let index = self.page * 200 + offset;
                        let group = ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.checkbox(&mut self.included[index], crate::i18n::tr("Include"));
                            if ui.selectable_label(index == self.selected, crate::i18n::format("Line {}", &[&line.to_string()])).clicked() { clicked = Some(index); }
                        });
                        for (marker, text, color) in [("−", before, egui::Color32::from_rgb(230,100,100)), ("+", after, egui::Color32::from_rgb(100,210,140))] {
                            egui::Frame::NONE.fill(color.linear_multiply(0.08)).show(ui, |ui| {
                                ui.horizontal(|ui| { ui.colored_label(color, marker); ui.label(crate::editor::highlight(text, dialect, ui.visuals().dark_mode)); });
                            });
                        }
                        ui.separator();
                        });
                        if reveal && index == self.selected { ui.scroll_to_rect(group.response.rect, Some(egui::Align::Center)); }
                    }
                });
            }
            if let Some(index) = clicked { self.select(index); }
            crate::page::dialog_buttons(ui, |ui| {
                if ui.add_enabled(current && self.included_count() > 0, egui::Button::new(egui::RichText::new(crate::i18n::format("Apply {} lines", &[&(self.included_count()).to_string()])).color(crate::theme::on_accent())).fill(crate::theme::accent()).shortcut_text(if cfg!(target_os = "macos") { "⌘Enter" } else { "Ctrl+Enter" })).clicked() { decision = Some(Decision::Apply); }
                if ui.add_enabled(current && self.total > 0, egui::Button::new(crate::i18n::tr("Open Source")).shortcut_text("Enter")).on_hover_text(crate::i18n::tr("Close the preview and select the original source line. No changes are applied.")).clicked() { decision = self.source_range().map(Decision::Reveal); }
                if ui.button(crate::i18n::tr("Cancel")).clicked() { decision = Some(Decision::Cancel); }
            });
        });
        if response.should_close() {
            decision = Some(Decision::Cancel);
        }
        decision
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_review_applies_only_included_changed_lines_without_analysis() {
        let source = "Pump := Pump;\nPump := Pump;";
        let edit = crate::st_spacing::Edit {
            text: "Counter := Counter;\nCounter := Counter;".into(),
            selection: 0..7,
        };
        let mut preview = Preview::replacement(source, edit, 0..4, 4).unwrap();
        assert!(preview.is_replacement());
        assert!(!preview.requires_analysis());
        assert_eq!(
            preview
                .reviewed_edit(st_language::Dialect::Portable)
                .unwrap()
                .selection,
            0..7
        );
        preview.included[0] = false;
        assert_eq!(
            preview
                .reviewed_edit(st_language::Dialect::Portable)
                .unwrap()
                .text,
            "Pump := Pump;\nCounter := Counter;"
        );
        assert!(Preview::replacement(
            "Pump",
            crate::st_spacing::Edit {
                text: "Counter\n".into(),
                selection: 0..0
            },
            0..4,
            1
        )
        .is_err());
    }
    #[test]
    fn reindent_review_can_apply_one_checked_line_without_compiler_analysis() {
        let source = "PROGRAM P\r\nVAR\r\nMåling:INT;\r\nEND_VAR\r\nIF TRUE THEN\r\nMåling:=1;\r\nEND_IF;\r\nEND_PROGRAM";
        let text = crate::st_reindent::edit(source, st_language::Dialect::Portable).unwrap();
        let edit = crate::st_spacing::Edit {
            text,
            selection: 0..0,
        };
        let mut preview = Preview::reindent(source, edit, false, 0..source.chars().count());
        assert!(!preview.requires_analysis());
        assert!(preview.total > 1);
        preview.included.fill(false);
        preview.included[0] = true;
        let edit = preview
            .reviewed_edit(st_language::Dialect::Portable)
            .unwrap();
        assert_eq!(
            source
                .lines()
                .zip(edit.text.lines())
                .filter(|(before, after)| before != after)
                .count(),
            1
        );
        assert_eq!(edit.selection, 0..edit.text.chars().count());
        assert_eq!(
            edit.text.matches("\r\n").count(),
            source.matches("\r\n").count()
        );
    }
    #[test]
    fn review_applies_only_checked_lines_and_retains_choices_between_pages() {
        let source = (0..250)
            .map(|n| format!("Måling{n}:=1;\r\n"))
            .collect::<String>();
        let edit =
            crate::st_spacing::normalize(&source, 0..0, st_language::Dialect::Portable).unwrap();
        let mut preview = Preview::new(&source, edit, false, 0..0);
        preview.included.fill(false);
        preview.included[249] = true;
        preview.select(249);
        preview.select(0);
        assert_eq!(preview.included_count(), 1);
        let reviewed = preview
            .reviewed_edit(st_language::Dialect::Portable)
            .unwrap();
        assert!(reviewed.text.starts_with("Måling0:=1;\r\n"));
        assert!(reviewed.text.ends_with("Måling249 := 1;\r\n"));
        assert_eq!(reviewed.text.matches(" := ").count(), 1);
    }
    #[test]
    fn change_navigation_pages_beyond_two_hundred_and_maps_original_unicode_lines() {
        let source = (0..250)
            .map(|n| format!("Måling{n}:=1;\r\n"))
            .collect::<String>();
        let edit =
            crate::st_spacing::normalize(&source, 0..0, st_language::Dialect::Portable).unwrap();
        let mut preview = Preview::new(&source, edit, false, 0..0);
        preview.select(249);
        assert_eq!(preview.page, 1);
        assert_eq!(preview.rows.len(), 50);
        let range = preview.source_range().unwrap();
        assert_eq!(
            source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Måling249:=1;"
        );
        preview.advance(false);
        assert_eq!(preview.selected, 0);
        assert_eq!(preview.page, 0);
        preview.advance(true);
        assert_eq!(preview.selected, 249);
        assert_eq!(preview.source, source);
    }
    #[test]
    fn preview_lists_only_changed_lines_and_bounds_rendered_results() {
        let source = (0..250)
            .map(|n| format!("Måling{n}:=1;\r\n"))
            .collect::<String>();
        let edit =
            crate::st_spacing::normalize(&source, 0..0, st_language::Dialect::Portable).unwrap();
        let preview = Preview::new(&source, edit, false, 0..0);
        assert_eq!(preview.total, 250);
        assert_eq!(preview.rows.len(), 200);
        assert_eq!(preview.rows[0].1, "Måling0:=1;");
        assert_eq!(preview.rows[0].2, "Måling0 := 1;");
        assert_eq!(preview.source, source);
    }
}
