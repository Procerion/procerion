//! Local cached branch navigation; loading and comparison never access the server.
use super::*;
#[derive(Clone, Debug)]
pub(super) struct Branch {
    pub(super) name: String,
    pub(super) id: String,
}
fn parse(output: &str) -> Result<Vec<Branch>, String> {
    if output.lines().count() > 4096 {
        return Err("Cached branch view supports up to 4096 references.".into());
    }
    let mut result = Vec::new();
    for line in output.lines() {
        let fields: Vec<_> = line.split('\0').collect();
        if fields.len() != 4 {
            return Err("Unexpected cached branch output.".into());
        }
        if !fields[3].is_empty() || fields[2] != "commit" {
            continue;
        }
        let name = fields[0]
            .strip_prefix("refs/remotes/")
            .ok_or("Invalid remote branch namespace.")?;
        if name.is_empty() || name.len() > 2048 || !valid_id(fields[1]) {
            return Err("Invalid cached remote branch identity.".into());
        }
        result.push(Branch {
            name: name.to_owned(),
            id: fields[1].to_owned(),
        });
    }
    Ok(result)
}
pub(super) fn load(root: &Path, deadline: Instant) -> Result<Vec<Branch>, String> {
    let mut cmd = git(root);
    cmd.args([
        "for-each-ref",
        "--format=%(refname)%00%(objectname)%00%(objecttype)%00%(symref)",
        "refs/remotes/",
    ]);
    parse(&text(checked(run(cmd, deadline)?)?)?)
}
pub(super) fn show(
    ui: &mut egui::Ui,
    result: &Result<Vec<Branch>, String>,
    query: &mut String,
    busy: bool,
    can_compare: bool,
) -> Option<Branch> {
    ui.separator();
    ui.strong(crate::i18n::tr("Fetched remote branches"));
    ui.weak(crate::i18n::tr("Cached snapshots from the last refresh/fetch. Before = remote snapshot; After = saved local project. No checkout or merge."));
    let branches = match result {
        Ok(v) => v,
        Err(error) => {
            ui.label(error);
            return None;
        }
    };
    if branches.is_empty() {
        ui.weak(crate::i18n::tr("No cached remote branches. Use Fetch to download branch references."));
        return None;
    }
    ui.add(
        crate::theme::field(query)
            .hint_text(crate::theme::hint(crate::i18n::tr("Search fetched branches…")))
            .char_limit(256)
            .desired_width(300.),
    );
    let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
    let filtered: Vec<_> = branches
        .iter()
        .filter(|b| {
            let text = format!("{} {}", b.name, b.id).to_lowercase();
            words.iter().all(|w| text.contains(w))
        })
        .collect();
    ui.label(crate::i18n::format("{} of {} cached branches", &[&(filtered.len()).to_string(), &(branches.len()).to_string()]));
    if !can_compare {
        ui.weak(
            crate::i18n::tr("Track and commit the local project file before comparing it with a remote snapshot."),
        );
    }
    let mut selected = None;
    let height = ui.text_style_height(&egui::TextStyle::Button) + 8.;
    egui::ScrollArea::vertical().id_salt("cached-remote-branches").max_height(170.).show_rows(ui, height, filtered.len(), |ui, range| {
        for branch in &filtered[range] {
            ui.push_id(&branch.name, |ui| {
                // Allocate actual button widths first; a fixed reserve can enlarge the
                // parent window on every repaint with larger fonts or button padding.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.set_min_height(height);
                    if ui.add_enabled(!busy && can_compare, egui::Button::new(crate::i18n::tr("Compare")))
                        .on_hover_text(crate::i18n::tr("Compare the pinned cached commit with the saved local file in ST, FBD and LD.")).clicked() { selected = Some((*branch).clone()); }
                    if ui.small_button(&branch.id[..12]).on_hover_text(crate::i18n::tr("Copy full cached commit ID")).clicked() { ui.ctx().copy_text(branch.id.clone()); }
                    ui.add_sized([ui.available_width().max(0.), height - 4.],
                        egui::Label::new(display_line(&branch.name)).truncate().halign(egui::Align::Min)).on_hover_text(&branch.name);
                });
            });
        }
    });
    selected
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cached_branches_validate_ids_and_skip_symbolic_aliases_and_non_commits() {
        let id = "a".repeat(40);
        let output = format!("refs/remotes/origin/feature/æ\0{id}\0commit\0\nrefs/remotes/origin/HEAD\0{id}\0commit\0refs/remotes/origin/main\nrefs/remotes/origin/blob\0{id}\0blob\0\n");
        let branches = parse(&output).unwrap();
        assert_eq!(branches.len(), 1);
        assert_eq!(branches[0].name, "origin/feature/æ");
        assert_eq!(branches[0].id, id);
        assert!(parse("refs/remotes/origin/main\0--unsafe\0commit\0").is_err());
        assert!(parse(&format!("refs/heads/main\0{id}\0commit\0")).is_err());
        assert!(parse("malformed").is_err());
    }
}
