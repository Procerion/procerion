//! Local branch changes share the editor lock and reload gate with fast-forward.
use super::*;

#[derive(Clone)]
struct Branch {
    name: String,
    id: String,
}
fn list(root: &Path, deadline: Instant) -> Result<Vec<Branch>, String> {
    let mut cmd = git(root);
    cmd.args([
        "for-each-ref",
        "--format=%(objectname)%09%(refname)",
        "refs/heads/",
    ]);
    let output = text(checked(run(cmd, deadline)?)?)?;
    if output.lines().count() > 4096 {
        return Err("Too many local branches. Use external Git.".into());
    }
    output
        .lines()
        .map(|line| {
            let (id, name) = line
                .split_once('\t')
                .ok_or("Invalid local branch response")?;
            let name = name
                .strip_prefix("refs/heads/")
                .ok_or("Invalid branch reference")?;
            if !valid_id(id) || name.is_empty() {
                return Err("Invalid branch identity".into());
            }
            Ok(Branch {
                name: name.into(),
                id: id.into(),
            })
        })
        .collect()
}
// Immediate, portable UI feedback; Git validates the name again before mutation.
fn name_problem(name: &str, branches: &[Branch]) -> Option<&'static str> {
    if name.is_empty() {
        return Some("Enter a branch name, for example feature/energy-control.");
    }
    if name.starts_with('-') || name == "HEAD" || name == "@" {
        return Some("Choose a branch name rather than an option or special Git name.");
    }
    if name
        .chars()
        .any(|c| c <= ' ' || c == '\u{7f}' || "~^:?*[\\".contains(c))
    {
        return Some("Branch names cannot contain spaces, control characters or ~ ^ : ? * [ \\.");
    }
    if name.contains("..") || name.contains("@{") || name.ends_with('.') {
        return Some("Branch names cannot contain '..' or '@{' or end with a dot.");
    }
    if name
        .split('/')
        .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
    {
        return Some(
            "Use nonempty path segments; segments cannot start with a dot or end with .lock.",
        );
    }
    let folded = name.to_lowercase();
    for branch in branches {
        let existing = branch.name.to_lowercase();
        if existing == folded {
            return Some(
                "A local branch with this name already exists (including a different letter case).",
            );
        }
        if existing.starts_with(&format!("{folded}/"))
            || folded.starts_with(&format!("{existing}/"))
        {
            return Some(
                "This name conflicts with an existing branch path. Choose another name or prefix.",
            );
        }
    }
    None
}

fn same_context(current: &Inspection, expected: &Inspection) -> bool {
    current.root == expected.root
        && current.relative == expected.relative
        && current.head == expected.head
        && current.branch == expected.branch
        && current.upstream == expected.upstream
        && current.remotes == expected.remotes
}
fn clean(root: &Path, deadline: Instant) -> Result<(), String> {
    let mut cmd = git(root);
    cmd.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--no-renames",
        "--untracked-files=normal",
    ]);
    if !checked(run(cmd, deadline)?)?.is_empty() {
        return Err("Branch change blocked by staged, modified or untracked files. Preserve or commit them first.".into());
    }
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
    ] {
        let mut cmd = git(root);
        cmd.args(["rev-parse", "--git-path", state]);
        let location = text(checked(run(cmd, deadline)?)?)?;
        let location = PathBuf::from(location.trim_end_matches(['\r', '\n']));
        if root.join(location).exists() {
            return Err(format!(
                "Finish the ongoing Git operation ({state}) before switching branches."
            ));
        }
    }
    Ok(())
}
fn check_target(info: &Inspection, target: &str, deadline: Instant) -> Result<(), String> {
    let mut cmd = git(&info.root);
    cmd.args(["ls-tree", "-z", target, "--"])
        .arg(&info.relative);
    let tree = text(checked(run(cmd, deadline)?)?)?;
    if !(tree.starts_with("100644 blob ") || tree.starts_with("100755 blob ")) {
        return Err(
            "Selected branch does not contain a regular project file at the current path.".into(),
        );
    }
    for revision in [
        info.head.as_deref().ok_or("Commit the project first")?,
        target,
    ] {
        let mut cmd = git(&info.root);
        cmd.args(["ls-tree", "-r", "-z", revision]);
        if checked(run(cmd, deadline)?)?
            .split(|b| *b == 0)
            .any(|e| e.starts_with(b"160000 "))
        {
            return Err(
                "Managed branch switching does not support submodules. Use external Git.".into(),
            );
        }
    }
    Ok(())
}

pub(super) fn apply(
    path: &Path,
    expected: &Inspection,
    target: &str,
    name: &str,
    create: bool,
) -> Result<String, String> {
    let current = inspect(path)?.ok_or("Project repository is missing")?;
    if !same_context(&current, expected) || !valid_id(target) {
        return Err("Repository changed. Refresh and review the branch again.".into());
    }
    let root = &current.root;
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut cmd = git(root);
    cmd.args(["check-ref-format", "--branch", name]);
    let validated = run(cmd, deadline)?;
    if validated.code != 0
        || text(validated.stdout)?.trim_end_matches(['\r', '\n']) != name
        || name == "HEAD"
    {
        return Err(
            "Enter a literal valid Git branch name. Checkout shortcuts are not accepted.".into(),
        );
    }
    let branches = list(root, deadline)?;
    if create {
        if current.head.as_deref() != Some(target) || branches.iter().any(|b| b.name == name) {
            return Err(
                "New branch must start at the reviewed HEAD and must not already exist.".into(),
            );
        }
    } else if !branches.iter().any(|b| b.name == name && b.id == target) || name == current.branch {
        return Err(
            "Selected branch changed or is already current. Refresh and review again.".into(),
        );
    }
    clean(root, deadline)?;
    check_target(&current, target, deadline)?;
    if !create {
        local_worktrees::check(root, name, deadline)?;
    }
    let hooks = std::env::temp_dir().join(format!(
        "procerion-branch-hooks-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Could not prepare branch switch")?
            .as_nanos()
    ));
    std::fs::create_dir(&hooks).map_err(|_| "Could not prepare managed branch switch")?;
    struct Cleanup(PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir(&self.0);
        }
    }
    let _cleanup = Cleanup(hooks.clone());
    clean(root, deadline)?;
    if head(root, deadline)? != expected.head
        || current_branch(root, deadline)? != format!("refs/heads/{}", expected.branch)
    {
        return Err("Current branch changed. Review again.".into());
    }
    let mut cmd = git(root);
    cmd.arg("-c")
        .arg(format!("core.hooksPath={}", hooks.display()))
        .args([
            "-c",
            "submodule.recurse=false",
            "switch",
            "--no-guess",
            "--no-force",
            "--no-overwrite-ignore",
            "--no-recurse-submodules",
        ]);
    if create {
        cmd.args(["--no-track", "-c", name, target]);
    } else {
        cmd.arg(name);
    }
    let result = run(cmd, deadline).map_err(|_| {
        "Branch change stopped or timed out. Reload and inspect the repository before continuing."
    })?;
    #[cfg(test)]
    if result.code != 0 {
        eprintln!("branch switch: {}", String::from_utf8_lossy(&result.stderr));
    }
    if result.code != 0 {
        return Err("Git did not confirm the branch change. Another worktree, ignored-file collision or repository change may have blocked it. Reload and inspect the repository; no reset or stash was attempted.".into());
    }
    if head(root, deadline)?.as_deref() != Some(target)
        || current_branch(root, deadline)? != format!("refs/heads/{name}")
    {
        return Err(
            "Final branch differs from the reviewed selection. Reload and inspect the repository."
                .into(),
        );
    }
    Ok(format!("Switched to local branch '{name}' at {target}. Project reloaded. No network or deployment operation was performed."))
}

#[cfg(test)]
pub(super) fn compare(
    path: &Path,
    info: &Inspection,
    target: &str,
    name: &str,
) -> Result<Diff, String> {
    compare_file(path, info, target, name, &info.relative)
}
pub(super) fn compare_file(
    path: &Path,
    info: &Inspection,
    target: &str,
    name: &str,
    file: &Path,
) -> Result<Diff, String> {
    verify_selection(path, info, target, name)?;
    incoming_compare::compare_snapshot_file(path, info, target, file, name, false)
}
fn verify_selection(
    path: &Path,
    info: &Inspection,
    target: &str,
    name: &str,
) -> Result<(), String> {
    let current = inspect(path)?.ok_or("Repository is missing")?;
    if !same_context(&current, info) {
        return Err("Repository changed. Refresh branches and review again.".into());
    }
    let branches = list(&info.root, Instant::now() + Duration::from_secs(10))?;
    if !branches
        .iter()
        .any(|branch| branch.name == name && branch.id == target)
    {
        return Err("Selected local branch changed. Refresh branches and compare again.".into());
    }
    Ok(())
}

struct FileReview {
    info: Inspection,
    name: String,
    target: String,
    files: Vec<(String, String)>,
    relation: Result<branch_status::Relation, String>,
    switch_problem: Option<String>,
    local_problem: Option<String>,
}
fn file_summary(files: &[(String, String)]) -> String {
    let count = |status: &str| files.iter().filter(|(s, _)| s == status).count();
    let (added, modified, deleted, changed_type) = (count("A"), count("M"), count("D"), count("T"));
    let other = files.len() - added - modified - deleted - changed_type;
    let mut report=format!("All captured changed files: {} (Added: {added}; Modified: {modified}; Deleted: {deleted}; Type changed: {changed_type}; Other: {other})\nSearch filters do not limit this list. Paths are quoted; control characters are escaped.\n",files.len());
    for (status, path) in files {
        report.push_str(&format!("{status}\t{path:?}\n"));
    }
    report
}
impl FileReview {
    fn report(&self, unsaved: bool) -> String {
        let baseline = format!(
            "Current {} @ {} → selected {} @ {}",
            self.info.branch,
            self.info.head.as_deref().unwrap_or(""),
            self.name,
            self.target
        );
        let mut report=format!("Procerion branch review\nRepository: {:?}\nProject file: {:?}\n{baseline}\nBoth sides are committed snapshots. Saved uncommitted changes and unsaved editor changes are excluded.\nNo files, branches or runtime programs are changed by this review.\n\nEditor has unsaved changes at copy time: {unsaved}\nCaptured local change / Git operation check: {}\nCaptured project / submodule / worktree check: {}\nOther switch checks run again before changing files.\n\n",self.info.root,self.info.relative,self.local_problem.as_deref().unwrap_or("Passed"),self.switch_problem.as_deref().unwrap_or("Passed"));
        match &self.relation {
            Ok(relation) => match &relation.commits {
                Ok((current, compared)) => {
                    report.push_str(&relation.history_summary(&baseline, current, compared))
                }
                Err(error) => report.push_str(&format!(
                    "{}\nCommit lists unavailable: {error}\n",
                    relation.summary()
                )),
            },
            Err(error) => report.push_str(&format!("History relationship unavailable: {error}\n")),
        }
        report.push('\n');
        report.push_str(&file_summary(&self.files));
        report
    }
}

fn changed_files(
    path: &Path,
    info: &Inspection,
    target: &str,
    name: &str,
) -> Result<FileReview, String> {
    verify_selection(path, info, target, name)?;
    let local = info.head.as_deref().ok_or("A local commit is required")?;
    if !valid_id(target) || !valid_id(local) {
        return Err("Invalid comparison identity".into());
    }
    let mut cmd = git(&info.root);
    cmd.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--name-status",
        "-z",
        "--no-renames",
        local,
        target,
        "--",
    ]);
    let files = update_review::file_changes(&checked(run(
        cmd,
        Instant::now() + Duration::from_secs(10),
    )?)?)?;
    let relation = branch_status::read(&info.root, local, target);
    let deadline = Instant::now() + Duration::from_secs(10);
    let local_problem = clean(&info.root, deadline).err();
    let switch_problem = check_target(info, target, deadline)
        .and_then(|_| local_worktrees::check(&info.root, name, deadline))
        .err();
    verify_selection(path, info, target, name)?;
    Ok(FileReview {
        info: info.clone(),
        name: name.into(),
        target: target.into(),
        files,
        relation,
        switch_problem,
        local_problem,
    })
}

struct Review {
    info: Inspection,
    branches: Vec<Branch>,
    blocker: Option<String>,
    worktrees: Result<Vec<(String, String)>, String>,
}
type Loaded = Result<Review, String>;
fn matches_query(branch: &Branch, query: &str) -> bool {
    let searchable = format!("{} {}", branch.name, branch.id).to_lowercase();
    query
        .split_whitespace()
        .all(|word| searchable.contains(&word.to_lowercase()))
}
fn read(path: &Path, expected: &Inspection) -> Loaded {
    let current = inspect(path)?.ok_or("Repository is missing")?;
    if !same_context(&current, expected) {
        return Err("Repository changed. Refresh Project Git and reopen Local branches.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let branches = list(&current.root, deadline)?;
    let blocker = clean(&current.root, deadline).err();
    let worktrees = local_worktrees::read(&current.root, deadline);
    Ok(Review {
        info: current,
        branches,
        blocker,
        worktrees,
    })
}
#[derive(Default)]
pub(super) struct Panel {
    opened: bool,
    path: Option<PathBuf>,
    receiver: Option<mpsc::Receiver<Loaded>>,
    result: Option<Loaded>,
    selected: String,
    query: String,
    new_name: String,
    create: bool,
    pub(super) pending: Option<UpdateRequest>,
    pub(super) comparison: Option<(Inspection, String, String, PathBuf)>,
    files_receiver: Option<mpsc::Receiver<Result<FileReview, String>>>,
    files: Option<Result<FileReview, String>>,
    file_query: String,
}
impl Panel {
    pub(super) fn open_branch(
        &mut self,
        ctx: &egui::Context,
        path: &Path,
        info: &Inspection,
        name: &str,
    ) {
        self.create = false;
        self.new_name.clear();
        self.query.clear();
        self.selected = if name == info.branch {
            String::new()
        } else {
            name.into()
        };
        self.begin(ctx, path, info);
    }
    pub(super) fn is_busy(&self) -> bool {
        self.receiver.is_some() || self.files_receiver.is_some()
    }
    pub(super) fn button(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        info: &Inspection,
        busy: bool,
        _unsaved: bool,
    ) {
        if ui.add_enabled(!busy&&info.head.is_some(),egui::Button::new(crate::i18n::tr("Local branches…"))).on_hover_text(crate::i18n::tr("Inspect, create or switch local branches. Save and preserve local changes before switching.")).clicked(){
            self.selected.clear();self.query.clear();self.new_name.clear();self.create=false;
            self.begin(ui.ctx(),path,info);
        }
    }
    fn begin(&mut self, ctx: &egui::Context, path: &Path, info: &Inspection) {
        self.path = Some(path.to_owned());
        self.result = None;
        self.files = None;
        self.file_query.clear();
        self.opened = true;
        #[cfg(debug_assertions)]
        if std::env::args().any(|a| a == "--preview-git-create-branch") {
            self.create = true;
            self.new_name = "commissioning/sensor-check".into();
        }

        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        let path = path.to_owned();
        let expected = info.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(&path, &expected));
            ctx.request_repaint();
        });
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
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.result = Some(Err("Branch inspection stopped".into()));
                    self.receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        let mut files_loaded = false;
        if let Some(rx) = &self.files_receiver {
            match rx.try_recv() {
                Ok(result) => {
                    files_loaded = true;
                    self.files = Some(result);
                    self.files_receiver = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(50))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.files = Some(Err("File review stopped".into()));
                    self.files_receiver = None;
                }
            }
        }
        if !self.opened {
            return;
        }
        let busy = busy || self.files_receiver.is_some();
        let mut open = true;
        let mut request = None;
        let mut refresh = None;
        let mut review_files = None;
        egui::Window::new(crate::i18n::tr("Local branches")).open(&mut open).default_width(640.).default_height(650.).vscroll(true).show(ctx,|ui|{
            ui.style_mut().wrap_mode=Some(egui::TextWrapMode::Wrap);
            match &self.result {
                Some(Ok(review))=>{
                    let info=&review.info;let branches=&review.branches;
                    ui.heading(crate::i18n::tr("Project branches"));
                    ui.label(crate::i18n::format("Working on: {}", &[&info.branch.to_string()]));
                    ui.horizontal_wrapped(|ui|{
                        if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Refresh branches and checks"))).clicked(){refresh=Some(info.clone());}
                        ui.weak(crate::i18n::tr("Local branches · no server connection needed"));
                    });
                    if let Some(blocker)=&review.blocker {ui.colored_label(crate::theme::error(),blocker);}
                    if unsaved {ui.colored_label(crate::theme::error(),crate::i18n::tr("Save your project before changing branches."));}
                    ui.add_space(8.);
                    ui.horizontal(|ui|{
                        if crate::theme::panel_tab(ui,!self.create,"Switch branch").clicked(){self.create=false;}
                        if crate::theme::panel_tab(ui,self.create,"Create branch").clicked(){self.create=true;}
                    });
                    ui.separator();
                    if self.create {ui.label(crate::i18n::tr("Start a separate line of work from your current commit."));ui.strong(crate::i18n::tr("New branch name"));}
                    else {ui.label(crate::i18n::tr("Choose a branch to compare or open in this project."));}
                    let name_error=if self.create {name_problem(&self.new_name,branches)}else{None};
                    if self.create {
                        let changed=ui.add(crate::theme::field(&mut self.new_name).hint_text(crate::theme::hint("feature/energy-control")).char_limit(256)).changed();
                        // Evaluate below as well so feedback follows this frame's keystroke.
                        let problem=if changed {name_problem(&self.new_name,branches)}else{name_error};
                        if let Some(problem)=problem {if self.new_name.is_empty(){ui.weak(problem);}else{ui.colored_label(crate::theme::error(),problem);}}
                        else {ui.label(crate::i18n::tr("Branch name is available in this snapshot. Git checks it again before creation."));}
                        ui.weak(crate::i18n::tr("Your new branch starts with the same project files and commit as the current branch.")).on_hover_text(crate::i18n::tr("Names are checked without changing their case or trimming spaces. Names differing only by case are reserved for portable projects."));
                    }
                    else {
                        ui.add(crate::theme::field(&mut self.query).hint_text(crate::theme::hint(crate::i18n::tr("Search local branches or commit IDs…"))).desired_width(ui.available_width()).char_limit(256));
                        let matching:Vec<_>=branches.iter().filter(|b|matches_query(b,&self.query)).collect();
                        ui.weak(crate::i18n::format("{} of {} local branches", &[&(matching.len()).to_string(), &(branches.len()).to_string()]));
                        egui::ScrollArea::vertical().id_salt("local-branches-list").max_height(220.).show_rows(ui,ui.spacing().interact_size.y,matching.len(),|ui,range|{
                            for index in range {
                                let branch=matching[index];
                                ui.horizontal(|ui|{
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                        if ui.small_button(&branch.id[..12]).on_hover_text(crate::i18n::tr("Copy full commit ID")).clicked(){ui.ctx().copy_text(branch.id.clone());}
                                        let current=branch.name==info.branch;
                                        let used=review.worktrees.as_ref().ok().and_then(|listed|local_worktrees::location(listed,&branch.name));
                                        let label=if current {format!("{} (current)",branch.name)}else if used.is_some(){format!("{} (in use)",branch.name)}else{branch.name.clone()};
                                        if ui.add_enabled(!current&&!busy,egui::Button::new(egui::RichText::new(label)).selected(self.selected==branch.name).min_size(egui::vec2(ui.available_width(),ui.spacing().interact_size.y)).truncate()).on_hover_text(&branch.name).clicked(){self.selected=branch.name.clone();self.files=None;self.file_query.clear();}
                                    });
                                });
                            }
                        });
                        if matching.is_empty(){ui.label(crate::i18n::tr("No local branches match this search."));}
                    }
                    let selection=if self.create {info.head.clone().map(|id|(self.new_name.clone(),id))}else{branches.iter().find(|b|b.name==self.selected).map(|b|(b.name.clone(),b.id.clone()))};
                    if let Some((name,id))=selection {
                        ui.separator();ui.strong(if self.create {format!("Create: {name}")}else{format!("Selected: {name}")});
                        ui.horizontal(|ui|{ui.weak(crate::i18n::tr("Starting commit"));if ui.small_button(&id[..12]).on_hover_text(format!("{id}\nCopy full commit ID")).clicked(){ui.ctx().copy_text(id.clone());}});
                        let workspace_blocked=if self.create {false}else{match &review.worktrees {
                            Ok(listed)=>if let Some(path)=local_worktrees::location(listed,&name){
                                ui.colored_label(crate::theme::error(),crate::i18n::tr("This branch is open in another worktree. Comparison is available; switching is blocked."));
                                ui.label(path);
                                if ui.small_button(crate::i18n::tr("Copy worktree path")).clicked(){ui.ctx().copy_text(path.to_owned());}
                                true
                            }else{false},
                            Err(error)=>{ui.colored_label(crate::theme::error(),crate::i18n::tr("Worktree status unavailable. Refresh branches and checks before switching.")).on_hover_text(error);true}
                        }};

                        if !self.create {ui.weak(crate::i18n::tr("Compare uses committed snapshots: Before = current branch; After = selected branch. Unsaved and uncommitted changes are excluded."));}
                        if !self.create && ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Compare ST / FBD / LD…"))).clicked(){self.comparison=Some((info.clone(),id.clone(),name.clone(),info.relative.clone()));}

                        if !self.create {
                            if ui.add_enabled(!busy&&self.files_receiver.is_none(),egui::Button::new(crate::i18n::tr("Review branch…"))).clicked(){review_files=Some((info.clone(),id.clone(),name.clone()));}
                            #[cfg(debug_assertions)]
                            if std::env::args().any(|a|a=="--preview-git-branches")&&self.files.is_none()&&self.files_receiver.is_none(){review_files=Some((info.clone(),id.clone(),name.clone()));}
                            if self.files_receiver.is_some(){ui.spinner();ui.label(crate::i18n::tr("Reviewing branch history, files and switch checks…"));}
                            if let Some(result)=&self.files {match result {
                                Ok(files) if files.name==name&&files.target==id=>{
                                    ui.separator();
                                    let title=ui.heading(crate::i18n::tr("What changes on this branch?"));
                                    if files_loaded {title.scroll_to_me(Some(egui::Align::Min));}
                                    ui.horizontal_wrapped(|ui|{
                                        ui.strong(format!("{} → {}",files.info.branch,files.name));
                                        if ui.small_button(crate::i18n::tr("Copy review")).on_hover_text(crate::i18n::tr("Copy captured commits, switch checks and every changed file, including files hidden by search")).clicked(){ui.ctx().copy_text(files.report(unsaved));}
                                    });
                                    ui.weak(crate::i18n::tr("Compares committed versions. Local edits are excluded. Switching opens the selected branch without merging histories."));
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::tr("Switch readiness"));
                                        let mut blocked=false;
                                        if unsaved {blocked=true;ui.colored_label(crate::theme::error(),crate::i18n::tr("Save your editor changes before switching."));}
                                        if let Some(problem)=&files.local_problem {blocked=true;ui.colored_label(crate::theme::error(),problem);}
                                        if let Some(problem)=&files.switch_problem {blocked=true;ui.colored_label(crate::theme::error(),problem);}
                                        if !blocked {ui.label(crate::i18n::tr("Captured checks passed. Checks run again when you switch."));}
                                    });
                                    let baseline=format!("Current {} @ {} → selected {} @ {}",files.info.branch,files.info.head.as_deref().unwrap_or(""),files.name,files.target);
                                    ui.collapsing("Commit history and version details",|ui|{
                                        ui.label(&baseline);
                                        match &files.relation {
                                            Ok(relation)=>{ui.strong(relation.summary());relation.show_commits(ui,&baseline);},
                                            Err(error)=>{ui.weak(crate::i18n::tr("History relationship unavailable")).on_hover_text(error);}
                                        }
                                    });
                                    ui.strong(crate::i18n::format("Changed files ({})", &[&(files.files.len()).to_string()]));
                                    ui.horizontal_wrapped(|ui|{
                                        for (code,label) in [("A","Added"),("M","Modified"),("D","Deleted"),("T","Type changed")] {
                                            let count=files.files.iter().filter(|(status,_)|status==code).count();
                                            if count>0 {ui.label(format!("{label}: {count}"));}
                                        }
                                    });
                                    ui.weak(crate::i18n::tr("Before = current branch · After = selected branch")).on_hover_text(crate::i18n::tr("All repository files are included. Renames appear as deletion/addition."));
                                    ui.add(crate::theme::field(&mut self.file_query).hint_text(crate::theme::hint(crate::i18n::tr("Find a changed file…"))).desired_width(ui.available_width()).char_limit(256));
                                    let query=self.file_query.to_lowercase();
                                    let matching:Vec<_>=files.files.iter().filter(|(_,p)|query.split_whitespace().all(|word|p.to_lowercase().contains(word))).collect();
                                    ui.weak(crate::i18n::format("{} matching files", &[&(matching.len()).to_string()]));
                                    egui::ScrollArea::vertical().id_salt("local-branch-files").max_height(210.).show_rows(ui,ui.spacing().interact_size.y,matching.len(),|ui,range|{
                                        for index in range {let (status,path)=matching[index];ui.horizontal(|ui|{
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                                                if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Compare"))).clicked(){self.comparison=Some((files.info.clone(),files.target.clone(),files.name.clone(),PathBuf::from(path)));}
                                                ui.label(match status.as_str(){"A"=>"Added","M"=>"Modified","D"=>"Deleted","T"=>"Type changed",_=>status.as_str()});
                                                ui.add(egui::Label::new(path.replace(['\r','\n']," ↵ ")).truncate()).on_hover_text(path).context_menu(|ui|{if ui.button(crate::i18n::tr("Copy relative path")).clicked(){ui.ctx().copy_text(path.clone());procerion_ui::menu::close(ui);}});
                                            });
                                        });}
                                    });
                                },Err(error)=>{ui.colored_label(crate::theme::error(),error);},_=>{}
                            }}
                        }
                        let target_blocked=self.files.as_ref().and_then(|result|result.as_ref().ok()).is_some_and(|files|files.name==name&&files.target==id&&(files.switch_problem.is_some()||files.local_problem.is_some()));
                        if ui.add_enabled(!busy&&!unsaved&&!target_blocked&&!workspace_blocked&&review.blocker.is_none()&&!name.trim().is_empty()&&(!self.create || name_problem(&name,branches).is_none()),egui::Button::new(if self.create{"Create branch, switch and reload project"}else{"Switch branch and reload project"})).clicked(){request=Some(UpdateRequest{path:self.path.clone().unwrap(),expected:info.clone(),target:id,branch:Some((name,self.create))});}
                    }
                },Some(Err(e))=>{ui.label(e);},None=>{ui.spinner();ui.label(crate::i18n::tr("Loading local branches…"));}
            }
            ui.separator();
            ui.collapsing("What happens when switching?",|ui|{
                ui.label(crate::i18n::tr("Switching changes the whole repository and reloads this project. Editors are locked while files change. Save your project first; staged, modified and untracked files must be resolved before switching."));
                ui.weak(crate::i18n::tr("No fetch, push, automatic tracking, reset, stash or deployment. Local checkout hooks are skipped; submodules are not supported. Branches open in another worktree can be compared, but cannot be switched to here. Checks run again before switching."));
            });
        });
        self.opened = open;
        if let Some((info, target, name)) = review_files {
            if let Some(path) = self.path.clone() {
                self.files = None;
                self.file_query.clear();
                let (tx, rx) = mpsc::channel();
                self.files_receiver = Some(rx);
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(changed_files(&path, &info, &target, &name));
                    ctx.request_repaint();
                });
            }
        }
        if let Some(info) = refresh {
            if let Some(path) = self.path.clone() {
                self.begin(ctx, &path, &info);
            }
        }
        if request.is_some() {
            self.pending = request;
            self.opened = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn review_file_report_preserves_all_paths_and_counts_with_escaped_line_breaks() {
        let files = vec![
            ("A".into(), "Nytt/Øst.st".into()),
            ("M".into(), "line\nbreak.st".into()),
            ("D".into(), "old.st".into()),
            ("T".into(), "changed.st".into()),
            ("X".into(), "other.st".into()),
        ];
        let report = file_summary(&files);
        assert!(report.contains("All captured changed files: 5"));
        assert!(report.contains("Added: 1; Modified: 1; Deleted: 1; Type changed: 1; Other: 1"));
        assert!(report.contains("Øst.st"));
        assert!(report.contains("line\\nbreak.st"));
        assert!(!report.contains("line\nbreak.st"));
    }

    #[test]
    fn new_branch_feedback_rejects_invalid_names_and_path_or_case_collisions() {
        let branches = vec![
            Branch {
                name: "Main".into(),
                id: "a".repeat(40),
            },
            Branch {
                name: "feature/energy".into(),
                id: "b".repeat(40),
            },
        ];
        for name in [
            "",
            "HEAD",
            "@",
            "-new",
            "bad name",
            "bad\tname",
            "bad\nname",
            "bad\u{7f}name",
            "a..b",
            "a@{b",
            "a.",
            "/a",
            "a/",
            "a//b",
            ".a",
            "a/.b",
            "a.lock",
            "a/b.lock",
            "a~b",
            "a^b",
            "a:b",
            "a?b",
            "a*b",
            "a[b",
            "a\\b",
            "main",
            "MAIN",
            "Main/new",
            "feature",
            "FEATURE/ENERGY/new",
        ] {
            assert!(name_problem(name, &branches).is_some(), "accepted {name:?}");
        }
        for name in [
            "fix-123",
            "feature/price",
            "Øst/anlegg",
            "release/1.2.3",
            "a@b",
            "a_b",
        ] {
            assert!(name_problem(name, &branches).is_none(), "rejected {name:?}");
        }
    }

    #[test]
    fn branch_search_matches_all_words_case_insensitively_and_keeps_ids_searchable() {
        let branch = Branch {
            name: "feature/Øst-anlegg".into(),
            id: "a123456789abcdef0123456789abcdef0123456789".into(),
        };
        assert!(matches_query(&branch, "ØST feature"));
        assert!(matches_query(&branch, "anlegg A123"));
        assert!(matches_query(&branch, "  "));
        assert!(!matches_query(&branch, "feature other"));
    }

    #[test]
    #[ignore = "requires installed Git; uses only an isolated temporary repository"]
    fn local_branch_switch_preserves_changes_and_rejects_stale_or_unsafe_targets() {
        let root = std::env::temp_dir().join(format!(
            "procerion-branch-test-{}-{}",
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
                if self.0.parent() == Some(std::env::temp_dir().as_path())
                    && self
                        .0
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("procerion-branch-test-")
                {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let _cleanup = Cleanup(root.clone());
        let local = |args: &[&str]| {
            let mut cmd = git(&root);
            cmd.args(args);
            checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
        };
        local(&["init", "-b", "main"]);
        local(&["config", "user.name", "Branch Test"]);
        local(&["config", "user.email", "branch@example.test"]);
        let project = root.join("Demo.procerion");
        std::fs::write(&project, "main project").unwrap();
        std::fs::write(root.join(".gitignore"), "ignored.txt\n").unwrap();
        local(&["add", "."]);
        local(&["commit", "-m", "initial"]);
        local(&["switch", "-c", "feature"]);
        std::fs::write(&project, "feature project").unwrap();
        std::fs::write(root.join("ignored.txt"), "tracked on feature").unwrap();
        local(&["add", "-f", "ignored.txt"]);
        local(&["add", "Demo.procerion"]);
        local(&["commit", "-m", "feature"]);
        let feature = text(local(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        local(&["switch", "main"]);
        let expected = inspect(&project).unwrap().unwrap();
        assert!(read(&project, &expected).unwrap().blocker.is_none());
        std::fs::write(&project, "unsaved on disk").unwrap();
        let reviewed = read(&project, &expected).unwrap();
        assert!(reviewed.blocker.as_deref().unwrap().contains("modified"));
        assert!(reviewed.branches.iter().any(|b| b.name == "feature"));
        assert!(apply(&project, &expected, &feature, "feature", false)
            .unwrap_err()
            .contains("modified"));
        assert_eq!(
            std::fs::read_to_string(&project).unwrap(),
            "unsaved on disk"
        );
        std::fs::write(&project, "main project").unwrap();
        std::fs::write(root.join("ignored.txt"), "keep ignored").unwrap();
        assert!(apply(&project, &expected, &feature, "feature", false).is_err());
        assert_eq!(
            std::fs::read_to_string(root.join("ignored.txt")).unwrap(),
            "keep ignored"
        );
        assert_eq!(
            current_branch(&root, Instant::now() + Duration::from_secs(5)).unwrap(),
            "refs/heads/main"
        );
        std::fs::remove_file(root.join("ignored.txt")).unwrap();
        local(&["branch", "missing-project"]);
        local(&["switch", "missing-project"]);
        local(&["rm", "Demo.procerion"]);
        local(&["commit", "-m", "remove project"]);
        let missing = text(local(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        local(&["switch", "main"]);
        let review = changed_files(&project, &expected, &missing, "missing-project").unwrap();
        assert!(review
            .switch_problem
            .as_deref()
            .unwrap()
            .contains("regular project"));
        assert!(review
            .files
            .contains(&("D".into(), "Demo.procerion".into())));
        assert!(
            apply(&project, &expected, &missing, "missing-project", false)
                .unwrap_err()
                .contains("regular project")
        );
        local(&["switch", "-c", "with-submodule"]);
        local(&[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{feature},Modules/Test"),
        ]);
        local(&["commit", "-m", "submodule fixture"]);
        let submodule = text(local(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        local(&["switch", "main"]);
        let review = changed_files(&project, &expected, &submodule, "with-submodule").unwrap();
        assert!(review
            .switch_problem
            .as_deref()
            .unwrap()
            .contains("submodules"));
        assert!(
            apply(&project, &expected, &submodule, "with-submodule", false)
                .unwrap_err()
                .contains("submodules")
        );
        assert!(apply(&project, &expected, &feature, "@{-1}", false).is_err());
        apply(&project, &expected, &feature, "feature", false).unwrap();
        assert_eq!(
            std::fs::read_to_string(&project).unwrap(),
            "feature project"
        );
        assert!(apply(&project, &expected, &feature, "feature", false)
            .unwrap_err()
            .contains("changed"));
        let fresh = inspect(&project).unwrap().unwrap();
        apply(&project, &fresh, &feature, "demo/new-branch", true).unwrap();
        assert_eq!(
            current_branch(&root, Instant::now() + Duration::from_secs(5)).unwrap(),
            "refs/heads/demo/new-branch"
        );
        assert_eq!(
            head(&root, Instant::now() + Duration::from_secs(5))
                .unwrap()
                .as_deref(),
            Some(feature.as_str())
        );
        let fresh = inspect(&project).unwrap().unwrap();
        assert!(apply(&project, &fresh, &feature, "feature", true)
            .unwrap_err()
            .contains("already exist"));
        local(&["switch", "main"]);
        let fresh = inspect(&project).unwrap().unwrap();
        let git_dir = root.join(".git");
        std::fs::write(git_dir.join("MERGE_HEAD"), format!("{feature}\n")).unwrap();
        assert!(read(&project, &fresh)
            .unwrap()
            .blocker
            .unwrap()
            .contains("ongoing"));
        assert!(apply(&project, &fresh, &feature, "feature", false)
            .unwrap_err()
            .contains("ongoing"));
        std::fs::remove_file(git_dir.join("MERGE_HEAD")).unwrap();
        let linked = root.join(".git-linked");
        local(&["worktree", "add", linked.to_str().unwrap(), "feature"]);
        // Ignore this test-only linked checkout in the main worktree.
        std::fs::write(git_dir.join("info/exclude"), ".git-linked/\n").unwrap();
        let overview = read(&project, &fresh).unwrap();
        let occupied =
            local_worktrees::location(overview.worktrees.as_ref().unwrap(), "feature").unwrap();
        assert!(occupied.contains(".git-linked"));
        let review = changed_files(&project, &fresh, &feature, "feature").unwrap();
        assert!(review
            .switch_problem
            .as_deref()
            .unwrap()
            .contains("another worktree"));
        assert!(review
            .switch_problem
            .as_deref()
            .unwrap()
            .contains(".git-linked"));
        assert!(apply(&project, &fresh, &feature, "feature", false)
            .unwrap_err()
            .contains("another worktree"));
        assert_eq!(std::fs::read_to_string(&project).unwrap(), "main project");
        local(&["worktree", "remove", linked.to_str().unwrap()]);
    }
}
#[cfg(test)]
mod comparison_tests {
    use super::*;
    #[test]
    #[ignore = "requires installed Git; compares snapshots in an isolated temporary repository"]
    fn local_branch_comparison_reads_commits_without_touching_dirty_files_or_refs() {
        let root = std::env::temp_dir().join(format!(
            "procerion-compare-local-{}-{}",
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
                if self.0.parent() == Some(std::env::temp_dir().as_path())
                    && self
                        .0
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("procerion-compare-local-")
                {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let _cleanup = Cleanup(root.clone());
        let local = |args: &[&str]| {
            let mut cmd = git(&root);
            cmd.args(args);
            checked(run(cmd, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
        };
        local(&["init", "-b", "main"]);
        local(&["config", "user.name", "Compare Test"]);
        local(&["config", "user.email", "compare@example.test"]);
        local(&["config", "commit.gpgSign", "false"]);
        let path = root.join("Demo.procerion");
        let mut studio = crate::Studio::new();
        for (name, language) in [
            ("Fbd", crate::objects::Language::Fbd),
            ("Ladder", crate::objects::Language::Ld),
        ] {
            studio
                .add_object(crate::objects::Request {
                    owner: None,
                    name: name.into(),
                    kind: crate::objects::Kind::Program,
                    language,
                    return_type: "BOOL".into(),
                })
                .unwrap();
        }
        studio.objects[0].fbd.document = crate::networks::Document::demo();
        let before = studio.project_text().unwrap();
        std::fs::write(&path, &before).unwrap();
        local(&["add", "."]);
        local(&["commit", "-m", "before"]);
        local(&["switch", "-c", "feature"]);
        studio.objects[0].fbd.document.networks[0].graph.blocks[1].name = "Changed FBD".into();
        studio.objects[1].ladder.rungs[0].branches[0].contacts[0].normally_closed = true;
        let mut target: toml::Value = toml::from_str(&studio.project_text().unwrap()).unwrap();
        target["main"] = toml::Value::String(
            "PROGRAM Main\nVAR Enabled:BOOL; END_VAR\nEnabled:=TRUE;\nEND_PROGRAM".into(),
        );
        std::fs::write(&path, toml::to_string(&target).unwrap()).unwrap();
        std::fs::write(root.join("Notes.txt"), "Selected branch documentation").unwrap();
        local(&["add", "."]);
        local(&["commit", "-m", "after"]);
        let target_id = text(local(&["rev-parse", "HEAD"]))
            .unwrap()
            .trim()
            .to_owned();
        local(&["switch", "main"]);
        let info = inspect(&path).unwrap().unwrap();
        let dirty = format!("{before}\n# working-tree-only\n");
        std::fs::write(&path, &dirty).unwrap();
        let index = local(&["ls-files", "--stage", "-z"]);
        let refs = local(&["show-ref"]);
        let files = changed_files(&path, &info, &target_id, "feature").unwrap();
        let report = files.report(true);
        assert!(report.contains(&target_id));
        assert!(report.contains(info.head.as_deref().unwrap()));
        assert!(report.contains("Notes.txt"));
        assert!(report.contains("Editor has unsaved changes at copy time: true"));
        assert!(report.contains("modified or untracked"));

        assert!(files.switch_problem.is_none());
        let relation = files.relation.as_ref().unwrap();
        assert_eq!(
            (relation.ahead, relation.behind, relation.common_ancestor),
            (0, 1, true)
        );
        assert_eq!(relation.commits.as_ref().unwrap().1[0].subject, "after");
        assert!(files.files.contains(&("M".into(), "Demo.procerion".into())));
        assert!(files.files.contains(&("A".into(), "Notes.txt".into())));
        let raw =
            compare_file(&path, &info, &target_id, "feature", Path::new("Notes.txt")).unwrap();
        assert!(raw.patch.contains("Selected branch documentation"));
        assert!(raw.sources.is_none());
        assert!(!root.join("Notes.txt").exists());
        let diff = compare(&path, &info, &target_id, "feature").unwrap();
        assert!(diff.description.contains("After = selected branch commit"));
        assert!(diff.description.contains("Before = local commit"));
        assert!(diff
            .baseline_label
            .as_ref()
            .unwrap()
            .contains("→ feature @"));
        assert!(diff.patch.contains("Enabled:=TRUE"));
        assert!(!diff.patch.contains("working-tree-only"));
        assert!(!diff.sources.as_ref().unwrap().as_ref().unwrap().is_empty());
        assert_eq!(diff.diagrams.as_ref().unwrap().as_ref().unwrap().len(), 2);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), dirty);
        assert_eq!(local(&["show-ref"]), refs);
        assert_eq!(local(&["ls-files", "--stage", "-z"]), index);
        local(&[
            "update-ref",
            "refs/heads/feature",
            info.head.as_deref().unwrap(),
        ]);
        assert!(compare(&path, &info, &target_id, "feature")
            .unwrap_err()
            .contains("changed"));
        local(&["update-ref", "refs/heads/feature", &target_id]);
        std::fs::write(&path, &before).unwrap();
        std::fs::write(root.join("Local.txt"), "Local change").unwrap();
        local(&["add", "."]);
        local(&["commit", "-m", "local side"]);
        let divergent = inspect(&path).unwrap().unwrap();
        let files = changed_files(&path, &divergent, &target_id, "feature").unwrap();
        let relation = files.relation.as_ref().unwrap();
        assert_eq!(
            (relation.ahead, relation.behind, relation.common_ancestor),
            (1, 1, true)
        );
        assert!(relation.summary().contains("Diverged"));
        let (current, compared) = relation.commits.as_ref().unwrap();
        assert_eq!(current[0].subject, "local side");
        assert_eq!(compared[0].subject, "after");
        let report = files.report(false);
        assert!(report.contains("Diverged"));
        assert!(report.contains("local side"));
        assert!(report.contains("Current-only commits"));
        assert!(report.contains("Compared-only commits"));
        assert!(report.contains("Captured local change / Git operation check: Passed"));
    }
}
