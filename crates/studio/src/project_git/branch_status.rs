//! Commit relation between two immutable local object IDs; no ref or worktree changes.
use super::*;
#[derive(Debug)]
pub(super) struct Relation {
    pub(super) ahead: u64,
    pub(super) behind: u64,
    pub(super) common_ancestor: bool,
    pub(super) commits: Result<(Vec<Commit>, Vec<Commit>), String>,
}
impl Relation {
    pub(super) fn show_commits(&self, ui: &mut egui::Ui, baseline: &str) {
        ui.collapsing("Commit history details", |ui| {
            ui.weak(crate::i18n::tr("Repository-wide history for the captured commits. These commits can include files outside the current project. Up to 20 commits per side are shown."));
            let (local, remote) = match &self.commits {
                Ok(lists) => lists,
                Err(error) => { ui.weak(crate::i18n::tr("Commit list unavailable")).on_hover_text(error); return; }
            };
            if ui.button(crate::i18n::tr("Copy history summary")).on_hover_text(crate::i18n::tr("Copy this comparison's identity, history status and the displayed commits with complete IDs")).clicked() {
                ui.ctx().copy_text(self.history_summary(baseline, local, remote));
            }
            if ui.available_width() >= 760. {
                ui.columns(2, |columns| {
                    commit_list(&mut columns[0], "local-only", "Current-only commits", local, self.ahead);
                    commit_list(&mut columns[1], "remote-only", "Compared-only commits", remote, self.behind);
                });
            } else {
                commit_list(ui, "local-only", "Current-only commits", local, self.ahead);
                ui.separator();
                commit_list(ui, "remote-only", "Compared-only commits", remote, self.behind);
            }
        });
    }
    pub(super) fn history_summary(
        &self,
        baseline: &str,
        local: &[Commit],
        remote: &[Commit],
    ) -> String {
        let mut report = format!("{baseline}\n{}\nRepository-wide captured history; saved uncommitted changes are excluded.\n", self.summary());
        for (title, list, total) in [
            ("Current-only commits", local, self.ahead),
            ("Compared-only commits", remote, self.behind),
        ] {
            report.push_str(&format!("\n{title}: {} shown of {total}\n", list.len()));
            for commit in list {
                report.push_str(&format!(
                    "{}  {}  {}\n",
                    commit.id, commit.date, commit.subject
                ));
            }
            if list.is_empty() {
                report.push_str("No commits on this side.\n");
            }
            if (list.len() as u64) < total {
                report.push_str("Additional commits are not included in this displayed list.\n");
            }
        }
        report
    }
    pub(super) fn summary(&self) -> String {
        if !self.common_ancestor {
            return format!("No common ancestor in available history · local {} ahead, {} behind compared commit", self.ahead, self.behind);
        }
        match (self.ahead, self.behind) {
            (0, 0) => "Current commit is up to date with the compared commit".into(),
            (ahead, 0) => {
                format!("Current commit is {ahead} commit(s) ahead of the compared commit")
            }
            (0, behind) => {
                format!("Current commit is {behind} commit(s) behind the compared commit")
            }
            (ahead, behind) => {
                format!("Diverged history · local {ahead} ahead, {behind} behind compared commit")
            }
        }
    }
}
fn commit_list(ui: &mut egui::Ui, key: &str, title: &str, list: &[Commit], total: u64) {
    ui.push_id(key, |ui| {
        ui.strong(crate::i18n::format("{} · {} shown of {}", &[title, &(list.len()).to_string(), &total.to_string()]));
        if (list.len() as u64) < total {
            ui.weak(crate::i18n::tr("Showing the latest 20 commits on this side."));
        }
        if list.is_empty() {
            ui.weak(crate::i18n::tr("No commits on this side."));
        }
        egui::ScrollArea::vertical()
            .id_salt("commits")
            .max_height(140.)
            .show(ui, |ui| {
                for commit in list {
                    ui.horizontal(|ui| {
                        if ui
                            .small_button(&commit.id[..12])
                            .on_hover_text(crate::i18n::tr("Copy complete commit ID"))
                            .clicked()
                        {
                            ui.ctx().copy_text(commit.id.clone());
                        }
                        ui.label(commit.date.split('T').next().unwrap_or(&commit.date))
                            .on_hover_text(&commit.date);
                        ui.add(egui::Label::new(display_line(&commit.subject)).truncate())
                            .on_hover_text(&commit.subject);
                    });
                }
            });
    });
}
fn counts(output: &str) -> Result<(u64, u64), String> {
    let fields: Vec<_> = output.split_whitespace().collect();
    if fields.len() != 2 {
        return Err("Unexpected commit count output.".into());
    }
    Ok((
        fields[0].parse().map_err(|_| "Invalid ahead count.")?,
        fields[1].parse().map_err(|_| "Invalid behind count.")?,
    ))
}
fn exclusive_commits(
    root: &Path,
    include: &str,
    exclude: &str,
    deadline: Instant,
) -> Result<Vec<Commit>, String> {
    let mut cmd = git(root);
    cmd.args([
        "log",
        "--max-count=20",
        "--no-show-signature",
        "--no-notes",
        "--no-decorate",
        "-z",
        "--format=%H%x00%cI%x00%s",
        include,
        &format!("^{exclude}"),
        "--",
    ]);
    history(&checked(run(cmd, deadline)?)?)
}
pub(super) fn read(root: &Path, local: &str, remote: &str) -> Result<Relation, String> {
    if !valid_id(local) || !valid_id(remote) {
        return Err("Choose valid captured commit IDs.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut cmd = git(root);
    cmd.args(["merge-base", local, remote]);
    let result = run(cmd, deadline)?;
    let common_ancestor = match result.code {
        0 => {
            if !valid_id(text(result.stdout)?.trim()) {
                return Err("Invalid common ancestor identity.".into());
            }
            true
        }
        1 => false,
        _ => return Err("Could not determine ancestry from cached history.".into()),
    };
    let mut cmd = git(root);
    cmd.args([
        "rev-list",
        "--left-right",
        "--count",
        &format!("{local}...{remote}"),
    ]);
    let result = run(cmd, deadline)?;
    if result.code != 0 {
        return Err("Could not count commits from cached history.".into());
    }
    let (ahead, behind) = counts(&text(result.stdout)?)?;
    let commits = (|| {
        Ok((
            exclusive_commits(root, local, remote, deadline)?,
            exclusive_commits(root, remote, local, deadline)?,
        ))
    })();
    Ok(Relation {
        ahead,
        behind,
        common_ancestor,
        commits,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_history_retains_identity_and_marks_omitted_commits() {
        let commit = Commit {
            id: "a".repeat(40),
            date: "2026-11-06T12:34:56+01:00".into(),
            subject: format!("Oppdater æøå {}", "x".repeat(300)),
        };
        let relation = Relation {
            ahead: 21,
            behind: 0,
            common_ancestor: true,
            commits: Ok((vec![], vec![])),
        };
        let report = relation.history_summary(
            "Remote: origin/demo @ captured → saved local project",
            std::slice::from_ref(&commit),
            &[],
        );
        assert!(report.starts_with("Remote: origin/demo @ captured"));
        assert!(report.contains(&commit.id));
        assert!(report.contains(&commit.date));
        assert!(report.contains(&commit.subject));
        assert!(report.contains("Current-only commits: 1 shown of 21"));
        assert!(report.contains("Additional commits are not included"));
        assert!(report.contains("Compared-only commits: 0 shown of 0\nNo commits"));
        assert!(report.contains("saved uncommitted changes are excluded"));
    }
    #[test]
    fn count_parser_keeps_direction_and_rejects_incomplete_or_invalid_results() {
        assert_eq!(counts("2\t13\n").unwrap(), (2, 13));
        assert_eq!(counts("0 0").unwrap(), (0, 0));
        for text in ["2", "-1 2", "1 2 3", "18446744073709551616 0"] {
            assert!(counts(text).is_err());
        }
        assert!(Relation {
            ahead: 2,
            behind: 3,
            common_ancestor: true,
            commits: Ok((vec![], vec![]))
        }
        .summary()
        .contains("Diverged"));
        assert!(Relation {
            ahead: 2,
            behind: 3,
            common_ancestor: false,
            commits: Ok((vec![], vec![]))
        }
        .summary()
        .contains("available history"));
    }
}
