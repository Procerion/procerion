//! The variables the runtime keeps over a restart, a download and an update (RETAIN and
//! PERSISTENT), listed in a global variable list that keeps its values. CODESYS adds the
//! instance paths of such variables to its persistent list ("Add all instance paths"); the
//! Procerion runtime keeps them wherever they are declared, so the list shows them instead.

use crate::build::Artifact;
use eframe::egui;

/// Whether a global variable list keeps its values: `VAR_GLOBAL` with `RETAIN` or `PERSISTENT`.
pub fn keeps_values(source: &str) -> bool {
    let words: Vec<String> = st_language::lex(source, st_language::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                st_language::Kind::Whitespace | st_language::Kind::Comment
            )
        })
        .map(|t| source[t.bytes].to_ascii_uppercase())
        .collect();
    words.iter().enumerate().any(|(i, word)| {
        word == "VAR_GLOBAL"
            && words[i + 1..]
                .iter()
                .take(3)
                .take_while(|w| {
                    matches!(
                        w.as_str(),
                        "RETAIN" | "PERSISTENT" | "CONSTANT" | "NON_RETAIN"
                    )
                })
                .any(|w| w == "RETAIN" || w == "PERSISTENT")
    })
}

/// One kept variable of a build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub path: String,
    /// The type from the build's variables; empty when the path is not among them.
    pub kind: String,
}

/// The kept variables of a build, sorted by path; `None` when the compiler did not say.
pub fn rows(artifact: &Artifact) -> Option<Vec<Row>> {
    let retained = artifact.retained.as_ref()?;
    let mut rows: Vec<Row> = retained
        .iter()
        .map(|path| Row {
            path: path.clone(),
            kind: artifact
                .variables
                .iter()
                .find(|v| v.path.eq_ignore_ascii_case(path))
                .map(|v| v.kind.clone())
                .unwrap_or_default(),
        })
        .collect();
    rows.sort_by(|a, b| a.path.cmp(&b.path));
    rows.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
    Some(rows)
}

/// The rows matching a search: every word in the path or the type.
pub fn matching<'a>(rows: &'a [Row], search: &str) -> Vec<&'a Row> {
    let words: Vec<String> = search
        .split_whitespace()
        .map(str::to_ascii_uppercase)
        .collect();
    rows.iter()
        .filter(|row| {
            let text = format!("{} {}", row.path, row.kind).to_ascii_uppercase();
            words.iter().all(|w| text.contains(w.as_str()))
        })
        .collect()
}

/// The list as tab-separated text, with a heading.
pub fn tsv(rows: &[&Row]) -> String {
    let mut text = String::from("Path\tType\n");
    for row in rows {
        text.push_str(&format!("{}\t{}\n", row.path, row.kind));
    }
    text
}

/// The panel above the editor of a global variable list that keeps its values. `stale` says
/// the build is not of the current program.
pub fn show(ui: &mut egui::Ui, artifact: Option<&Artifact>, stale: bool) {
    let rows = artifact.and_then(rows);
    let title = match &rows {
        Some(rows) => crate::i18n::format(
            "Beholdt av runtimen: {} variabler",
            &[&rows.len().to_string()],
        ),
        None => crate::i18n::tr("Beholdt av runtimen").to_owned(),
    };
    egui::CollapsingHeader::new(title)
        .id_salt("retained-variables")
        .default_open(false)
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(crate::i18n::tr(
                    "Procerion-runtimen beholder RETAIN- og PERSISTENT-variabler overalt i programmet, også i funksjonsblokkinstanser, uten at instansstiene står i denne listen. Her er alle variablene det siste bygget beholder.",
                ))
                .small()
                .color(crate::theme::muted()),
            );
            if artifact.is_none() {
                ui.label(crate::i18n::tr("Bygg programmet for å se hvilke variabler som beholdes."));
                return;
            }
            let Some(rows) = rows else {
                ui.label(crate::i18n::tr(
                    "Kompilatoren sier ikke hvilke variabler som beholdes (OpenPLC, eller Procerion-adapteren før 0.9.36).",
                ));
                return;
            };
            if stale {
                ui.colored_label(
                    crate::theme::warning(),
                    crate::i18n::tr("Listen er fra forrige bygg; programmet er endret siden."),
                );
            }
            if rows.is_empty() {
                ui.label(crate::i18n::tr("Bygget beholder ingen variabler."));
                return;
            }
            let id = egui::Id::unique("retained-variables-search");
            let mut search: String = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let shown = ui
                .horizontal(|ui| {
                    ui.add(
                        crate::theme::field(&mut search)
                            .hint_text(crate::theme::hint(crate::i18n::tr("Søk")))
                            .desired_width(232.),
                    );
                    let shown = matching(&rows, &search);
                    if ui
                        .button(crate::i18n::tr("Kopier listen"))
                        .on_hover_text(crate::i18n::tr("Sti og type, adskilt med tabulator"))
                        .clicked()
                    {
                        ui.ctx().copy_text(tsv(&shown));
                    }
                    ui.label(
                        egui::RichText::new(crate::i18n::format("{} av {}", &[&shown.len().to_string(), &rows.len().to_string()]))
                            .small()
                            .color(crate::theme::muted()),
                    );
                    shown
                })
                .inner;
            ui.data_mut(|d| d.insert_temp(id, search));
            let height = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
            egui::ScrollArea::vertical()
                .id_salt("retained-variables-rows")
                .max_height(220.)
                .auto_shrink([false, true])
                .show_rows(ui, height, shown.len(), |ui, range| {
                    for row in &shown[range] {
                        ui.horizontal(|ui| {
                            ui.monospace(&row.path);
                            ui.label(egui::RichText::new(&row.kind).color(crate::theme::muted()));
                        });
                    }
                });
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(retained: Option<Vec<&str>>) -> Artifact {
        let variable = |path: &str, kind: &str| crate::build::Variable {
            address: None,
            array: 0,
            element: 0,
            path: path.into(),
            kind: kind.into(),
            size: 4,
        };
        Artifact {
            runtime_io: None,
            task: Default::default(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: "build".into(),
            variables: vec![
                variable("MAININSTANCE.PUMP.HOURS", "DINT"),
                variable("CONFIG0.COUNTER", "DINT"),
                variable("MAININSTANCE.X", "BOOL"),
            ],
            log: String::new(),
            target: None,
            retained: retained.map(|r| r.into_iter().map(String::from).collect()),
            services: Vec::new(),
        }
    }

    #[test]
    fn a_list_keeps_values_when_its_var_global_says_retain_or_persistent() {
        assert!(keeps_values(&crate::objects::persistent_source()));
        assert!(keeps_values("VAR_GLOBAL RETAIN\n  A : INT;\nEND_VAR"));
        assert!(keeps_values(
            "(* kept *)\nvar_global persistent\n  A : INT;\nEND_VAR"
        ));
        assert!(!keeps_values("VAR_GLOBAL\n  A : INT;\nEND_VAR"));
        assert!(!keeps_values(
            "VAR_GLOBAL (* RETAIN *)\n  A : INT;\nEND_VAR"
        ));
        assert!(!keeps_values(
            "VAR_GLOBAL CONSTANT\n  RETAINED : INT := 1;\nEND_VAR"
        ));
    }

    #[test]
    fn the_kept_variables_come_with_their_types_and_can_be_searched_and_copied() {
        assert_eq!(rows(&artifact(None)), None);
        let rows = rows(&artifact(Some(vec![
            "MAININSTANCE.PUMP.HOURS",
            "CONFIG0.COUNTER",
            "OTHER.Y",
        ])))
        .unwrap();
        assert_eq!(
            rows,
            vec![
                Row {
                    path: "CONFIG0.COUNTER".into(),
                    kind: "DINT".into()
                },
                Row {
                    path: "MAININSTANCE.PUMP.HOURS".into(),
                    kind: "DINT".into()
                },
                Row {
                    path: "OTHER.Y".into(),
                    kind: String::new()
                },
            ]
        );
        let shown = matching(&rows, "pump dint");
        assert_eq!(shown.len(), 1);
        assert_eq!(tsv(&shown), "Path\tType\nMAININSTANCE.PUMP.HOURS\tDINT\n");
        assert_eq!(matching(&rows, "").len(), 3);
    }

    #[test]
    fn the_panel_is_drawn_with_and_without_a_build() {
        let ctx = egui::Context::default();
        let kept = artifact(Some(vec!["MAININSTANCE.PUMP.HOURS"]));
        let unknown = artifact(None);
        for _ in 0..2 {
            let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    show(ui, Some(&kept), true);
                    show(ui, Some(&unknown), false);
                    show(ui, None, false);
                });
            });
        }
    }
}
