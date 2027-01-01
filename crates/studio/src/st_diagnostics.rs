//! Cached local structure hints, separate from compiler diagnostics.
use eframe::egui;
use st_language::{
    structure::{self, IssueKind},
    Dialect,
};
use std::ops::Range;
#[derive(Default)]
pub struct Diagnostics {
    cache: Option<(String, Dialect, Vec<structure::Issue>)>,
}
impl Diagnostics {
    fn refresh(&mut self, source: &str, dialect: Dialect) {
        if self
            .cache
            .as_ref()
            .is_none_or(|(text, profile, _)| text != source || *profile != dialect)
        {
            self.cache = Some((source.into(), dialect, structure::check(source, dialect)));
        }
    }
    fn destination(
        issues: &[structure::Issue],
        cursor: usize,
        previous: bool,
    ) -> Option<Range<usize>> {
        let issue = if previous {
            issues
                .iter()
                .rev()
                .find(|issue| issue.range.start < cursor)
                .or_else(|| issues.last())
        } else {
            issues
                .iter()
                .find(|issue| issue.range.start > cursor)
                .or_else(|| issues.first())
        };
        issue.map(|issue| issue.range.clone())
    }
    pub fn navigate(
        &mut self,
        source: &str,
        dialect: Dialect,
        cursor: usize,
        previous: bool,
    ) -> Option<Range<usize>> {
        self.refresh(source, dialect);
        Self::destination(&self.cache.as_ref().unwrap().2, cursor, previous)
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        source: &str,
        dialect: Dialect,
        cursor: usize,
    ) -> Option<Range<usize>> {
        self.refresh(source, dialect);
        let issues = &self.cache.as_ref().unwrap().2;
        let mut chosen = None;
        procerion_ui::menu::button(
            ui,
            format!("{} ({})", crate::i18n::tr("ST-kontroll"), issues.len()),
            |ui| {
                crate::theme::note(
                    ui,
                    crate::i18n::tr(
                        "Foreløpig lokal ST-kontroll; compileren utfører full kontroll",
                    ),
                );
                for (previous, label, shortcut) in [
                    (false, "Neste strukturfunn", "F8"),
                    (true, "Forrige strukturfunn", "Shift+F8"),
                ] {
                    if ui
                        .add_enabled(
                            !issues.is_empty(),
                            egui::Button::new(crate::i18n::tr(label)).shortcut_text(shortcut),
                        )
                        .clicked()
                    {
                        chosen = Self::destination(issues, cursor, previous);
                        procerion_ui::menu::close(ui);
                    }
                }
                ui.separator();
                if issues.is_empty() {
                    ui.label(crate::i18n::tr(
                        "Ingen strukturfunn; syntaks og typer er ikke kontrollert",
                    ));
                }
                egui::ScrollArea::vertical()
                    .max_height(300.)
                    .show(ui, |ui| {
                        for issue in issues {
                            let message = match issue.kind {
                                IssueKind::Declaration(message) => crate::i18n::tr(message).into(),
                                IssueKind::MissingEnd(end) => {
                                    format!("{} {end}", crate::i18n::tr("Mangler"))
                                }
                                IssueKind::UnexpectedEnd(end) => {
                                    format!("{} {end}", crate::i18n::tr("Uventet avslutning"))
                                }
                                IssueKind::UnclosedComment => {
                                    crate::i18n::tr("Uavsluttet kommentar").into()
                                }
                                IssueKind::UnclosedString => {
                                    crate::i18n::tr("Uavsluttet streng").into()
                                }
                                IssueKind::NotOnInteger {
                                    ref name,
                                    ref datatype,
                                } => crate::build_diagnostics::not_on_integer(name, datatype),
                                IssueKind::OctalLiteral { ref text, ref hex } => {
                                    crate::build_diagnostics::octal_literal(text, hex.as_deref())
                                }
                            };
                            if ui
                                .selectable_label(false, format!("{}: {message}", issue.line))
                                .clicked()
                            {
                                chosen = Some(issue.range.clone());
                                procerion_ui::menu::close(ui);
                            }
                        }
                    });
                if issues.len() == 200 {
                    crate::theme::note(ui, crate::i18n::tr("Viser inntil 200 strukturfunn"));
                }
            },
        );
        chosen
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn navigation_wraps_and_refreshes_after_source_changes() {
        let mut diagnostics = Diagnostics::default();
        let source = "// æ\nPROGRAM P\nIF TRUE THEN\n";
        let program = source[..source.find("PROGRAM").unwrap()].chars().count();
        let conditional = source[..source.find("IF").unwrap()].chars().count();
        assert_eq!(
            diagnostics
                .navigate(source, Dialect::Portable, program, false)
                .unwrap()
                .start,
            conditional
        );
        assert_eq!(
            diagnostics
                .navigate(source, Dialect::Portable, conditional, false)
                .unwrap()
                .start,
            program
        );
        assert_eq!(
            diagnostics
                .navigate(source, Dialect::Portable, program, true)
                .unwrap()
                .start,
            conditional
        );
        assert!(diagnostics
            .navigate("PROGRAM P END_PROGRAM", Dialect::Portable, 0, false)
            .is_none());
    }
}
