//! Versions: the simple face of the project's Git history (Studio 0.999.265). A status card with
//! one main button, a timeline of the versions, and one Synchronize for the server. Everything
//! else stays under Advanced.
use super::*;

/// What the versions view asks the panel to do.
pub(super) enum Intent {
    /// Save the project (the editor has changes) and then save a version with this text.
    SaveThenCommit(String),
    Commit(String),
    Identity(String, String),
    /// Compare the saved project with a version (`None`: the latest).
    Compare(Option<String>),
    Synchronize,
    /// Compare with the server after a synchronization found versions on both sides.
    ServerCompare,
    /// Open a version as a new, unsaved project.
    Copy(Commit),
    /// Show the server settings under Advanced.
    Server,
    More,
}

/// What a synchronization did.
pub(super) enum Synced {
    Done(String),
    /// The server has newer versions and nothing local is new: Studio applies the fast-forward
    /// and reloads the project.
    Update(UpdateRequest, String),
    /// Both sides have new versions; they are not merged here.
    Diverged {
        info: Inspection,
        target: String,
        ahead: u64,
        behind: u64,
    },
}

/// Whether the project differs from its latest version (saved on disk or not).
pub(super) fn changed(info: &Inspection, unsaved: bool) -> bool {
    unsaved || !info.tracked || (info.status != "!!" && !info.status.trim().is_empty())
}

/// A date from the history as it is shown: day and time, without seconds and zone.
fn shown_date(date: &str) -> &str {
    let date = date.trim();
    date.get(..16).unwrap_or(date)
}

/// Fetches the followed server branch, then brings the project up to it or sends the local
/// versions, whichever is the case. A branch without a followed server branch follows the one
/// server's branch of the same name (sent there first when the server does not have it).
pub(super) fn synchronize(path: &Path, expected: &Inspection) -> Result<Synced, String> {
    let mut info = expected.clone();
    if info.head.is_none() {
        return Err(crate::i18n::tr("Save a version before synchronizing.").into());
    }
    if info.upstream.is_none() {
        let [(name, _)] = info.remotes.as_slice() else {
            return Err(crate::i18n::tr("Choose under Advanced which server and branch to follow.").into());
        };
        let name = name.clone();
        let branch = tracking::default_target(&info, &name);
        if branch.is_empty() {
            return Err(crate::i18n::tr("Choose a normal branch under Advanced before synchronizing.").into());
        }
        remote::fetch(path, &info, &name)?;
        let latest = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
        let target = format!("{name}/{branch}");
        let on_server = latest
            .remote_branches
            .as_ref()
            .is_ok_and(|branches| branches.iter().any(|b| b.name == target));
        if !on_server {
            let pushed = remote_push::push(path, &latest, &name, &branch, true)?;
            let after = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
            tracking::set(path, &after, &target)?;
            return Ok(Synced::Done(format!("{pushed} {}", crate::i18n::format("The branch now follows {}.", &[&target]))));
        }
        tracking::set(path, &latest, &target)?;
        info = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    }
    let review = update_review::fetch_and_read(path, &info)?;
    let head = review.expected.head.clone().ok_or("Save a version before synchronizing.")?;
    let relation = branch_status::read(&review.expected.root, &head, &review.id)?;
    let (name, reference) = review.expected.upstream.clone().ok_or("Configure a tracking branch first.")?;
    let branch = reference.strip_prefix("refs/heads/").unwrap_or(&reference).to_owned();
    match (relation.ahead, relation.behind) {
        (0, 0) => Ok(Synced::Done(crate::i18n::format("The project is in step with {}/{}.", &[&name, &branch]))),
        (0, behind) => {
            if !review.can_apply || !review.blockers.is_empty() {
                return Err(review.blockers.join(" "));
            }
            Ok(Synced::Update(
                UpdateRequest {
                    path: path.to_owned(),
                    expected: review.expected.clone(),
                    target: review.id.clone(),
                    branch: None,
                },
                crate::i18n::format("{} new versions from the server.", &[&behind.to_string()]),
            ))
        }
        (_, 0) => remote_push::push(path, &review.expected, &name, &branch, true).map(Synced::Done),
        (ahead, behind) => Ok(Synced::Diverged { info: review.expected.clone(), target: review.id.clone(), ahead, behind }),
    }
}

/// Writes the project file of a version to a temporary file, to open it as a new project.
pub(super) fn copy_of(info: &Inspection, commit: &Commit) -> Result<(PathBuf, String), String> {
    let text = revision_source(info, &commit.id)?
        .ok_or_else(|| crate::i18n::tr("The project file is not in this version.").to_owned())?;
    let folder = std::env::temp_dir().join("procerion-versions");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let stem = info.relative.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let path = folder.join(format!("{stem}-{}.procerion", &commit.id[..12]));
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok((path, format!("{stem} ({})", shown_date(&commit.date))))
}

impl Panel {
    /// The status card, the timeline and the line to Advanced.
    pub(super) fn versions_ui(&mut self, ui: &mut egui::Ui, info: &Inspection, unsaved: bool, busy: bool) -> Option<Intent> {
        let mut intent = None;
        let changed = changed(info, unsaved);
        let conflict = info.status.contains('U') || matches!(info.status.as_str(), "AA" | "DD");
        let author = !info.author_name.is_empty() && !info.author_email.is_empty();
        egui::Frame::new()
            .fill(crate::theme::panel())
            .stroke(egui::Stroke::new(1.0_f32, crate::theme::border()))
            .corner_radius(8)
            .inner_margin(14)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let (color, headline) = if info.status == "!!" {
                    (crate::theme::warning(), crate::i18n::tr("The project file is left out of the history (Git ignore rules)."))
                } else if conflict {
                    (crate::theme::error(), crate::i18n::tr("The project file has a conflict. Resolve it under Advanced."))
                } else if changed {
                    (crate::theme::accent(), if info.head.is_none() { crate::i18n::tr("No versions yet") } else { crate::i18n::tr("Changes since the last version") })
                } else {
                    (crate::theme::success(), crate::i18n::tr("Everything is saved as a version"))
                };
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 5.0, color);
                    ui.label(egui::RichText::new(headline).size(17.0).strong());
                    if unsaved {
                        ui.label(egui::RichText::new(crate::i18n::tr("(not saved)")).color(crate::theme::muted()));
                    }
                });
                if let Some(last) = info.history.first() {
                    ui.label(
                        egui::RichText::new(crate::i18n::format("Last version: «{}» · {}", &[&last.subject, shown_date(&last.date)]))
                            .color(crate::theme::muted()),
                    );
                }
                match &info.upstream {
                    Some((name, reference)) => {
                        ui.label(
                            egui::RichText::new(crate::i18n::format("Server: {}/{}", &[name, reference.strip_prefix("refs/heads/").unwrap_or(reference)]))
                                .small()
                                .color(crate::theme::muted()),
                        );
                    }
                    None if info.remotes.is_empty() => {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(crate::i18n::tr("Only on this PC.")).small().color(crate::theme::muted()));
                            if ui.small_button(crate::i18n::tr("Connect a server…")).clicked() {
                                intent = Some(Intent::Server);
                            }
                        });
                    }
                    None => {
                        ui.label(egui::RichText::new(crate::i18n::format("Server: {} (Synchronize follows the branch of the same name)", &[&info.remotes[0].0])).small().color(crate::theme::muted()));
                    }
                }
                ui.add_space(10.0);
                if self.composing && !author {
                    ui.label(crate::i18n::tr("Who saves the versions? The name and email are stored with each version on this PC."));
                    egui::Grid::new("versions-author").num_columns(2).show(ui, |ui| {
                        ui.label(crate::i18n::tr("Name"));
                        ui.add(crate::theme::field(&mut self.author_name).desired_width(272.0));
                        ui.end_row();
                        ui.label(crate::i18n::tr("Email"));
                        ui.add(crate::theme::field(&mut self.author_email).desired_width(272.0));
                        ui.end_row();
                    });
                    ui.horizontal(|ui| {
                        let valid = validate_identity(self.author_name.trim(), self.author_email.trim()).is_ok();
                        if ui.add_enabled(valid && !busy, egui::Button::new(crate::i18n::tr("Continue"))).clicked() {
                            intent = Some(Intent::Identity(self.author_name.trim().to_owned(), self.author_email.trim().to_owned()));
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            self.composing = false;
                        }
                    });
                } else if self.composing {
                    ui.label(crate::i18n::tr("What has changed?"));
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut self.message)
                            .hint_text(crate::theme::hint(crate::i18n::tr("For example: alarm for low pressure added")))
                            .desired_rows(2)
                            .desired_width(f32::INFINITY),
                    );
                    if self.compose_focus {
                        self.compose_focus = false;
                        response.request_focus();
                    }
                    ui.horizontal(|ui| {
                        let ready = !self.message.trim().is_empty() && !busy;
                        if ui.add_enabled(ready, primary(crate::i18n::tr("Save version"))).clicked() {
                            let message = self.message.trim().to_owned();
                            intent = Some(if unsaved { Intent::SaveThenCommit(message) } else { Intent::Commit(message) });
                            self.composing = false;
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() {
                            self.composing = false;
                        }
                    });
                    if unsaved {
                        ui.label(egui::RichText::new(crate::i18n::tr("The project is saved first.")).small().color(crate::theme::muted()));
                    }
                } else {
                    ui.horizontal_wrapped(|ui| {
                        let can_commit = changed && !conflict && info.status != "!!" && !busy;
                        if ui.add_enabled(can_commit, primary(crate::i18n::tr("Save as version…"))).clicked() {
                            self.composing = true;
                            self.compose_focus = true;
                            self.message.clear();
                        }
                        if !info.remotes.is_empty() {
                            let can_sync = !changed && !busy && info.head.is_some();
                            let response = ui.add_enabled(can_sync, egui::Button::new(crate::i18n::tr("⟳ Synchronize")));
                            let response = if changed {
                                response.on_disabled_hover_text(crate::i18n::tr("Save the changes as a version first."))
                            } else {
                                response.on_hover_text(crate::i18n::tr("Gets new versions from the server and sends yours."))
                            };
                            if response.clicked() {
                                intent = Some(Intent::Synchronize);
                            }
                        }
                        if changed && info.head.is_some() && !unsaved && ui.button(crate::i18n::tr("Compare with the last version")).clicked() {
                            intent = Some(Intent::Compare(None));
                        }
                    });
                }
                if self.syncing {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::tr("Synchronizing with the server…"));
                    });
                }
                if let Some(Synced::Diverged { ahead, behind, .. }) = &self.synced {
                    ui.add_space(6.0);
                    ui.colored_label(
                        crate::theme::warning(),
                        crate::i18n::format("You and the server both have new versions (here {}, on the server {}). Procerion does not merge them by itself.", &[&ahead.to_string(), &behind.to_string()]),
                    );
                    if ui.button(crate::i18n::tr("Compare with the server")).clicked() {
                        intent = Some(Intent::ServerCompare);
                    }
                }
                if let Some(result) = &self.action_result {
                    ui.add_space(6.0);
                    match result {
                        Ok(message) => ui.label(egui::RichText::new(message).small().color(crate::theme::muted())),
                        Err(error) => ui.colored_label(crate::theme::error(), error),
                    };
                }
            });
        ui.add_space(14.0);
        ui.label(egui::RichText::new(crate::i18n::tr("Versions")).size(16.0).strong());
        ui.add_space(4.0);
        let mut rows: Vec<Option<&Commit>> = Vec::new();
        if changed {
            rows.push(None);
        }
        rows.extend(info.history.iter().map(Some));
        if rows.is_empty() {
            ui.label(egui::RichText::new(crate::i18n::tr("No versions yet. Save as version keeps how the project looks now.")).color(crate::theme::muted()));
        }
        let count = rows.len();
        for (index, row) in rows.into_iter().enumerate() {
            let height = 46.0;
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
            if response.hovered() {
                ui.painter().rect_filled(rect, 6, crate::theme::toolbar());
            }
            let x = rect.left() + 14.0;
            let center = egui::pos2(x, rect.center().y);
            let line = egui::Stroke::new(2.0_f32, crate::theme::border());
            if index > 0 {
                ui.painter().line_segment([egui::pos2(x, rect.top()), center], line);
            }
            if index + 1 < count {
                ui.painter().line_segment([center, egui::pos2(x, rect.bottom())], line);
            }
            let text = egui::Rect::from_min_max(egui::pos2(x + 18.0, rect.top() + 4.0), egui::pos2(rect.right() - 8.0, rect.bottom() - 4.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(text).layout(egui::Layout::left_to_right(egui::Align::Center)));
            match row {
                None => {
                    ui.painter().circle_stroke(center, 6.0, egui::Stroke::new(2.0_f32, crate::theme::accent()));
                    child.vertical(|ui| {
                        ui.label(egui::RichText::new(crate::i18n::tr("Now")).strong());
                        ui.label(egui::RichText::new(crate::i18n::tr("Not saved as a version yet")).small().color(crate::theme::muted()));
                    });
                }
                Some(commit) => {
                    ui.painter().circle_filled(center, 6.0, if index == usize::from(changed) { crate::theme::accent() } else { crate::theme::muted() });
                    child.vertical(|ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&commit.subject).strong()).truncate());
                        ui.label(egui::RichText::new(format!("{} · {}", shown_date(&commit.date), &commit.id[..8])).small().color(crate::theme::muted()));
                    });
                    if response.hovered() || child.rect_contains_pointer(text) {
                        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Open as copy"))).on_hover_text(crate::i18n::tr("Opens this version as a new, unsaved project. The history is not changed.")).clicked() {
                                intent = Some(Intent::Copy(commit.clone()));
                            }
                            if ui.add_enabled(!busy && !unsaved, egui::Button::new(crate::i18n::tr("Compare with now"))).clicked() {
                                intent = Some(Intent::Compare(Some(commit.id.clone())));
                            }
                        });
                    }
                }
            }
        }
        let limit = self.history_limit.clamp(5, 100);
        if info.history.len() >= limit && limit < 100 && ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Show older versions"))).clicked() {
            intent = Some(Intent::More);
        }
        intent
    }
}

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(crate::theme::on_accent())).fill(crate::theme::accent())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_changed_when_unsaved_new_or_modified() {
        let mut info = Inspection {
            root: PathBuf::new(),
            relative: PathBuf::from("a.procerion"),
            branch: "main".into(),
            upstream: None,
            head: Some("0".repeat(40)),
            tracked: true,
            status: String::new(),
            history: Vec::new(),
            file_sha256: String::new(),
            index_entry: Vec::new(),
            author_name: String::new(),
            author_email: String::new(),
            remotes: Vec::new(),
            remote_branches: Ok(Vec::new()),
        };
        assert!(!changed(&info, false));
        assert!(changed(&info, true));
        info.status = " M".into();
        assert!(changed(&info, false));
        info.status = "!!".into();
        assert!(!changed(&info, false));
        info.status = "??".into();
        info.tracked = false;
        assert!(changed(&info, false));
        assert_eq!(shown_date("2026-12-09 14:02:11 +0100"), "2026-12-09 14:02");
    }

    /// Pictures of the Versions window without a window (`PROCERION_UI_PREVIEW`).
    #[test]
    #[ignore]
    fn write_previews_of_the_versions_window() {
        let Some(folder) = crate::ui_preview::folder() else {
            return;
        };
        let commits = [
            ("2026-12-10 14:02:11 +0100", "Alarm for low pressure added"),
            ("2026-12-09 16:40:03 +0100", "Pump 2 in the sequence"),
            ("2026-12-08 09:12:45 +0100", "Setpoints on the HMI"),
            ("2026-12-05 11:30:00 +0100", "First version"),
        ];
        let history: Vec<Commit> = commits
            .iter()
            .enumerate()
            .map(|(i, (date, subject))| Commit { id: format!("{i}").repeat(40), date: (*date).into(), subject: (*subject).into() })
            .collect();
        let path = PathBuf::from("Plant.procerion");
        let info = Inspection {
            root: PathBuf::from("C:/Projects/Plant"),
            relative: path.clone(),
            branch: "main".into(),
            upstream: Some(("origin".into(), "refs/heads/main".into())),
            head: Some(history[0].id.clone()),
            tracked: true,
            status: " M".into(),
            history,
            file_sha256: String::new(),
            index_entry: vec![],
            author_name: "Test Author".into(),
            author_email: "test@example.invalid".into(),
            remotes: vec![("origin".into(), "https://git.example.invalid/plant.git".into())],
            remote_branches: Ok(vec![]),
        };
        for language in crate::ui_preview::languages() {
        assert!(procerion_i18n::set_code(&language));
        for (theme, theme_name) in [(crate::theme::Theme::Dark, "dark"), (crate::theme::Theme::Red, "light")] {
        for (size, size_name) in [(egui::vec2(1100., 820.), "1100"), (egui::vec2(960., 640.), "960")] {
        for (name, status, upstream, composing) in [
            ("changed", " M", true, false),
            ("clean", "", true, false),
            ("local", "", false, false),
            ("composing", " M", true, true),
        ] {
            let mut info = info.clone();
            info.status = status.into();
            if !upstream {
                info.upstream = None;
                info.remotes.clear();
            }
            let mut panel = Panel {
                opened: true,
                path: Some(path.clone()),
                identity_root: Some(info.root.clone()),
                result: Some(Ok(Some(info))),
                composing,
                ..Default::default()
            };
            let ctx = egui::Context::default();
            crate::theme::set_for_test(&ctx, theme);
            let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| ui.label("Workspace"));
                panel.show(ctx, Some(&path), false);
            });
            std::fs::write(folder.join(format!("versions-{name}-{language}-{theme_name}-{size_name}.svg")), svg).unwrap();
        }
        }
        }
        }
        procerion_i18n::set_code("en");
    }
}
