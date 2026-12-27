//! Guided project commit flow; advanced staging retains the existing operations.
use super::*;
pub(super) enum Intent {
    Compare(Option<bool>),
    Stage(bool),
    Commit(bool),
    Author,
}
pub(super) fn show(
    ui: &mut egui::Ui,
    info: &Inspection,
    busy: bool,
    comparison_ready: bool,
    message: &mut String,
    staged_only: &mut bool,
) -> Option<Intent> {
    if info.status == "!!" {
        ui.colored_label(
            crate::theme::warning(),
            crate::i18n::tr("This project file is ignored by Git."),
        );
        ui.label(crate::i18n::tr("Save a copy in a dedicated project folder outside .studio, or adjust the repository's ignore rules, then Refresh."));
        return None;
    }
    let mut intent = None;
    egui::Frame::group(ui.style()).show(ui,|ui|{
        heading(ui,"1","Review the changes");
        ui.label(crate::i18n::format("Project: {}", &[&(info.relative.display()).to_string()]));
        ui.weak(crate::i18n::tr("Open the comparison to see what changed in ST, FBD and LD before creating a version."));
        if ui.add_enabled(!busy&&comparison_ready,egui::Button::new(if !info.tracked||info.head.is_none(){"Preview the new project"}else{"Compare saved changes"}).min_size(egui::vec2(180.,32.))).clicked(){intent=Some(Intent::Compare(None));}
        ui.weak(crate::i18n::tr("The comparison uses the saved project file. Editor changes must be saved to be included."));
    });
    ui.add_space(10.);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        heading(ui, "2", "Save a version (commit)");
        ui.label(crate::i18n::tr("What did you change?"));
        ui.add(
            egui::TextEdit::multiline(message)
                .hint_text(crate::theme::hint(crate::i18n::tr("For example: Map WAGO inputs and add CO2 scaling")))
                .desired_rows(3)
                .desired_width(ui.available_width())
                .char_limit(2000),
        );
        if *staged_only {
            ui.colored_label(
                crate::theme::warning(),
                crate::i18n::tr("Includes only the staged snapshot of this project file."),
            );
            ui.weak(crate::i18n::tr("Newer saved edits are excluded from this commit."));
            if ui
                .small_button("Use the complete saved project instead")
                .clicked()
            {
                *staged_only = false;
            }
        } else {
            ui.label(crate::i18n::tr("Includes the complete saved project file."));
        }
        ui.weak(crate::i18n::tr("Creates a local version. Use Push to share it with the server."));
        let reason = commit_unavailable(info, message, *staged_only);
        if ui
            .add_enabled(
                !busy && reason.is_none(),
                egui::Button::new(if *staged_only {
                    crate::i18n::tr("Create commit from staged version")
                } else {
                    crate::i18n::tr("Create project commit")
                })
                .min_size(egui::vec2(180., 32.)),
            )
            .clicked()
        {
            intent = Some(Intent::Commit(*staged_only));
        }
        if let Some(reason) = reason {
            ui.weak(reason);
        }
        if (info.author_name.is_empty() || info.author_email.is_empty())
            && ui.small_button(crate::i18n::tr("Set commit author…")).clicked()
        {
            intent = Some(Intent::Author);
        }
    });
    ui.add_space(10.);
    egui::CollapsingHeader::new(crate::i18n::tr("Advanced: staging and commit options")).default_open(false).show(ui,|ui|{
        ui.weak(crate::i18n::tr("Staging prepares a snapshot before committing it. These actions apply only to this project file; other staged files remain unchanged."));
        ui.horizontal_wrapped(|ui|{
            ui.strong(crate::i18n::format("Staged: {}", &[(index_status(&info.status,0))]));
            ui.separator();ui.label(crate::i18n::format("Unstaged: {}", &[(index_status(&info.status,1))]));
        });
        ui.horizontal_wrapped(|ui|{
            for (label,staged) in [("Compare staged",true),("Compare unstaged",false)]{
                if ui.add_enabled(info.tracked&&!busy&&comparison_ready,egui::Button::new(label)).clicked(){intent=Some(Intent::Compare(Some(staged)));}
            }
        });
        let conflict=info.status.contains('U')||matches!(info.status.as_str(),"AA"|"DD");
        ui.horizontal_wrapped(|ui|{
            if ui.add_enabled(!busy&&!conflict&&(!info.tracked||info.status.as_bytes().get(1).is_some_and(|ch|*ch!=b' ')),egui::Button::new(crate::i18n::tr("Stage saved file"))).on_hover_text(crate::i18n::tr("Stage the complete saved project file. Other files stay unchanged.")).clicked(){intent=Some(Intent::Stage(true));}
            if ui.add_enabled(!busy&&!conflict&&info.tracked&&info.status.as_bytes().first().is_some_and(|ch|*ch!=b' '),egui::Button::new(crate::i18n::tr("Unstage file"))).on_hover_text(crate::i18n::tr("Keep saved contents and other staged files; reset only this file's staging.")).clicked(){intent=Some(Intent::Stage(false));}
        });
        ui.separator();ui.strong(crate::i18n::tr("Commit source"));
        ui.horizontal_wrapped(|ui|{
            ui.selectable_value(staged_only,false,crate::i18n::tr("Complete saved file"));
            ui.selectable_value(staged_only,true,crate::i18n::tr("Staged version only"));
        });
        ui.weak(crate::i18n::tr("Local commits are unsigned and commit hooks are not run by this workflow."));
    });
    intent
}
fn heading(ui: &mut egui::Ui, number: &str, title: &str) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(number)
                .size(20.)
                .strong()
                .color(crate::theme::accent()),
        );
        ui.heading(title);
    });
}
