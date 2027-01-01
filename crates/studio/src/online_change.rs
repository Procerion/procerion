//! Online change: what an upload to a running program does with the values. The Procerion
//! runtime (v0.87.0, `capabilities.keep_values`) carries every value over whose path and type
//! are the same in both builds; the rest starts from its initial value. Before the upload Studio
//! shows that from the running build and the new one, and the user chooses.

use std::collections::BTreeMap;

use plc_studio::watch_data::Variable;

/// What the new build does with the values of the running one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    /// Same path and type: the value is kept.
    pub kept: usize,
    /// Only in the new build: starts from its initial value.
    pub new: Vec<String>,
    /// Same path, other type: starts from its initial value.
    pub changed: Vec<(String, String, String)>,
    /// Only in the running build: its value is gone.
    pub removed: Vec<String>,
}

/// The variables are compared as the runtime does: by path without regard to case, and by type.
pub fn preview(running: &[Variable], new: &[Variable]) -> Preview {
    let old: BTreeMap<String, &Variable> =
        running.iter().map(|v| (v.path.to_uppercase(), v)).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut result = Preview::default();
    for variable in new {
        let key = variable.path.to_uppercase();
        seen.insert(key.clone());
        match old.get(&key) {
            Some(before) if before.kind.eq_ignore_ascii_case(&variable.kind) => result.kept += 1,
            Some(before) => result.changed.push((
                variable.path.clone(),
                before.kind.clone(),
                variable.kind.clone(),
            )),
            None => result.new.push(variable.path.clone()),
        }
    }
    result.removed = running
        .iter()
        .filter(|v| !seen.contains(&v.path.to_uppercase()))
        .map(|v| v.path.clone())
        .collect();
    result
}

/// The upload the user is asked about.
pub struct Pending {
    pub artifact: crate::build::Artifact,
    /// None when Studio does not know which build runs (it was uploaded from elsewhere).
    pub preview: Option<Preview>,
}

/// The user's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Keep,
    Reset,
    Cancel,
}

const LISTED: usize = 12;

fn list(ui: &mut egui::Ui, title: &str, rows: &[String]) {
    if rows.is_empty() {
        return;
    }
    ui.collapsing(format!("{title} ({})", rows.len()), |ui| {
        for row in rows.iter().take(LISTED) {
            ui.monospace(row);
        }
        if rows.len() > LISTED {
            ui.weak(crate::i18n::format(
                "… og {} til",
                &[&(rows.len() - LISTED).to_string()],
            ));
        }
    });
}

/// Draws the question; gives the answer when one of the buttons is pressed.
pub fn window(ctx: &egui::Context, pending: &Pending) -> Option<Choice> {
    let mut choice = None;
    let modal = egui::Modal::new(egui::Id::unique("online-change")).show(ctx, |ui| {
        ui.set_max_width(520.0);
        ui.heading(crate::i18n::tr("Last opp til et program som kjører"));
        ui.label(crate::i18n::tr(
            "Runtimen kan beholde verdiene til variablene som har samme navn og type i det nye programmet (Online Change). Tidtakere og tellere fortsetter der de var.",
        ));
        ui.add_space(6.0);
        match &pending.preview {
            Some(preview) => {
                ui.label(crate::i18n::format(
                    "{} variabler beholder verdien.",
                    &[&preview.kept.to_string()],
                ));
                list(ui, crate::i18n::tr("Nye variabler, starter med startverdien"), &preview.new);
                let changed: Vec<String> = preview
                    .changed
                    .iter()
                    .map(|(path, before, after)| format!("{path}: {before} → {after}"))
                    .collect();
                list(ui, crate::i18n::tr("Ny type, starter med startverdien"), &changed);
                list(ui, crate::i18n::tr("Fjernet, verdien forsvinner"), &preview.removed);
            }
            None => {
                ui.colored_label(
                    crate::theme::warning(),
                    crate::i18n::tr(
                        "Studio vet ikke hvilket bygg som kjører nå, så det kan ikke vise hvilke verdier som beholdes.",
                    ),
                );
            }
        }
        ui.add_space(8.0);
        crate::page::dialog_buttons(ui, |ui| {
            if crate::page::primary(ui, true, crate::i18n::tr("Behold verdiene"))
                .on_hover_text(crate::i18n::tr("Variabler med samme navn og type beholder verdien."))
                .clicked()
            {
                choice = Some(Choice::Keep);
            }
            if ui
                .button(crate::i18n::tr("Start med startverdiene"))
                .on_hover_text(crate::i18n::tr("Bare RETAIN- og PERSISTENT-variabler beholder verdien."))
                .clicked()
            {
                choice = Some(Choice::Reset);
            }
            if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                choice = Some(Choice::Cancel);
            }
        });
    });
    if choice.is_none() && modal.should_close() {
        choice = Some(Choice::Cancel);
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variable(path: &str, kind: &str) -> Variable {
        Variable {
            array: 0,
            element: 0,
            path: path.into(),
            kind: kind.into(),
            size: 0,
            address: None,
        }
    }

    #[test]
    fn the_preview_sorts_the_variables_as_the_runtime_carries_them() {
        let running = [
            variable("MAININSTANCE.COUNT", "DINT"),
            variable("MAININSTANCE.TIMER.ET", "TIME"),
            variable("MAININSTANCE.LEVEL", "INT"),
            variable("MAININSTANCE.OLD", "BOOL"),
        ];
        let new = [
            variable("MainInstance.Count", "DINT"),
            variable("MAININSTANCE.TIMER.ET", "TIME"),
            variable("MAININSTANCE.LEVEL", "REAL"),
            variable("MAININSTANCE.EXTRA", "BOOL"),
        ];
        let preview = preview(&running, &new);
        assert_eq!(preview.kept, 2);
        assert_eq!(preview.new, ["MAININSTANCE.EXTRA"]);
        assert_eq!(
            preview.changed,
            [(
                "MAININSTANCE.LEVEL".to_string(),
                "INT".to_string(),
                "REAL".to_string()
            )]
        );
        assert_eq!(preview.removed, ["MAININSTANCE.OLD"]);
    }
}
