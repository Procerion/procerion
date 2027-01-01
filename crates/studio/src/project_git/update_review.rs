//! Read-only preparation for updating from a captured tracking branch.
use super::*;

pub(super) struct Review {
    local: String,
    target: String,
    pub(super) id: String,
    relation: String,
    pub(super) blockers: Vec<String>,
    local_changes: Vec<LocalChange>,
    files: Vec<(String, String)>,
    pub(super) expected: Inspection,
    pub(super) can_apply: bool,
    fetched: Option<String>,
}

struct LocalChange {
    status: String,
    path: String,
}
impl LocalChange {
    fn labels(&self) -> (&'static str, &'static str) {
        if matches!(
            self.status.as_str(),
            "DD" | "AU" | "UD" | "UA" | "DU" | "AA" | "UU"
        ) {
            ("Conflict", "Conflict")
        } else {
            (index_status(&self.status, 0), index_status(&self.status, 1))
        }
    }
}

fn parse_local_changes(bytes: &[u8]) -> Result<Vec<LocalChange>, String> {
    if !bytes.is_empty() && !bytes.ends_with(&[0]) {
        return Err("Incomplete local change list. Refresh and review again.".into());
    }
    let records: Vec<_> = bytes.split(|b| *b == 0).filter(|r| !r.is_empty()).collect();
    if records.len() > 4096 {
        return Err("Local change review supports up to 4096 records. Use external Git to inspect this repository.".into());
    }
    records
        .into_iter()
        .map(|record| {
            if record.len() < 4
                || record[2] != b' '
                || record[..2] == *b"  "
                || !(record[..2] == *b"??" || record[..2].iter().all(|c| b" MADTU".contains(c)))
            {
                return Err("Unexpected local change status. Refresh and review again.".into());
            }
            Ok(LocalChange {
                status: text(record[..2].to_vec())?,
                path: text(record[3..].to_vec())?,
            })
        })
        .collect()
}

fn local_report(review: &Review) -> String {
    let mut report=format!("Local changes blocking an incoming update\nRepository: {}\nLocal branch: {}\nIncoming: {} @ {}\n{} local change records\n",readable_path(&review.expected.root),review.local,review.target,review.id,review.local_changes.len());
    for change in &review.local_changes {
        let (staged, working) = change.labels();
        report.push_str(&format!(
            "{} | Staged: {staged}; Working tree: {working} | {:?}\n",
            change.status, change.path
        ));
    }
    report
}

fn show_local_changes(ui: &mut egui::Ui, review: &Review) {
    if review.local_changes.is_empty() {
        return;
    }
    ui.separator();
    ui.strong(crate::i18n::format("Local changes blocking update · {} records", &[&(review.local_changes.len()).to_string()]));
    ui.weak(crate::i18n::tr("Repository-relative paths. Staged changes and working-tree changes are listed separately. Untracked directories may be grouped; renames appear as deletion/addition."));
    if ui.button(crate::i18n::tr("Copy local change list")).clicked() {
        ui.ctx().copy_text(local_report(review));
    }
    egui::ScrollArea::vertical()
        .id_salt("incoming-local-changes")
        .max_height(180.)
        .show(ui, |ui| {
            for change in review.local_changes.iter().take(200) {
                let (staged, working) = change.labels();
                ui.horizontal(|ui| {
                    ui.monospace(&change.status);
                    let shown = change.path.replace(['\r', '\n'], " ↵ ");
                    let line = ui
                        .add(egui::Label::new(display_line(&shown)).truncate())
                        .on_hover_text(&change.path);
                    procerion_ui::menu::context(&line, |ui| {
                            if ui.button(crate::i18n::tr("Copy relative path")).clicked() {
                                ui.ctx().copy_text(change.path.clone());
                                procerion_ui::menu::close(ui);
                            }
                            if ui.button(crate::i18n::tr("Copy full path")).clicked() {
                                ui.ctx().copy_text(readable_path(
                                    &review.expected.root.join(&change.path),
                                ));
                                procerion_ui::menu::close(ui);
                            }
                        });
                });
                ui.weak(crate::i18n::format("Staged: {} · Working tree: {}", &[staged, working]));
                ui.separator();
            }
        });
    if review.local_changes.len() > 200 {
        ui.weak(
            crate::i18n::tr("Showing the first 200 records. Copy local change list includes all captured records."),
        );
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum FileFilter {
    #[default]
    All,
    Added,
    Modified,
    Deleted,
    Other,
}
fn file_kind(status: &str) -> &'static str {
    match status {
        "A" => "Added",
        "M" => "Modified",
        "D" => "Deleted",
        "T" => "Type changed",
        _ => "Other",
    }
}
impl FileFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All changes",
            Self::Added => "Added",
            Self::Modified => "Modified",
            Self::Deleted => "Deleted",
            Self::Other => "Other changes",
        }
    }
    fn includes(self, status: &str, path: &str, query: &str) -> bool {
        let kind = match self {
            Self::All => true,
            Self::Added => status == "A",
            Self::Modified => status == "M",
            Self::Deleted => status == "D",
            Self::Other => !["A", "M", "D"].contains(&status),
        };
        let searchable = format!("{path} {}", file_kind(status)).to_lowercase();
        kind && query
            .split_whitespace()
            .all(|word| searchable.contains(&word.to_lowercase()))
    }
}

fn show_incoming_files(
    ui: &mut egui::Ui,
    review: &Review,
    query: &mut String,
    filter: &mut FileFilter,
    busy: bool,
) -> Option<PathBuf> {
    ui.separator();
    ui.strong(crate::i18n::format("{} changed files across the repository", &[&(review.files.len()).to_string()]));
    ui.weak(crate::i18n::tr("Committed file differences. Compare opens ST/FBD/LD for project files and raw diff for other files. Renames appear as deletion/addition."));
    ui.horizontal_wrapped(|ui| {
        ui.add(
            crate::theme::field(query)
                .hint_text(crate::theme::hint(crate::i18n::tr("Search incoming file paths…")))
                .desired_width(ui.available_width().min(260.))
                .char_limit(256),
        );
        egui::ComboBox::from_id_salt("incoming-file-filter")
            .selected_text(filter.label())
            .show_ui(ui, |ui| {
                for value in [
                    FileFilter::All,
                    FileFilter::Added,
                    FileFilter::Modified,
                    FileFilter::Deleted,
                    FileFilter::Other,
                ] {
                    ui.selectable_value(filter, value, value.label());
                }
            });
        if (!query.is_empty() || *filter != FileFilter::All)
            && ui.small_button(crate::i18n::tr("Clear filters")).clicked()
        {
            query.clear();
            *filter = FileFilter::All;
        }
    });
    let filtered: Vec<_> = review
        .files
        .iter()
        .filter(|(status, path)| filter.includes(status, path, query))
        .collect();
    ui.label(crate::i18n::format("{} of {} files match", &[&(filtered.len()).to_string(), &(review.files.len()).to_string()]));
    if filtered.is_empty() {
        ui.weak(crate::i18n::tr("No matching incoming files."));
    }
    let current = review
        .expected
        .relative
        .to_string_lossy()
        .replace('\\', "/");
    let mut selected = None;
    let height = ui.text_style_height(&egui::TextStyle::Button) + 10.;
    egui::ScrollArea::vertical().id_salt("incoming-file-browser").max_height(210.).show_rows(ui,height,filtered.len(),|ui,range|{
        for (status,path) in &filtered[range] {
            ui.push_id(path,|ui|{
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    ui.set_min_height(height);
                    let relative=PathBuf::from(path);
                    let project=incoming_compare::project_file(&relative);
                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Compare"))).on_hover_text(if project{"Compare this project's captured ST/FBD/LD snapshots; does not open or modify the working file."}else{"Compare this file between captured commits as raw diff; does not open or modify the working file."}).clicked(){selected=Some(relative);}
                    ui.label(file_kind(status));
                    let shown=path.replace(['\r','\n']," ↵ ");
                    let caption=if path.as_str()==current {format!("{} · current project",display_line(&shown))}else{display_line(&shown)};
                    let line=ui.add_sized([ui.available_width().max(0.),height-4.],egui::Label::new(caption).truncate().halign(egui::Align::Min)).on_hover_text(path);
                    procerion_ui::menu::context(&line,|ui|{
                        if ui.button(crate::i18n::tr("Copy relative path")).clicked(){ui.ctx().copy_text((*path).clone());procerion_ui::menu::close(ui);}
                    });
                });
            });
        }
    });
    selected
}

pub(super) fn file_changes(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut fields: Vec<_> = bytes.split(|b| *b == 0).collect();
    if fields.last() == Some(&&b""[..]) {
        fields.pop();
    }
    if !fields.len().is_multiple_of(2) || fields.len() > 8192 {
        return Err("Unexpected or oversized incoming file list.".into());
    }
    fields
        .chunks(2)
        .map(|pair| {
            let status = text(pair[0].to_vec())?;
            if !["A", "D", "M", "T", "U", "X", "B"].contains(&status.as_str()) {
                return Err("Unexpected incoming file status.".into());
            }
            Ok((status, text(pair[1].to_vec())?))
        })
        .collect()
}

fn read(path: &Path, expected: &Inspection) -> Result<Review, String> {
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.head != expected.head
        || current.branch != expected.branch
        || current.upstream != expected.upstream
        || current.remotes != expected.remotes
    {
        return Err("Branch or tracking settings changed. Refresh and review again.".into());
    }
    let (name, reference) = current
        .upstream
        .as_ref()
        .ok_or("Configure a tracking branch first.")?;
    let branch = reference
        .strip_prefix("refs/heads/")
        .ok_or("Tracking does not point to a normal remote branch.")?;
    push_check::validate_branch(branch)?;
    if !current.remotes.iter().any(|(n, _)| n == name) {
        return Err("Tracking remote is missing. Configure a remote first.".into());
    }
    let target = format!("{name}/{branch}");
    let find = |info: &Inspection| {
        info.remote_branches
            .as_ref()
            .ok()
            .and_then(|bs| bs.iter().find(|b| b.name == target))
            .map(|b| b.id.clone())
    };
    let id = find(&current).ok_or("Tracking branch has no cached snapshot. Fetch first.")?;
    if find(expected).as_ref() != Some(&id) {
        return Err("Cached branch changed. Refresh and review again.".into());
    }
    let local = current
        .head
        .as_deref()
        .ok_or("Create a local commit first.")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut blockers = vec![];
    if current_branch(&current.root, deadline)? != format!("refs/heads/{}", current.branch) {
        return Err("A normal current branch is required.".into());
    }
    let mut cmd = git(&current.root);
    cmd.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=normal",
    ]);
    let before = checked(run(cmd, deadline)?)?;
    let local_changes = parse_local_changes(&before)?;
    if !before.is_empty() {
        blockers.push("The repository contains staged, modified or untracked files. Commit, preserve or resolve them before updating.".into());
    }
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
    ] {
        let mut cmd = git(&current.root);
        cmd.args(["rev-parse", "--git-path", state]);
        let location = text(checked(run(cmd, deadline)?)?)?;
        let location = PathBuf::from(location.trim_end_matches(['\r', '\n']));
        let location = if location.is_absolute() {
            location
        } else {
            current.root.join(location)
        };
        if location.exists() {
            blockers.push(format!(
                "An unfinished Git operation exists ({state}). Finish it before updating."
            ));
        }
    }
    let relation = branch_status::read(&current.root, local, &id)?;
    if relation.ahead > 0 && relation.behind > 0 || !relation.common_ancestor {
        blockers.push("History cannot be advanced by fast-forward. Review the differences and resolve the diverging history separately.".into());
    }
    let mut cmd = git(&current.root);
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--name-status",
        "-z",
        "--no-renames",
        local,
        &id,
        "--",
    ]);
    let files = file_changes(&checked(run(cmd, deadline)?)?)?;
    let mut cmd = git(&current.root);
    cmd.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=normal",
    ]);
    let after = checked(run(cmd, deadline)?)?;
    if after != before || head(&current.root, deadline)?.as_deref() != Some(local) {
        return Err("Repository changed during review. Refresh and try again.".into());
    }
    Ok(Review {
        local: current.branch.clone(),
        target,
        id,
        relation: relation.summary(),
        blockers,
        local_changes,
        files,
        expected: current.clone(),
        can_apply: relation.common_ancestor && relation.ahead == 0 && relation.behind > 0,
        fetched: None,
    })
}

fn advertised_id(output: &[u8], reference: &str) -> Result<String, String> {
    let output = text(output.to_vec())?;
    let lines: Vec<_> = output.lines().collect();
    if lines.len() != 1 {
        return Err(
            "The server did not return one tracking branch. Fetch and review again.".into(),
        );
    }
    let (id, name) = lines[0]
        .split_once('\t')
        .ok_or("Unexpected server branch response.")?;
    if name != reference || !valid_id(id) {
        return Err("Unexpected server branch identity.".into());
    }
    Ok(id.to_owned())
}

pub(super) fn fetch_and_read(path: &Path, expected: &Inspection) -> Result<Review, String> {
    let (name, reference) = expected
        .upstream
        .as_ref()
        .ok_or("Configure a tracking branch first.")?;
    let branch = reference
        .strip_prefix("refs/heads/")
        .ok_or("Tracking must point to a remote branch.")?;
    push_check::validate_branch(branch)?;
    let url = expected
        .remotes
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, u)| u)
        .ok_or("Tracking remote is missing.")?;
    remote::validate(name, url)?;
    let fetched = remote::fetch(path, expected, name)?;
    let latest = inspect(path)?.ok_or("Repository disappeared after Fetch.")?;
    if latest.root != expected.root
        || latest.relative != expected.relative
        || latest.head != expected.head
        || latest.branch != expected.branch
        || latest.upstream != expected.upstream
        || latest.remotes != expected.remotes
    {
        return Err("Local branch or tracking settings changed during Fetch. Refresh and review again; no local update was applied.".into());
    }
    // Fetch deliberately retains stale refs. Verify this specific branch so a
    // deleted server branch cannot be presented as a fresh incoming snapshot.
    let mut cmd = remote::transport(&latest.root);
    cmd.args(["ls-remote", "--exit-code", "--heads", "--", url, reference]);
    let response=run(cmd,Instant::now()+Duration::from_secs(10)).map_err(|_|"Fetch finished, but tracking-branch verification did not complete. No local update was applied.".to_owned())?;
    if response.code == 2 {
        return Err("The tracking branch is no longer advertised by the server. Its older cached reference may still exist; select a valid tracking branch. No local update was applied.".into());
    }
    if response.code != 0 {
        return Err("Fetch finished, but tracking-branch verification failed. Check the connection and saved credentials. No local update was applied.".into());
    }
    let advertised = advertised_id(&response.stdout, reference)?;
    let mut review = read(path, &latest)?;
    if review.id != advertised {
        return Err("The server branch moved during Fetch and review. Repeat the action to capture a consistent snapshot; no local update was applied.".into());
    }
    review.fetched=Some(format!("{fetched} Tracking branch was advertised at {} when reviewed. This is a captured snapshot, not continuous monitoring.",review.id));
    Ok(review)
}

#[cfg(test)]
pub(super) fn test_fetch_and_review(path: &Path, expected: &Inspection) -> Result<String, String> {
    fetch_and_read(path, expected).map(|review| review.id)
}

pub(super) fn apply(path: &Path, expected: &Inspection, target: &str) -> Result<String, String> {
    let review = read(path, expected)?;
    if review.id != target || !review.can_apply || !review.blockers.is_empty() {
        return Err("Update was not applied. Snapshot, history or local repository state no longer permits the reviewed fast-forward. Review again.".into());
    }
    let root = &review.expected.root;
    let deadline = Instant::now() + Duration::from_secs(30);
    // Do not let a project update replace/delete the open project with a symlink.
    let mut cmd = git(root);
    cmd.args(["ls-tree", "-z", target, "--"])
        .arg(&expected.relative);
    let tree = text(checked(run(cmd, deadline)?)?)?;
    if !(tree.starts_with("100644 blob ") || tree.starts_with("100755 blob ")) {
        return Err("The target does not contain a regular project file at the current path. No update was applied.".into());
    }
    for revision in [expected.head.as_deref().unwrap_or(""), target] {
        let mut cmd = git(root);
        cmd.args(["ls-tree", "-r", "-z", revision]);
        let entries = checked(run(cmd, deadline)?)?;
        if entries
            .split(|b| *b == 0)
            .any(|e| e.starts_with(b"160000 "))
        {
            return Err("Managed updates of repositories with submodules are not supported. Use external Git.".into());
        }
    }
    let hooks = std::env::temp_dir().join(format!(
        "procerion-update-hooks-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Could not prepare update")?
            .as_nanos()
    ));
    std::fs::create_dir(&hooks).map_err(|_| "Could not prepare managed update")?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(hooks.clone());
    // Repeat the branch check immediately before Git acquires its own locks.
    if head(root, deadline)? != expected.head
        || current_branch(root, deadline)? != format!("refs/heads/{}", expected.branch)
    {
        return Err("Local branch changed. No update was applied; review again.".into());
    }
    let mut cmd = git(root);
    cmd.arg("-c")
        .arg(format!("core.hooksPath={}", hooks.display()))
        .args([
            "-c",
            "submodule.recurse=false",
            "merge",
            "--ff-only",
            "--no-autostash",
            "--no-overwrite-ignore",
            "--no-edit",
            target,
        ]);
    let result=run(cmd,deadline).map_err(|_|"Update stopped or timed out. Its disk state must be reloaded and inspected before further editing.".to_owned())?;
    if result.code != 0 {
        return Err("Git did not confirm the fast-forward. Reload and inspect disk state; an ignored-file collision or another repository change may have blocked it. No reset or stash was attempted.".into());
    }
    if head(root, deadline)?.as_deref() != Some(target) {
        return Err("Final HEAD differs from the reviewed commit. Reload and inspect the repository before continuing.".into());
    }
    Ok(format!("Local branch '{}' updated to {} at {target}. Project reloaded. No network or deployment operation was performed.",expected.branch,review.target))
}

#[derive(Default)]
pub(super) struct Panel {
    path: Option<PathBuf>,
    receiver: Option<mpsc::Receiver<Result<Review, String>>>,
    result: Option<Result<Review, String>>,
    opened: bool,
    pending: Option<UpdateRequest>,
    fetching: bool,
    refresh: bool,
    compare: Option<(Inspection, String, PathBuf)>,
    file_query: String,
    file_filter: FileFilter,
}
impl Panel {
    pub(super) fn take_compare(&mut self) -> Option<(Inspection, String, PathBuf)> {
        self.compare.take()
    }
    pub(super) fn is_busy(&self) -> bool {
        self.receiver.is_some()
    }
    pub(super) fn take_refresh(&mut self) -> bool {
        std::mem::take(&mut self.refresh)
    }
    fn begin(&mut self, path: &Path, info: &Inspection, fetch: bool) {
        self.path = Some(path.to_owned());
        self.opened = true;
        self.result = None;
        self.fetching = fetch;
        let path = path.to_owned();
        let info = info.clone();
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("git-update-review".into())
            .spawn(move || {
                let _ = tx.send(if fetch {
                    fetch_and_read(&path, &info)
                } else {
                    read(&path, &info)
                });
            }) {
            Ok(_) => self.receiver = Some(rx),
            Err(_) => self.result = Some(Err("Could not start update review.".into())),
        }
    }
    pub(super) fn take_request(&mut self) -> Option<UpdateRequest> {
        self.pending.take()
    }
    pub(super) fn button(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        info: &Inspection,
        busy: bool,
        unsaved: bool,
    ) {
        let enabled = !busy && !unsaved && self.receiver.is_none() && info.upstream.is_some();
        ui.horizontal_wrapped(|ui|{
            if ui.add_enabled(enabled,egui::Button::new(crate::i18n::tr("Fetch and review incoming update…"))).on_hover_text(crate::i18n::tr("Download remote branch history and verify the tracking branch before reviewing. The local branch and editor content are not updated.")).clicked(){self.begin(path,info,true);}
            if ui.add_enabled(enabled,egui::Button::new(crate::i18n::tr("Review cached snapshot…"))).on_hover_text(crate::i18n::tr("Offline review of the last cached tracking snapshot; no network access.")).clicked(){self.begin(path,info,false);}
        });
        if unsaved {
            ui.weak(crate::i18n::tr("Save editor changes before reviewing an incoming update."));
        }
    }
    pub(super) fn show(
        &mut self,
        ctx: &egui::Context,
        path: Option<&Path>,
        unsaved: bool,
        busy: bool,
    ) {
        if self.path.as_deref() != path {
            *self = Self::default();
            return;
        }
        if let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(result) => {
                    self.result = Some(result);
                    self.receiver = None;
                    self.refresh |= self.fetching;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err("Update review stopped. Refresh and retry.".into()));
                    self.receiver = None;
                    self.refresh |= self.fetching;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        if !self.opened {
            return;
        }
        let mut request = None;
        let mut compare = None;
        egui::Window::new(crate::i18n::tr("Incoming update review")).id(egui::Id::unique("git-incoming-review")).open(&mut self.opened).default_width(700.).default_height(500.).vscroll(true).show(ctx,|ui|{
            ui.style_mut().wrap_mode=Some(egui::TextWrapMode::Wrap);
            ui.weak(crate::i18n::tr("Review of a captured snapshot. An update applies exactly the displayed commit. The server may have changed since it was captured."));
            if unsaved {ui.colored_label(crate::theme::warning(),crate::i18n::tr("Editor changes exist. Save and run the review again before updating."));}
            match &self.result {
                None=>{ui.spinner();ui.label(if self.fetching {"Fetching remote history and reviewing tracking branch…"}else{"Reviewing cached repository history…"});}
                Some(Err(error))=>{ui.colored_label(crate::theme::error(),error);}
                Some(Ok(review))=>{
                    ui.label(crate::i18n::format("Local: {} → tracking: {}", &[&review.local.to_string(), &review.target.to_string()]));
                    ui.label(crate::i18n::format("Captured remote commit: {}", &[&review.id.to_string()]));
                    ui.label(&review.relation);
                    if let Some(fetched)=&review.fetched {ui.collapsing("Fetch result",|ui|{ui.label(fetched);});} else {ui.weak(crate::i18n::tr("Offline cached snapshot; server state was not checked."));}
                    for blocker in &review.blockers {ui.colored_label(crate::theme::warning(),blocker);}
                    show_local_changes(ui,review);
                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Compare ST / FBD / LD…"))).on_hover_text(crate::i18n::tr("Before = captured local commit; After = incoming commit. Excludes saved uncommitted changes and editor changes.")).clicked(){compare=Some((review.expected.clone(),review.id.clone(),review.expected.relative.clone()));}
                    if let Some(file)=show_incoming_files(ui,review,&mut self.file_query,&mut self.file_filter,busy){compare=Some((review.expected.clone(),review.id.clone(),file));}
                    ui.separator();
                    ui.label(crate::i18n::tr("Fast-forward updates the whole repository to this captured commit and reloads the project. Editors are locked while updating. No merge commit, reset, stash, network or deployment. Local merge hooks are skipped for this managed update; submodules are not supported."));
                    if ui.add_enabled(!busy&&!unsaved&&review.blockers.is_empty()&&review.can_apply,egui::Button::new(crate::i18n::tr("Update to this commit and reload project"))).clicked(){request=Some(UpdateRequest{path:self.path.clone().unwrap(),expected:review.expected.clone(),target:review.id.clone(),branch:None});}
                    if !review.can_apply {ui.weak(crate::i18n::tr("No fast-forward update is available from this snapshot."));}
                }
            }
        });
        if let Some(compare) = compare {
            self.compare = Some(compare);
        }
        if let Some(request) = request {
            self.pending = Some(request);
            self.opened = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incoming_file_search_combines_status_with_all_words_and_unicode_paths() {
        assert!(FileFilter::All.includes("A", "Anlegg/ÆØÅ Pump.procerion", "æøå PUMP"));
        assert!(!FileFilter::All.includes("A", "Anlegg/Pump.procerion", "pump missing"));
        assert!(FileFilter::Added.includes("A", "Other.procerion", "added other"));
        assert!(!FileFilter::Modified.includes("A", "Other.procerion", "other"));
        assert!(FileFilter::Deleted.includes("D", "Old.st", ""));
        assert!(FileFilter::Other.includes("T", "Type.st", "type changed"));
    }
    #[test]
    fn local_change_records_keep_staging_worktree_conflicts_and_exact_paths_separate() {
        let changes=parse_local_changes(b"MM mixed.st\0A  added.st\0?? new folder/\0UU conflict.st\0AA both-added.st\0 M line\nname.st\0").unwrap();
        assert_eq!(changes.len(), 6);
        assert_eq!(changes[0].labels(), ("Modified", "Modified"));
        assert_eq!(changes[1].labels(), ("Added", "No changes"));
        assert_eq!(changes[2].labels(), ("Not added", "New file"));
        assert_eq!(changes[3].labels(), ("Conflict", "Conflict"));
        assert_eq!(changes[4].labels(), ("Conflict", "Conflict"));
        assert_eq!(changes[5].path, "line\nname.st");
        for invalid in [
            b"M bad\0".as_slice(),
            b" R renamed.st\0",
            b"XX weird.st\0",
            b"?? \0",
        ] {
            assert!(parse_local_changes(invalid).is_err());
        }
        assert!(parse_local_changes(b"").unwrap().is_empty());
    }
    #[test]
    fn server_branch_verification_rejects_missing_mismatched_and_multiple_records() {
        let id = "b".repeat(40);
        assert_eq!(
            advertised_id(
                format!("{id}\trefs/heads/main\n").as_bytes(),
                "refs/heads/main"
            )
            .unwrap(),
            id
        );
        for bad in [
            String::new(),
            format!("{id}\trefs/heads/other\n"),
            format!("{id}\trefs/heads/main\n{id}\trefs/heads/main\n"),
            "invalid\trefs/heads/main".into(),
        ] {
            assert!(advertised_id(bad.as_bytes(), "refs/heads/main").is_err());
        }
    }
    #[test]
    #[ignore = "requires installed Git; creates an isolated temporary repository"]
    fn real_review_detects_dirty_files_operations_and_stale_head_without_mutation() {
        let root = std::env::temp_dir().join(format!(
            "procerion-update-review-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let call = |args: &[&str]| {
            let mut cmd = git(&root);
            cmd.args(args);
            text(checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap())
                .unwrap()
                .trim()
                .to_owned()
        };
        call(&["init", "--initial-branch=main"]);
        call(&["config", "core.autocrlf", "false"]);
        let path = root.join("Project.procerion");
        std::fs::write(&path, "schema_version=8\nmain=''\n").unwrap();
        std::fs::write(root.join(".gitignore"), "protected.tmp\n").unwrap();
        call(&["add", "Project.procerion", ".gitignore"]);
        let tree = call(&["write-tree"]);
        let first = call(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &tree,
            "-m",
            "First",
        ]);
        call(&["update-ref", "refs/heads/main", &first]);
        let new_source = "schema_version=8\nmain='updated source'\n";
        std::fs::write(&path, new_source).unwrap();
        std::fs::write(root.join("protected.tmp"), "server file").unwrap();
        call(&["add", "-f", "Project.procerion", "protected.tmp"]);
        let incoming_tree = call(&["write-tree"]);
        let next = call(&[
            "-c",
            "user.name=QA",
            "-c",
            "user.email=qa@example.invalid",
            "-c",
            "commit.gpgSign=false",
            "commit-tree",
            &incoming_tree,
            "-p",
            &first,
            "-m",
            "Incoming",
        ]);
        call(&["read-tree", "--reset", "-u", &first]);
        call(&[
            "remote",
            "add",
            "origin",
            "https://example.invalid/repo.git",
        ]);
        call(&["update-ref", "refs/remotes/origin/main", &next]);
        call(&["branch", "--set-upstream-to=origin/main", "main"]);
        let expected = inspect(&path).unwrap().unwrap();
        let clean = read(&path, &expected).unwrap();
        assert!(clean.blockers.is_empty());
        assert!(clean.relation.contains("behind"));
        assert_eq!(clean.files.len(), 2);
        std::fs::write(root.join("Other.st"), "untracked user code").unwrap();
        let dirty = read(&path, &expected).unwrap();
        assert!(dirty.blockers.iter().any(|b| b.contains("untracked")));
        assert!(dirty
            .local_changes
            .iter()
            .any(|change| change.path == "Other.st" && change.status == "??"));
        call(&["add", "Other.st"]);
        std::fs::write(root.join("Other.st"), "modified after staging").unwrap();
        let mixed = read(&path, &expected).unwrap();
        assert!(mixed
            .local_changes
            .iter()
            .any(|change| change.path == "Other.st" && change.labels() == ("Added", "Modified")));
        call(&["reset", "--", "Other.st"]);
        std::fs::write(root.join(".git/MERGE_HEAD"), format!("{first}\n")).unwrap();
        let operation = read(&path, &expected).unwrap();
        assert!(operation.blockers.iter().any(|b| b.contains("MERGE_HEAD")));
        let after = inspect(&path).unwrap().unwrap();
        assert_eq!(after.head, expected.head);
        assert_eq!(after.file_sha256, expected.file_sha256);
        assert_eq!(after.index_entry, expected.index_entry);
        assert_eq!(after.upstream, expected.upstream);
        assert!(apply(&path, &expected, &next).is_err());
        assert_eq!(call(&["rev-parse", "HEAD"]), first);
        std::fs::remove_file(root.join(".git/MERGE_HEAD")).unwrap();
        std::fs::remove_file(root.join("Other.st")).unwrap();
        std::fs::write(root.join("protected.tmp"), "precious local ignored file").unwrap();
        assert!(apply(&path, &expected, &next).is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("protected.tmp")).unwrap(),
            "precious local ignored file"
        );
        assert_eq!(call(&["rev-parse", "HEAD"]), first);
        std::fs::remove_file(root.join("protected.tmp")).unwrap();
        apply(&path, &expected, &next).unwrap();
        assert_eq!(call(&["rev-parse", "HEAD"]), next);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), new_source);
        assert!(call(&["status", "--porcelain"]).is_empty());
        call(&["update-ref", "refs/heads/main", &next]);
        assert!(read(&path, &expected).err().unwrap().contains("changed"));
    }
    #[test]
    fn file_list_preserves_unicode_spaces_and_newlines_without_rename_ambiguity() {
        let files = file_changes(b"M\0a b.st\0A\0folder/line\nname.st\0").unwrap();
        assert_eq!(files[0], ("M".into(), "a b.st".into()));
        assert_eq!(files[1].1, "folder/line\nname.st");
        assert!(file_changes(b"M\0").is_err());
        assert!(file_changes(b"R100\0old\0new\0").is_err());
    }
}
