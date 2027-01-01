//! Bounded Git inspection and explicit local commits for the saved project file.
mod branch_status;
mod changes;
mod diagram_compare;
mod history;
mod incoming_compare;
mod local_branches;
mod local_worktrees;
mod overview;
pub(crate) mod package;
mod push_check;
mod remote;
mod remote_branches;
mod remote_push;
mod review_report;
mod setup_compare;
mod source_compare;
mod tracking;
mod update_review;
mod versions;
use eframe::egui;
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};
#[derive(Clone, Debug)]
struct Commit {
    id: String,
    date: String,
    subject: String,
}
#[derive(Clone, Debug)]
struct Inspection {
    root: PathBuf,
    relative: PathBuf,
    branch: String,
    upstream: Option<(String, String)>,
    head: Option<String>,
    tracked: bool,
    status: String,
    history: Vec<Commit>,
    file_sha256: String,
    index_entry: Vec<u8>,
    author_name: String,
    author_email: String,
    remotes: Vec<(String, String)>,
    remote_branches: Result<Vec<remote_branches::Branch>, String>,
}
#[derive(Debug)]
struct Diff {
    diagrams: Option<Result<Vec<diagram_compare::Change>, String>>,
    sources: Option<Result<Vec<source_compare::Change>, String>>,
    setup: Option<Result<Vec<setup_compare::Change>, String>>,
    new_file: bool,
    baseline_label: Option<String>,
    versions: (String, String),
    branch_status: Option<Result<branch_status::Relation, String>>,
    description: String,
    base: String,
    patch: String,
    lines: Vec<(String, bool)>,
}
fn comparison_id(ctx: &egui::Context, key: impl egui::AsIdSalt) -> egui::Id {
    comparison_scope(ctx, egui::Id::unique(key))
}
fn comparison_scope(ctx: &egui::Context, id: egui::Id) -> egui::Id {
    let generation = ctx.data(|data| {
        data.get_temp::<u64>(egui::Id::unique("git-comparison-generation"))
            .unwrap_or(0)
    });
    if generation == 0 {
        id
    } else {
        id.with(generation)
    }
}
#[derive(Clone)]
struct CopyNotice {
    message: &'static str,
    copied_at: Instant,
}
fn copy_comparison(ctx: &egui::Context, text: String, message: &'static str) {
    ctx.copy_text(text);
    let id = comparison_id(ctx, "copy-feedback");
    ctx.data_mut(|data| {
        data.insert_temp(
            id,
            CopyNotice {
                message,
                copied_at: Instant::now(),
            },
        )
    });
    ctx.request_repaint();
}
fn show_copy_feedback(ui: &mut egui::Ui) {
    #[cfg(debug_assertions)]
    if std::env::args().any(|arg| arg == "--preview-copy-feedback") {
        ui.colored_label(crate::theme::success(), crate::i18n::tr("Value copied"));
        return;
    }
    let id = comparison_id(ui.ctx(), "copy-feedback");
    let notice = ui.ctx().data_mut(|data| data.get_temp::<CopyNotice>(id));
    if let Some(notice) = notice {
        let elapsed = notice.copied_at.elapsed();
        if elapsed < Duration::from_secs(3) {
            ui.colored_label(crate::theme::success(), notice.message);
            ui.ctx()
                .request_repaint_after(Duration::from_secs(3) - elapsed);
        } else {
            ui.ctx().data_mut(|data| data.remove::<CopyNotice>(id));
        }
    }
}
fn preferred_comparison_view(diff: &Diff) -> u8 {
    if diff
        .sources
        .as_ref()
        .is_some_and(|s| s.as_ref().is_ok_and(|s| !s.is_empty()))
    {
        return 0;
    }
    if let Some(Ok(diagrams)) = &diff.diagrams {
        if diagram_compare::language_count(diagrams, diagram_compare::Lang::Fbd) > 0 {
            return 1;
        }
        if diagram_compare::language_count(diagrams, diagram_compare::Lang::Ld) > 0 {
            return 2;
        }
        if diagram_compare::language_count(diagrams, diagram_compare::Lang::Sfc) > 0 {
            return 5;
        }
    }
    if diff
        .setup
        .as_ref()
        .is_some_and(|s| s.as_ref().is_ok_and(|s| !s.is_empty()))
    {
        return 3;
    }
    if matches!(diff.sources, Some(Err(_))) {
        return 0;
    }
    if matches!(diff.diagrams, Some(Err(_))) {
        return 1;
    }
    if matches!(diff.setup, Some(Err(_))) {
        return 3;
    }
    4
}
fn comparison_tab_label<T>(
    label: &str,
    snapshot: &Option<Result<Vec<T>, String>>,
    count: impl FnOnce(&[T]) -> usize,
) -> String {
    match snapshot {
        Some(Ok(items)) => format!("{label} ({})", count(items)),
        Some(Err(_)) => format!("{label} (!)"),
        None => format!("{label} (?)"),
    }
}
pub(super) struct UpdateRequest {
    path: PathBuf,
    expected: Inspection,
    target: String,
    branch: Option<(String, bool)>,
}
impl UpdateRequest {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    pub(super) fn apply(self) -> Result<String, String> {
        if let Some((name, create)) = self.branch {
            local_branches::apply(&self.path, &self.expected, &self.target, &name, create)
        } else {
            update_review::apply(&self.path, &self.expected, &self.target)
        }
    }
}
#[derive(Default, PartialEq, Clone, Copy)]
enum GitTab {
    #[default]
    Overview,
    Changes,
    History,
    Repository,
}
#[derive(Default, PartialEq, Clone, Copy)]
enum ServerPage {
    #[default]
    Sync,
    Setup,
}

enum Action {
    Initialize,
    Stage(Inspection, bool),
    Commit(Inspection),
    CommitStaged(Inspection),
    Identity(Inspection, String, String),
    Remote(Inspection, String, String),
    RemoteUrl(Inspection, String, String),
    RemoteProbe(Inspection, String),
    RemoteRemove(Inspection, String),
    RemoteFetch(Inspection, String),
    CheckPush(Inspection, String, String),
    Push(Inspection, String, String, bool),
    Track(Inspection, String),
}
type HighlightReceiver = (
    usize,
    mpsc::Receiver<Result<source_compare::Highlight, String>>,
);
#[derive(Default)]
pub(super) struct Panel {
    opened: bool,
    comparison_open: bool,
    review_export: review_report::Exporter,
    comparison_view_pending: bool,
    auto_compare: bool,
    tab: GitTab,
    server_page: ServerPage,
    commit_staged: bool,
    history_limit: usize,
    file_history: history::Panel,
    message: String,
    author_name: String,
    author_email: String,
    identity_root: Option<PathBuf>,
    remote_name: String,
    remote_url: String,
    remote_edit: Option<(Inspection, String, String)>,
    remote_checks: remote::Checks,
    remote_remove: Option<(Inspection, String)>,
    remote_fetch: Option<(Inspection, String)>,
    remote_push_check: Option<(Inspection, String, String)>,
    remote_push: Option<(Inspection, String, String, bool)>,
    remote_branch_query: String,
    tracking_target: String,
    update_review: update_review::Panel,
    local_branches: local_branches::Panel,
    overview: overview::Panel,
    action_receiver: Option<mpsc::Receiver<Result<String, String>>>,
    action_result: Option<Result<String, String>>,
    path: Option<PathBuf>,
    receiver: Option<mpsc::Receiver<Result<Option<Inspection>, String>>>,
    result: Option<Result<Option<Inspection>, String>>,
    diff_receiver: Option<mpsc::Receiver<Result<Diff, String>>>,
    diff: Option<Result<Diff, String>>,
    highlight_receiver: Option<HighlightReceiver>,
    highlighted: Option<(usize, Result<source_compare::Highlight, String>)>,
    /// Versions (Studio 0.999.265): the text box for a new version is open.
    composing: bool,
    compose_focus: bool,
    /// A version to save once the project has been saved and inspected again.
    pending_commit: Option<String>,
    /// Advanced is opened on the next frame (Connect a server).
    open_advanced: bool,
    syncing: bool,
    sync_receiver: Option<mpsc::Receiver<Result<versions::Synced, String>>>,
    synced: Option<versions::Synced>,
    /// A fast-forward from Synchronize, for Studio to apply.
    versions_update: Option<UpdateRequest>,
    copy_receiver: Option<mpsc::Receiver<Result<(PathBuf, String), String>>>,
    /// A version written to a temporary file, for Studio to open as a new project.
    open_copy: Option<(PathBuf, String)>,
}
impl Panel {
    /// A version to open as a new, unsaved project: the temporary file and its name.
    pub(super) fn take_open_copy(&mut self) -> Option<(PathBuf, String)> {
        self.open_copy.take()
    }
    fn start_sync(&mut self) {
        let (Some(path), Some(Ok(Some(info)))) = (self.path.clone(), &self.result) else {
            return;
        };
        let info = info.clone();
        self.action_result = None;
        self.synced = None;
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new().name("project-versions-sync".into()).spawn(move || {
            let _ = sender.send(versions::synchronize(&path, &info));
        }) {
            Ok(_) => {
                self.syncing = true;
                self.sync_receiver = Some(receiver);
            }
            Err(error) => self.action_result = Some(Err(error.to_string())),
        }
    }
    fn start_copy(&mut self, commit: Commit) {
        let Some(Ok(Some(info))) = &self.result else {
            return;
        };
        let info = info.clone();
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new().name("project-versions-copy".into()).spawn(move || {
            let _ = sender.send(versions::copy_of(&info, &commit));
        }) {
            Ok(_) => self.copy_receiver = Some(receiver),
            Err(error) => self.action_result = Some(Err(error.to_string())),
        }
    }
    pub(super) fn take_update_request(&mut self) -> Option<UpdateRequest> {
        self.versions_update
            .take()
            .or_else(|| self.update_review.take_request())
            .or_else(|| self.local_branches.pending.take())
    }
    pub(super) fn update_finished(&mut self, path: Option<&Path>, result: Result<String, String>) {
        self.path = path.map(Path::to_owned);
        self.action_result = Some(result);
        self.refresh();
    }
    pub(super) fn is_open(&self) -> bool {
        self.opened
    }
    pub(super) fn save_finished(&mut self, path: Option<&Path>, result: Result<(), String>) {
        match result {
            Ok(()) => {
                self.path = path.map(Path::to_owned);
                self.action_result = Some(Ok(
                    "Project saved. Git status refreshed; review changes before committing.".into(),
                ));
                self.refresh();
            }
            Err(error) => {
                self.pending_commit = None;
                self.action_result = Some(Err(error));
            }
        }
    }
    pub(super) fn open_comparison(&mut self, path: Option<&Path>) {
        self.open(path);
        self.auto_compare = true;
    }
    pub(super) fn open(&mut self, path: Option<&Path>) {
        if self.path.as_deref() != path {
            self.history_limit = 5;
            self.file_history = history::Panel::default();
            self.remote_edit = None;
            self.remote_remove = None;
            self.remote_fetch = None;
            self.remote_push_check = None;
            self.remote_push = None;
        }
        self.opened = true;
        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--preview-git-history") {
            self.tab = GitTab::History;
        }

        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--preview-git-changes") {
            self.tab = GitTab::Changes;
        }
        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--preview-git-server") {
            self.tab = GitTab::Repository;
            self.server_page = ServerPage::Sync;
        }
        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--preview-git-settings") {
            self.tab = GitTab::Repository;
            self.server_page = ServerPage::Setup;
        }
        self.path = path.map(Path::to_owned);
        self.refresh();
        #[cfg(debug_assertions)]
        if std::env::args().any(|arg| arg == "--preview-git-comparison") {
            self.auto_compare = true;
        }
    }
    fn start_action(&mut self, action: Action) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.remote_checks.cancel_pending();
        if let Action::RemoteProbe(info, name) = &action {
            if let Some((_, url)) = info.remotes.iter().find(|(n, _)| n == name) {
                self.remote_checks.begin(&info.root, name, url);
            }
        }
        let message = self.message.clone();
        self.action_result = None;
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("project-git-write".into())
            .spawn(move || {
                let result = match action {
                    Action::Commit(info) => commit_file(&path, &info, &message),
                    Action::CommitStaged(info) => commit_staged(&path, &info, &message),
                    Action::Initialize => initialize(&path),
                    Action::Stage(info, stage) => stage_file(&path, &info, stage),
                    Action::Remote(info, name, url) => remote::add(&path, &info, &name, &url),
                    Action::RemoteUrl(info, name, url) => {
                        remote::replace_url(&path, &info, &name, &url)
                    }
                    Action::RemoteProbe(info, name) => remote::probe(&path, &info, &name),
                    Action::RemoteRemove(info, name) => {
                        remote::remove_connection(&path, &info, &name)
                    }
                    Action::RemoteFetch(info, name) => remote::fetch(&path, &info, &name),
                    Action::CheckPush(info, name, branch) => {
                        push_check::check(&path, &info, &name, &branch)
                    }
                    Action::Push(info, name, branch, fetch_after) => {
                        remote_push::push(&path, &info, &name, &branch, fetch_after)
                    }
                    Action::Track(info, target) => tracking::set(&path, &info, &target),
                    Action::Identity(info, name, email) => {
                        save_identity(&path, &info, &name, &email)
                    }
                };
                let _ = sender.send(result);
            }) {
            Ok(_) => self.action_receiver = Some(receiver),
            Err(e) => {
                let result = Err(e.to_string());
                self.remote_checks.finish(&result);
                self.action_result = Some(result);
            }
        }
    }
    fn refresh(&mut self) {
        self.overview.invalidate();
        self.auto_compare = false;
        self.result = None;
        self.receiver = None;
        self.diff_receiver = None;
        self.diff = None;
        self.comparison_open = false;
        self.comparison_view_pending = false;
        self.highlight_receiver = None;
        self.highlighted = None;
        let Some(path) = self.path.clone() else {
            return;
        };
        let history_limit = self.history_limit.clamp(5, 100);
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("project-git".into())
            .spawn(move || {
                let _ = sender.send(inspect_history(&path, history_limit));
            }) {
            Ok(_) => self.receiver = Some(receiver),
            Err(error) => {
                self.result = Some(Err(format!("Could not start Git inspection: {error}")))
            }
        }
    }
    fn begin_diff(&mut self, info: Inspection, base: Option<String>, index: Option<bool>) {
        self.begin_diff_target(info, base, index, None);
    }
    fn begin_remote_diff(&mut self, info: Inspection, branch: remote_branches::Branch) {
        self.begin_diff_target(info, Some(branch.id.clone()), None, Some(branch));
    }
    fn begin_diff_target(
        &mut self,
        info: Inspection,
        base: Option<String>,
        index: Option<bool>,
        branch: Option<remote_branches::Branch>,
    ) {
        self.diff = None;
        self.comparison_open = false;
        self.comparison_view_pending = false;
        self.highlight_receiver = None;
        self.highlighted = None;
        let Some(path) = self.path.clone() else {
            return;
        };
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("project-diff".into())
            .spawn(move || {
                let result = if let Some(branch) = branch {
                    compare_cached_branch(&path, &info, &branch)
                } else {
                    match index {
                        Some(staged) => compare_index(&path, &info, staged),
                        None => compare_at(&path, &info, base.as_deref()),
                    }
                };
                let result = result.and_then(|mut diff| {
                    enrich_sources(&path, &info, index, &mut diff)?;
                    Ok(diff)
                });
                let _ = sender.send(result);
            }) {
            Ok(_) => self.diff_receiver = Some(receiver),
            Err(error) => self.diff = Some(Err(format!("Could not start diff: {error}"))),
        }
    }
    /// Compare with the PLC: the project copy that went with the running program (before) against
    /// the project in Studio now, unsaved changes included (after), in the same comparison window
    /// as the versions. Needs no Git; the text lines come from `git diff --no-index` when Git is
    /// there.
    pub(super) fn compare_with_plc(
        &mut self,
        path: Option<&Path>,
        plc: String,
        now: String,
        program: String,
    ) {
        self.open(path);
        self.highlight_receiver = None;
        self.highlighted = None;
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("plc-diff".into())
            .spawn(move || {
                let _ = sender.send(Ok(compare_texts(&plc, &now, &program)));
            }) {
            Ok(_) => self.diff_receiver = Some(receiver),
            Err(error) => self.diff = Some(Err(format!("Could not start the comparison: {error}"))),
        }
    }
    /// Waits for the comparison that was started: (versions, number of changed sources).
    #[cfg(test)]
    pub(super) fn wait_comparison_for_test(&mut self) -> Result<((String, String), usize), String> {
        let receiver = self.diff_receiver.take().ok_or("no comparison started")?;
        let diff = receiver.recv_timeout(Duration::from_secs(30)).map_err(|e| e.to_string())??;
        let sources = match &diff.sources {
            Some(Ok(changes)) => changes.len(),
            Some(Err(error)) => return Err(error.clone()),
            None => 0,
        };
        Ok((diff.versions.clone(), sources))
    }
    fn begin_incoming_diff(
        &mut self,
        ctx: &egui::Context,
        info: Inspection,
        target: String,
        file: PathBuf,
        local_branch: Option<String>,
    ) {
        self.diff = None;
        self.comparison_open = false;
        self.comparison_view_pending = false;
        self.highlight_receiver = None;
        self.highlighted = None;
        ctx.data_mut(|data| {
            data.insert_temp(
                egui::Id::unique("project-git-diff-view"),
                incoming_compare::project_file(&file),
            );
            data.insert_temp(egui::Id::unique("project-git-diagram-view"), 0_u8);
            data.insert_temp(egui::Id::unique("project-git-setup-view"), false);
        });
        let Some(path) = self.path.clone() else {
            return;
        };
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("git-incoming-diff".into())
            .spawn(move || {
                let result = if let Some(name) = local_branch {
                    local_branches::compare_file(&path, &info, &target, &name, &file)
                } else {
                    incoming_compare::compare_file(&path, &info, &target, &file)
                };
                let _ = tx.send(result);
            }) {
            Ok(_) => self.diff_receiver = Some(rx),
            Err(_) => self.diff = Some(Err("Could not start incoming comparison.".into())),
        }
    }
    fn begin_highlight(&mut self, index: usize) {
        let Some(Ok(diff)) = &self.diff else {
            return;
        };
        let Some(Ok(changes)) = &diff.sources else {
            return;
        };
        let Some(change) = changes.get(index) else {
            return;
        };
        let (before, after) = change.texts();
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("project-source-lines".into())
            .spawn(move || {
                let _ = sender.send(source_compare::highlight(&before, &after));
            }) {
            Ok(_) => self.highlight_receiver = Some((index, receiver)),
            Err(error) => self.highlighted = Some((index, Err(error.to_string()))),
        }
    }
    fn diff_ui(&mut self, ui: &mut egui::Ui, content_bottom: f32) -> Option<usize> {
        if self.diff_receiver.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::tr("Comparing project snapshots…"));
            });
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
        match &self.diff {
            Some(Ok(diff)) => {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(if diff.new_file {
                        crate::i18n::tr("New saved file")
                    } else {
                        "Project file changes"
                    });
                    if ui.button(crate::i18n::tr("Copy review summary")).on_hover_text(crate::i18n::tr("Copy versions and every changed ST source, FBD/LD network and setup section, including items hidden by search. The raw patch is copied separately with Copy diff.")).clicked(){copy_comparison(ui.ctx(),review_report::text(diff),crate::i18n::tr("Review summary copied"));}
                    if ui.button(crate::i18n::tr("Copy diff")).clicked() {
                        copy_comparison(ui.ctx(),diff.patch.clone(),"Diff copied");
                    }
                    self.review_export.controls(ui,diff);
                    show_copy_feedback(ui);
                });
                self.review_export.status(ui);
                egui::Frame::group(ui.style())
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(crate::i18n::tr("Before"));
                            // The labels stay English in the diff (and the saved report); fixed
                            // ones are translated here.
                            ui.label(crate::i18n::tr(&diff.versions.0));
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.strong(crate::i18n::tr("After"));
                            ui.label(crate::i18n::tr(&diff.versions.1));
                        });
                    })
                    .response
                    .on_hover_text(crate::i18n::tr(&diff.description));
                if let Some(label) = &diff.baseline_label {
                    ui.add(egui::Label::new(label).truncate())
                        .on_hover_text(label);
                }
                if let Some(status) = &diff.branch_status {
                    match status {
                        Ok(relation) => {
                            ui.label(relation.summary()).on_hover_text(crate::i18n::tr("Commit counts compare captured local HEAD with the cached remote commit using available local history. Uncommitted saved-file changes are shown separately below. This is not a live server check."));
                            relation.show_commits(
                                ui,
                                diff.baseline_label
                                    .as_deref()
                                    .unwrap_or(crate::i18n::tr("Captured remote comparison")),
                            );
                        }
                        Err(error) => {
                            ui.weak(crate::i18n::tr("Commit history status unavailable"))
                                .on_hover_text(error);
                        }
                    }
                }
                ui.collapsing(crate::i18n::tr("Comparison details"), |ui| {
                    ui.label(crate::i18n::format("Base: {}", &[crate::i18n::tr(&diff.base)]));
                    ui.weak(crate::i18n::tr(&diff.description));
                    ui.weak(crate::i18n::tr("Captured project versions. Refresh Git status after saving or changing the repository."));
                    ui.weak(crate::i18n::tr("Long lines are shortened only in this view; Copy diff preserves the full patch."));
                });
                let view_id = egui::Id::unique("project-git-diff-view");
                let mut source_view = ui
                    .ctx()
                    .data_mut(|data| data.get_temp::<bool>(view_id).unwrap_or(true));
                let diagram_id = egui::Id::unique("project-git-diagram-view");
                let mut diagram_view = ui
                    .ctx()
                    .data_mut(|d| d.get_temp::<u8>(diagram_id).unwrap_or(0));
                #[cfg(debug_assertions)]
                if std::env::args().any(|a| a == "--preview-capture") {
                    let args: Vec<_> = std::env::args().collect();
                    if let Some(pair) = args.windows(2).find(|a| a[0] == "--preview-compare") {
                        diagram_view = match pair[1].as_str() {
                            "fbd" => 1,
                            "ld" => 2,
                            "sfc" => 5,
                            _ => 0,
                        };
                    }
                }
                let setup_id = egui::Id::unique("project-git-setup-view");
                let mut setup_view = ui
                    .ctx()
                    .data_mut(|data| data.get_temp::<bool>(setup_id).unwrap_or(false));
                let sources_label =
                    comparison_tab_label(crate::i18n::tr("ST sources"), &diff.sources, |items| items.len());
                let fbd_label = comparison_tab_label(crate::i18n::tr("FBD-diagrammer"), &diff.diagrams, |items| {
                    diagram_compare::language_count(items, diagram_compare::Lang::Fbd)
                });
                let ld_label = comparison_tab_label(crate::i18n::tr("LD-diagrammer"), &diff.diagrams, |items| {
                    diagram_compare::language_count(items, diagram_compare::Lang::Ld)
                });
                let sfc_label = comparison_tab_label(crate::i18n::tr("SFC-diagrammer"), &diff.diagrams, |items| {
                    diagram_compare::language_count(items, diagram_compare::Lang::Sfc)
                });
                let setup_label =
                    comparison_tab_label(crate::i18n::tr("Project setup"), &diff.setup, |items| items.len());
                ui.weak(crate::i18n::tr("Changed items by view")).on_hover_text(crate::i18n::tr("Counts show changed sources, diagram networks and setup sections. ! means analysis failed; ? means unavailable. Raw file contains the complete Git patch."));
                #[cfg(debug_assertions)]
                if std::env::args().any(|arg| arg == "--preview-raw-diff") {
                    diagram_view = 0;
                    setup_view = false;
                    source_view = false;
                }
                ui.horizontal_wrapped(|ui| {
                    for (value, label) in [
                        (0, sources_label.as_str()),
                        (1, fbd_label.as_str()),
                        (2, ld_label.as_str()),
                        (5, sfc_label.as_str()),
                        (3, setup_label.as_str()),
                        (4, crate::i18n::tr("Råfil")),
                    ] {
                        let selected = if diagram_view != 0 {
                            diagram_view
                        } else if setup_view {
                            3
                        } else if source_view {
                            0
                        } else {
                            4
                        };
                        if crate::theme::panel_tab(ui, selected == value, label).clicked() {
                            diagram_view = if matches!(value, 1 | 2 | 5) { value } else { 0 };
                            setup_view = value == 3;
                            source_view = value == 0;
                        }
                    }
                });
                ui.separator();
                ui.ctx().data_mut(|data| {
                    data.insert_temp(setup_id, setup_view);
                    data.insert_temp(view_id, source_view);
                });
                ui.ctx()
                    .data_mut(|d| d.insert_temp(diagram_id, diagram_view));
                if diagram_view != 0 {
                    match &diff.diagrams {
                        Some(Ok(changes)) => diagram_compare::show(ui, changes, match diagram_view {
                            1 => diagram_compare::Lang::Fbd,
                            5 => diagram_compare::Lang::Sfc,
                            _ => diagram_compare::Lang::Ld,
                        }),
                        Some(Err(error)) => {
                            ui.colored_label(crate::theme::error(), error);
                            ui.label(crate::i18n::tr("Raw file comparison remains available."));
                        }
                        None => {
                            ui.label(crate::i18n::tr("Diagram snapshots are unavailable."));
                        }
                    }
                    return None;
                }
                if setup_view {
                    match &diff.setup {
                        Some(Ok(changes)) => setup_compare::show(ui, changes),
                        Some(Err(error)) => {
                            ui.label(error);
                        }
                        None => {
                            ui.label(
                                crate::i18n::tr("Project setup snapshots are not available for this comparison."),
                            );
                        }
                    }
                    return None;
                }
                ui.ctx()
                    .data_mut(|data| data.insert_temp(view_id, source_view));
                if source_view {
                    match &diff.sources {
                        Some(Ok(changes)) => {
                            return source_compare::show(
                                ui,
                                changes,
                                content_bottom,
                                self.highlighted
                                    .as_ref()
                                    .map(|(index, result)| (*index, result)),
                                self.highlight_receiver.as_ref().map(|(index, _)| *index),
                            );
                        }
                        Some(Err(error)) => {
                            ui.label(error);
                            ui.weak(crate::i18n::tr("Raw file remains available for this comparison."));
                        }
                        None => {
                            ui.weak(crate::i18n::tr("Source snapshots are not available for this comparison."));
                        }
                    }
                    return None;
                }
                if diff.patch.is_empty() {
                    ui.label(crate::i18n::tr("Git reports no differences for this comparison."));
                } else {
                    let added = diff
                        .lines
                        .iter()
                        .filter(|(line, in_hunk)| *in_hunk && line.starts_with('+'))
                        .count();
                    let removed = diff
                        .lines
                        .iter()
                        .filter(|(line, in_hunk)| *in_hunk && line.starts_with('-'))
                        .count();
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            crate::theme::success(),
                            crate::i18n::format("+ Added lines: {}", &[&added.to_string()]),
                        );
                        ui.colored_label(
                            crate::theme::error(),
                            crate::i18n::format("− Removed lines: {}", &[&removed.to_string()]),
                        );
                        ui.weak(crate::i18n::tr("Unmarked lines provide context."));
                    });
                    let height = ui.text_style_height(&egui::TextStyle::Monospace);
                    egui::ScrollArea::both()
                        .id_salt(comparison_id(ui.ctx(), "project-git-diff"))
                        .max_height((content_bottom - ui.cursor().top() - 20.).clamp(80., 650.))
                        .show_rows(ui, height, diff.lines.len(), |ui, range| {
                            for (line, in_hunk) in &diff.lines[range] {
                                let color = if !in_hunk
                                    && (line.starts_with("+++") || line.starts_with("---"))
                                {
                                    crate::theme::info()
                                } else if *in_hunk && line.starts_with('+') {
                                    crate::theme::success()
                                } else if *in_hunk && line.starts_with('-') {
                                    crate::theme::error()
                                } else if line.starts_with("@@") {
                                    crate::theme::info()
                                } else {
                                    ui.visuals().text_color()
                                };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(line).monospace().color(color),
                                    )
                                    .wrap_mode(egui::TextWrapMode::Extend),
                                );
                            }
                        });
                }
            }
            Some(Err(error)) => {
                ui.colored_label(crate::theme::error(), error);
            }
            None => {}
        }
        None
    }
    fn poll(&mut self) {
        if let Some(receiver) = &self.sync_receiver {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Synchronization stopped. Refresh to inspect its outcome.".into())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.sync_receiver = None;
                self.syncing = false;
                match result {
                    Ok(versions::Synced::Done(message)) => self.action_result = Some(Ok(message)),
                    Ok(versions::Synced::Update(request, message)) => {
                        self.action_result = Some(Ok(message));
                        self.versions_update = Some(request);
                    }
                    Ok(diverged) => self.synced = Some(diverged),
                    Err(error) => self.action_result = Some(Err(error)),
                }
                self.refresh();
            }
        }
        if let Some(receiver) = &self.copy_receiver {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err("Reading the version stopped.".into())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.copy_receiver = None;
                match result {
                    Ok(copy) => self.open_copy = Some(copy),
                    Err(error) => self.action_result = Some(Err(error)),
                }
            }
        }
        if let Some((index, receiver)) = &self.highlight_receiver {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Source line comparison stopped unexpectedly".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.highlighted = Some((*index, result));
                self.highlight_receiver = None;
            }
        }
        if let Some(receiver) = &self.action_receiver {
            let result = match receiver.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(
                    "Git action stopped. Refresh to inspect its outcome.".into(),
                )),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.action_receiver = None;
                self.remote_checks.finish(&result);
                self.action_result = Some(result);
                self.refresh();
            }
        }
        if let Some(receiver) = &self.receiver {
            let result = match receiver.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Git inspection stopped unexpectedly".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.receiver = None;
                if let Ok(Some(info)) = &result {
                    self.remote_checks.sync(&info.root, &info.remotes);
                    if self.identity_root.as_ref() != Some(&info.root) {
                        self.identity_root = Some(info.root.clone());
                        self.remote_name = "origin".into();
                        self.remote_url.clear();
                        self.remote_branch_query.clear();
                        self.tracking_target.clear();
                        self.remote_edit = None;
                        self.remote_remove = None;
                        self.remote_fetch = None;
                        self.remote_push_check = None;
                        self.remote_push = None;
                        self.author_name = info.author_name.clone();
                        self.author_email = info.author_email.clone();
                    }
                }
                self.result = Some(result);
                if let (Some(message), Some(Ok(Some(info)))) = (self.pending_commit.take(), &self.result) {
                    let info = info.clone();
                    self.message = message;
                    self.start_action(Action::Commit(info));
                }
            }
        }
        if let Some(receiver) = &self.diff_receiver {
            let result = match receiver.try_recv() {
                Ok(value) => Some(value),
                Err(mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Diff worker stopped unexpectedly".into()))
                }
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.diff_receiver = None;
                self.comparison_open = result.is_ok();
                self.comparison_view_pending = result.is_ok();
                self.diff = Some(result);
            }
        }
    }
    pub(super) fn show(&mut self, ctx: &egui::Context, path: Option<&Path>, unsaved: bool) -> bool {
        if !self.opened {
            return false;
        }
        if self.action_receiver.is_some() && self.path.as_deref() != path {
            ctx.request_repaint_after(Duration::from_millis(100));
            self.poll();
            return false;
        }
        if self.path.as_deref() != path {
            self.action_result = None;
            self.message.clear();
            self.path = path.map(Path::to_owned);
            self.receiver = None;
            self.result = None;
            self.diff_receiver = None;
            self.diff = None;
            self.comparison_open = false;
            self.comparison_view_pending = false;
            self.highlight_receiver = None;
            self.highlighted = None;
            self.tab = GitTab::Overview;
            self.history_limit = 5;
            self.file_history = history::Panel::default();
        }
        self.poll();
        if self.comparison_view_pending {
            self.comparison_view_pending = false;
            if let Some(Ok(diff)) = &self.diff {
                let view = preferred_comparison_view(diff);
                ctx.data_mut(|data| {
                    let generation = egui::Id::unique("git-comparison-generation");
                    let next = data
                        .get_temp::<u64>(generation)
                        .unwrap_or(0)
                        .saturating_add(1);
                    data.insert_temp(generation, next);
                    data.insert_temp(egui::Id::unique("project-git-diff-view"), view == 0);
                    data.insert_temp(
                        egui::Id::unique("project-git-diagram-view"),
                        if matches!(view, 1 | 2 | 5) { view } else { 0u8 },
                    );
                    data.insert_temp(egui::Id::unique("project-git-setup-view"), view == 3);
                });
            }
        }
        if self.auto_compare && self.receiver.is_none() {
            self.auto_compare = false;
            if let Some(Ok(Some(info))) = &self.result {
                if info.status != "!!" {
                    self.begin_diff(info.clone(), None, None);
                }
            }
        }
        let mut opened = self.opened;
        let mut request_diff = None;
        let mut request_remote_diff = None;
        let mut request_action = None;
        let mut request_save = false;
        let mut request_more = false;
        let mut request_highlight = None;
        let busy = self.action_receiver.is_some()
            || self.update_review.is_busy()
            || self.local_branches.is_busy();
        let mut versions_intent = None;
        egui::Window::new(crate::i18n::tr("Versions")).id(egui::Id::unique("project-git-status")).open(&mut opened)
            .default_width(780.).default_height(720.).show(ctx,|ui| {
                ui.style_mut().wrap_mode=Some(egui::TextWrapMode::Wrap);
                ui.horizontal_wrapped(|ui| {
                    if let Some(path)=&self.path {
                        ui.strong(path.file_name().unwrap_or_default().to_string_lossy()).on_hover_text(readable_path(path));
                    }else{ui.label(crate::i18n::tr("Save the project to use version control."));}
                    if ui.add_enabled(self.path.is_some()&&self.receiver.is_none()&&!busy,egui::Button::new(crate::i18n::tr("Refresh"))).clicked(){self.refresh();}
                    if self.receiver.is_some() || busy {ui.spinner();ui.label(if busy {crate::i18n::tr("Applying Git action…")}else{"Reading status…"});ctx.request_repaint_after(Duration::from_millis(100));}
                });
                if self.diff_receiver.is_some() {
                    ui.horizontal(|ui|{ui.spinner();ui.label(crate::i18n::tr("Preparing project comparison…"));});ctx.request_repaint_after(Duration::from_millis(100));
                } else if let Some(Ok(diff))=&self.diff {
                    ui.horizontal_wrapped(|ui|{
                        ui.label(match &diff.sources {Some(Ok(sources))=>crate::i18n::format("Comparison ready · {} changed sources", &[&(sources.len()).to_string()]),_=>"Comparison ready".into()});
                        if ui.button(crate::i18n::tr("Open comparison")).clicked(){self.comparison_open=true;}
                    });
                }else if let Some(Err(error))=&self.diff {ui.colored_label(crate::theme::error(),error);}
                ui.separator();
                egui::ScrollArea::vertical().id_salt("project-git-body").show(ui,|ui| {
                    let current = match &self.result { Some(Ok(Some(info))) => Some(info.clone()), _ => None };
                    if let Some(owned) = current {
                        let info = &owned;
                        versions_intent = self.versions_ui(ui, info, unsaved, busy || self.diff_receiver.is_some() || self.syncing);
                        ui.add_space(14.0);
                        let open = std::mem::take(&mut self.open_advanced).then_some(true);
                        egui::CollapsingHeader::new(crate::i18n::tr("Advanced (Git)")).id_salt("versions-advanced").open(open).show(ui, |ui| {
                ui.weak(crate::i18n::tr("Branches, staging, the server connection, the commit author and the full history, with Git's own words."));
                if unsaved || self.path.is_none() {
                    egui::Frame::group(ui.style()).show(ui,|ui|{
                        ui.horizontal_wrapped(|ui|{
                            ui.colored_label(crate::theme::warning(),crate::i18n::tr("Editor has unsaved changes"));
                            if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Save project and refresh"))).clicked(){request_save=true;}
                        });
                        ui.label(crate::i18n::tr("Git comparisons and commits use the file on disk. Unsaved editor changes are excluded."));
                    });
                }else{ui.weak(crate::i18n::tr("No editor changes since the last save. Git uses the saved file on disk."));}
                if let Some(Ok(Some(info)))=&self.result {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::format("Branch: {}", &[&info.branch.to_string()]));
                        if let Some(head)=&info.head {
                            if ui.small_button(&head[..12]).on_hover_text(crate::i18n::tr("Copy full HEAD commit ID")).clicked(){ctx.copy_text(head.clone());}
                        }else{ui.weak(crate::i18n::tr("No commits yet"));}
                    });
                    #[cfg(debug_assertions)]
                    {
                        let preview=std::env::args().any(|a|a=="--preview-git-branches"||a=="--preview-git-create-branch");
                        let key=egui::Id::unique("git-branch-preview-opened");
                        if preview&&!ctx.data(|d|d.get_temp::<bool>(key).unwrap_or(false)) {
                            ctx.data_mut(|d|d.insert_temp(key,true));
                            self.local_branches.open_branch(ctx,self.path.as_deref().unwrap(),info,"energy-control");
                        }
                    }
                    ui.label(file_status(info)).on_hover_text(crate::i18n::format("Git status: {}\nStaged: {}\nSaved after staging: {}", &[&format!("{:?}", info.status), (index_status(&info.status,0)), (index_status(&info.status,1))]));
                }
                ui.horizontal_wrapped(|ui| {
                    for (tab,label) in [(GitTab::Overview,"Overview"),(GitTab::Changes,"Changes & commit"),(GitTab::History,"File history"),(GitTab::Repository,"Server & settings")] {
                        if crate::theme::panel_tab(ui,self.tab==tab,crate::i18n::tr(label)).clicked(){self.tab=tab;}
                    }
                });
                ui.separator();
                            match self.tab {
                            GitTab::Overview=>{
                                if let Some(path)=&self.path {if let Some(action)=self.overview.show(ui,path,info,busy||self.diff_receiver.is_some()) {match action {
                                    overview::Action::Changes=>self.tab=GitTab::Changes,
                                    overview::Action::Settings=>self.tab=GitTab::Repository,
                                    overview::Action::Branch(name)=>self.local_branches.open_branch(ui.ctx(),path,info,&name),
                                    overview::Action::Compare(commit)=>{let mut inspected=info.clone();let id=commit.id.clone();inspected.history.push(commit);request_diff=Some((inspected,Some(id),None));}
                                }}}
                            },
                            GitTab::Changes=>{
                                if let Some(intent)=changes::show(ui,info,busy,self.diff_receiver.is_none(),&mut self.message,&mut self.commit_staged){match intent{
                                    changes::Intent::Compare(index)=>request_diff=Some((info.clone(),None,index)),
                                    changes::Intent::Stage(staged)=>request_action=Some(Action::Stage(info.clone(),staged)),
                                    changes::Intent::Commit(staged)=>request_action=Some(if staged {Action::CommitStaged(info.clone())}else{Action::Commit(info.clone())}),
                                    changes::Intent::Author=>{self.tab=GitTab::Repository;self.server_page=ServerPage::Setup;},
                                }}
                            },
                            GitTab::History=>{
                                ui.heading(crate::i18n::tr("Project file history"));
                                let limit=self.history_limit.clamp(5,100);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(crate::i18n::format("Showing {} project commits", &[&(info.history.len()).to_string()]));
                                    if limit<100 && info.history.len()>=limit {
                                        if ui.add_enabled(!busy&&self.receiver.is_none(),egui::Button::new(crate::i18n::tr("Load older commits"))).clicked(){request_more=true;}
                                    }else if limit>=100&&info.history.len()>=100{ui.weak(crate::i18n::tr("History view limit: 100 commits."));}else{ui.weak(crate::i18n::tr("Beginning of history reached for this path."));}
                                });
                                if let Some(id)=self.file_history.show(ui,info,self.diff_receiver.is_none()&&!busy){request_diff=Some((info.clone(),Some(id),None));}

                            },
                            GitTab::Repository=>{
                                ui.heading(crate::i18n::tr("Server & synchronization"));
                                ui.horizontal_wrapped(|ui|{
                                    if crate::theme::panel_tab(ui,self.server_page==ServerPage::Sync,"Receive & share").clicked(){self.server_page=ServerPage::Sync;}
                                    if crate::theme::panel_tab(ui,self.server_page==ServerPage::Setup,"Connection settings").clicked(){self.server_page=ServerPage::Setup;}
                                });
                                ui.add_space(8.);
                                if self.server_page==ServerPage::Setup {
                                    ui.label(crate::i18n::format("Repository: {}", &[&(readable_path(&info.root)).to_string()]));
                                    ui.label(crate::i18n::format("Project file: {}", &[&(info.relative.display()).to_string()]));
                                    ui.weak(crate::i18n::tr("Configure server connections, the followed branch and the commit author for this repository."));
                                }else{ui.label(crate::i18n::tr("Receive project history from the server, review incoming versions, or share your local commits."));}
                                ui.separator();
                                if self.server_page==ServerPage::Sync {
                                ui.strong(crate::i18n::format("Local branch: {}", &[&info.branch.to_string()]));
                                if let Some(path)=&self.path {self.local_branches.button(ui,path,info,busy,unsaved);}
                                if let Some((remote,reference))=&info.upstream {ui.label(crate::i18n::format("Tracks: {}/{}", &[&remote.to_string(), (reference.strip_prefix("refs/heads/").unwrap_or(reference))]));}
                                else {ui.weak(crate::i18n::tr("No tracking branch configured for this local branch."));}

                                    if info.upstream.is_none(){ui.weak(crate::i18n::tr("Choose which server branch this local branch should follow before reviewing incoming updates."));if ui.small_button(crate::i18n::tr("Configure followed branch…")).clicked(){self.server_page=ServerPage::Setup;}}
                                    if let Some(path)=&self.path {self.update_review.button(ui,path,info,busy,unsaved);}
                                }
                                if self.server_page==ServerPage::Setup {
                                egui::CollapsingHeader::new(crate::i18n::tr("Choose followed server branch (tracking)")).show(ui,|ui|{
                                    ui.weak(crate::i18n::tr("Connect the current local branch to a fetched remote branch. Changes local Git configuration only; no checkout, merge or network access. Push still requires explicit review."));
                                    if let Ok(branches)=&info.remote_branches {
                                        egui::ComboBox::from_id_salt("tracking-target").selected_text(if self.tracking_target.is_empty(){"Select fetched branch…"}else{&self.tracking_target}).show_ui(ui,|ui|{
                                            for target in branches {
                                                if info.remotes.iter().any(|(name,_)|target.name.starts_with(&format!("{name}/"))){ui.selectable_value(&mut self.tracking_target,target.name.clone(),&target.name);}
                                            }
                                        });
                                        if ui.add_enabled(!busy&&info.head.is_some()&&!self.tracking_target.is_empty(),egui::Button::new(crate::i18n::tr("Set followed branch"))).clicked(){request_action=Some(Action::Track(info.clone(),self.tracking_target.clone()));}
                                        if branches.is_empty(){ui.weak(crate::i18n::tr("Fetch a remote first to make its branches available here."));}
                                    }
                                });
                                }
                                ui.separator();ui.strong(if self.server_page==ServerPage::Sync {crate::i18n::tr("Server connections")}else{"Connection addresses"});
                                if info.remotes.is_empty(){ui.weak(crate::i18n::tr("No server connection yet."));if self.server_page==ServerPage::Sync&&ui.button(crate::i18n::tr("Add a server connection…")).clicked(){self.server_page=ServerPage::Setup;}}
                                for (name,url) in &info.remotes {
                                    ui.push_id(("remote-card",name),|ui|{
                                        egui::Frame::group(ui.style()).show(ui,|ui|{
                                            ui.set_min_width((ui.available_width()-4.).max(0.));
                                            ui.horizontal_wrapped(|ui|{
                                                ui.strong(name);
                                                self.remote_checks.show(ui, &info.root, name, url);
                                            });
                                            ui.add(egui::Label::new(remote::display(url)).wrap());
                                            ui.horizontal_wrapped(|ui|{
                                                if self.server_page==ServerPage::Sync {
                                                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Receive history (Fetch)…"))).on_hover_text(crate::i18n::tr("Download branch history to review it. The project is updated only after a separate review and confirmation.")).clicked(){self.remote_fetch=Some((info.clone(),name.clone()));self.remote_edit=None;self.remote_remove=None;}
                                                    if ui.add_enabled(!busy&&info.head.is_some(),egui::Button::new(crate::i18n::tr("Share commits (Push)…"))).clicked(){self.remote_push=Some((info.clone(),name.clone(),tracking::default_target(info,name),true));self.remote_push_check=None;self.remote_fetch=None;self.remote_edit=None;self.remote_remove=None;}
                                                    ui.add_enabled_ui(!busy,|ui|{procerion_ui::menu::button(ui, crate::i18n::tr("More…"),|ui|{
                                                        if ui.button(crate::i18n::tr("Test connection")).clicked(){request_action=Some(Action::RemoteProbe(info.clone(),name.clone()));procerion_ui::menu::close(ui);}
                                                        if ui.add_enabled(info.head.is_some(),egui::Button::new(crate::i18n::tr("Check before sharing…"))).clicked(){self.remote_push_check=Some((info.clone(),name.clone(),tracking::default_target(info,name)));procerion_ui::menu::close(ui);}
                                                        if ui.button(crate::i18n::tr("Connection settings…")).clicked(){self.server_page=ServerPage::Setup;procerion_ui::menu::close(ui);}
                                                    });});
                                                }else{
                                                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Test connection"))).clicked(){request_action=Some(Action::RemoteProbe(info.clone(),name.clone()));}
                                                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Edit address…"))).clicked(){self.remote_edit=Some((info.clone(),name.clone(),String::new()));self.remote_remove=None;self.remote_fetch=None;}
                                                    if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Remove connection…"))).clicked(){self.remote_remove=Some((info.clone(),name.clone()));self.remote_edit=None;self.remote_fetch=None;}
                                                }
                                            });
                                        });
                                    });
                                }
                                let mut close_push=false;
                                if let Some((expected,name,branch,fetch_after))=&mut self.remote_push {
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::format("Push committed history to {}", &[&name.to_string()]));
                                        ui.label(crate::i18n::format("Repository: {}", &[&(readable_path(&expected.root)).to_string()]));
                                        if let Some((_,url))=expected.remotes.iter().find(|(n,_)|n==name){ui.label(crate::i18n::format("Destination: {}", &[&(remote::display(url)).to_string()]));}
                                        ui.label(crate::i18n::format("Commit to publish: {}", &[(expected.head.as_deref().unwrap_or("No commit"))]));
                                        ui.label(crate::i18n::tr("Target branch on server"));
                                        ui.add(crate::theme::field(branch).char_limit(256));
                                        ui.label(crate::i18n::tr("This publishes committed history for the whole repository, including other files in those commits. Unsaved, staged and uncommitted changes are excluded."));
                                        ui.weak(crate::i18n::tr("Normal push only: creates a branch or advances it by fast-forward. No force, tags, merge, deployment or upstream changes. Uses the destination above, not a separate push URL. Local pre-push and server hooks apply. Each network step has a 30-second limit."));
                                        ui.checkbox(fetch_after,crate::i18n::tr("Fetch remote history after successful push")).on_hover_text(crate::i18n::tr("Downloads branch references after confirmed push success so the branch list and comparison use an updated server snapshot. Does not merge or checkout."));
                                        let error=push_check::validate_branch(branch).err();
                                        if let Some(error)=&error{ui.weak(error);}
                                        ui.horizontal(|ui|{
                                            if ui.add_enabled(!busy&&error.is_none(),egui::Button::new(crate::i18n::tr("Push this commit"))).clicked(){request_action=Some(Action::Push(expected.clone(),name.clone(),branch.clone(),*fetch_after));close_push=true;}
                                            if ui.button(crate::i18n::tr("Cancel")).clicked(){close_push=true;}
                                        });
                                    });
                                }
                                if close_push{self.remote_push=None;}
                                let mut close_push_check=false;
                                if let Some((expected,name,branch))=&mut self.remote_push_check {
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::format("Check push to {}", &[&name.to_string()]));
                                        if let Some((_,url))=expected.remotes.iter().find(|(n,_)|n==name){ui.label(remote::display(url));}
                                        ui.label(crate::i18n::format("Local commit: {}", &[(expected.head.as_deref().unwrap_or("No commit"))]));
                                        ui.label(crate::i18n::tr("Target branch on server"));
                                        ui.add(crate::theme::field(branch).char_limit(256));
                                        ui.weak(crate::i18n::tr("Repository-wide committed history is checked. Unsaved, staged and uncommitted changes are excluded. This dry run does not upload commits or update server branches; server hooks and final acceptance are not tested. It does not use a separately configured push URL."));
                                        let error=push_check::validate_branch(branch).err();
                                        if let Some(error)=&error{ui.weak(error);}
                                        ui.horizontal(|ui|{
                                            if ui.add_enabled(!busy&&error.is_none(),egui::Button::new(crate::i18n::tr("Run push check"))).clicked(){request_action=Some(Action::CheckPush(expected.clone(),name.clone(),branch.clone()));close_push_check=true;}
                                            if ui.button(crate::i18n::tr("Cancel")).clicked(){close_push_check=true;}
                                        });
                                    });
                                }
                                if close_push_check{self.remote_push_check=None;}
                                let mut close_remote_fetch=false;
                                if let Some((expected,name))=&self.remote_fetch {
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::format("Fetch from {}", &[&name.to_string()]));
                                        if let Some((_,url))=expected.remotes.iter().find(|(n,_)|n==name){ui.label(remote::display(url));}
                                        ui.label(crate::i18n::format("Downloads branch history and updates refs/remotes/{}/*. Local branches, project files and staging are preserved.", &[&name.to_string()]));
                                        ui.weak(crate::i18n::tr("No merge, checkout, pruning, tag download, submodule update or push. Uses saved Git credentials; connection timeout applies."));
                                        ui.horizontal(|ui|{
                                            if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Fetch remote branches"))).clicked(){request_action=Some(Action::RemoteFetch(expected.clone(),name.clone()));close_remote_fetch=true;}
                                            if ui.button(crate::i18n::tr("Cancel")).clicked(){close_remote_fetch=true;}
                                        });
                                    });
                                }
                                if close_remote_fetch{self.remote_fetch=None;}
                                let mut close_remote_remove=false;
                                if let Some((expected,name))=&self.remote_remove {
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::format("Remove local connection: {}", &[&name.to_string()]));
                                        if let Some((_,url))=expected.remotes.iter().find(|(n,_)|n==name){ui.label(remote::display(url));}
                                        ui.label(crate::i18n::tr("This removes the local connection definition. History, local branches and cached remote references are retained. The repository on the server is unchanged."));
                                        ui.weak(crate::i18n::tr("Existing branch tracking settings are retained; reconnect or configure a new upstream before future network operations."));
                                        ui.horizontal(|ui|{
                                            if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Remove local connection"))).clicked(){request_action=Some(Action::RemoteRemove(expected.clone(),name.clone()));close_remote_remove=true;}
                                            if ui.button(crate::i18n::tr("Cancel")).clicked(){close_remote_remove=true;}
                                        });
                                    });
                                }
                                if close_remote_remove{self.remote_remove=None;}
                                let mut close_remote_edit=false;
                                if let Some((expected,name,url))=&mut self.remote_edit {
                                    egui::Frame::group(ui.style()).show(ui,|ui|{
                                        ui.strong(crate::i18n::format("Change URL for {}", &[&name.to_string()]));
                                        if let Some((_,old))=expected.remotes.iter().find(|(n,_)|n==name){ui.label(crate::i18n::format("Current: {}", &[&(remote::display(old)).to_string()]));}
                                        ui.label(crate::i18n::tr("New repository URL"));
                                        ui.add(crate::theme::field(url).desired_width(f32::INFINITY).char_limit(2048));
                                        ui.weak(crate::i18n::tr("Review the current and new address before applying. This changes local Git configuration only; no fetch, push or login is performed."));
                                        let error=remote::validate(name,url).err().or_else(||expected.remotes.iter().any(|(n,u)|n==name&&u==url.trim()).then(||"Enter a different repository URL.".into()));
                                        if !url.is_empty(){if let Some(error)=&error{ui.weak(error);}}
                                        ui.horizontal(|ui|{
                                            if ui.add_enabled(!busy&&error.is_none(),egui::Button::new(crate::i18n::tr("Apply URL change"))).clicked(){request_action=Some(Action::RemoteUrl(expected.clone(),name.clone(),url.clone()));close_remote_edit=true;}
                                            if ui.button(crate::i18n::tr("Cancel")).clicked(){close_remote_edit=true;}
                                        });
                                    });
                                }
                                if close_remote_edit{self.remote_edit=None;}

                                if self.server_page==ServerPage::Sync {
                                if let Some(branch)=remote_branches::show(ui,&info.remote_branches,&mut self.remote_branch_query,busy||self.diff_receiver.is_some(),info.tracked&&info.head.is_some()) {request_remote_diff=Some((info.clone(),branch));}
                                }
                                if self.server_page==ServerPage::Setup {
                                ui.separator();
                                egui::CollapsingHeader::new(crate::i18n::tr("+ Add server connection")).id_salt("add-git-remote").default_open(info.remotes.is_empty()).show(ui,|ui|{
                                if self.remote_name.is_empty(){self.remote_name="origin".into();}
                                ui.label(crate::i18n::tr("Connection name (for example origin)"));
                                ui.add(crate::theme::field(&mut self.remote_name).char_limit(64));
                                ui.label(crate::i18n::tr("Repository URL (HTTPS or SSH)"));
                                ui.add(crate::theme::field(&mut self.remote_url).desired_width(f32::INFINITY).char_limit(2048));
                                ui.weak(crate::i18n::tr("Adds a new remote locally. Existing remotes are preserved. No fetch, push or login is performed. Use your Git credential manager; do not put passwords or tokens in this field."));
                                let remote_error=remote::validate(&self.remote_name,&self.remote_url).err().or_else(|| info.remotes.iter().any(|(n,_)|n==self.remote_name.trim()).then(||"This remote name already exists.".into()));
                                if !self.remote_url.is_empty(){if let Some(error)=&remote_error{ui.weak(error);}}
                                if ui.add_enabled(!busy&&remote_error.is_none(),egui::Button::new(crate::i18n::tr("+ Add server connection"))).clicked(){request_action=Some(Action::Remote(info.clone(),self.remote_name.clone(),self.remote_url.clone()));}
                                });
                                ui.separator();ui.strong(crate::i18n::tr("Commit author"));
                                ui.label(crate::i18n::format("Effective author: {} <{}>", &[&info.author_name.to_string(), &info.author_email.to_string()]));
                                egui::CollapsingHeader::new(crate::i18n::tr("Edit commit author…")).id_salt("edit-git-author").default_open(info.author_name.is_empty()||info.author_email.is_empty()).show(ui,|ui|{
                                ui.label(crate::i18n::tr("Name"));ui.add(crate::theme::field(&mut self.author_name).desired_width(f32::INFINITY).char_limit(256));
                                ui.label(crate::i18n::tr("Email"));ui.add(crate::theme::field(&mut self.author_email).desired_width(f32::INFINITY).char_limit(256));
                                ui.weak(crate::i18n::tr("Save for this repository only. Global Git settings stay unchanged."));
                                if let Err(error)=validate_identity(&self.author_name,&self.author_email){ui.weak(error);}
                                if ui.add_enabled(!busy&&validate_identity(&self.author_name,&self.author_email).is_ok(),egui::Button::new(crate::i18n::tr("Save author for this repository"))).clicked(){request_action=Some(Action::Identity(info.clone(),self.author_name.clone(),self.author_email.clone()));}
                                });
                                }
                            },
                        }
                        });
                    } else {
                    match &self.result {
                        Some(Ok(None))=>{
                            ui.label(egui::RichText::new(crate::i18n::tr("The project has no version history yet.")).size(16.0).strong());
                            ui.label(crate::i18n::tr("A history is kept in the project folder on this PC. Nothing is sent to a server."));
                            ui.add_space(6.0);
                            if ui.add_enabled(!busy,egui::Button::new(crate::i18n::tr("Start a version history"))).clicked(){request_action=Some(Action::Initialize);}
                        },
                        Some(Err(error))=>{ui.colored_label(crate::theme::error(),error);},
                        None if self.path.is_none()=>{
                            ui.label(crate::i18n::tr("Save the project to keep versions of it."));
                            if ui.button(crate::i18n::tr("Save project…")).clicked(){request_save=true;}
                        },
                        None if self.receiver.is_none()=>{ui.label(crate::i18n::tr("Project changed. Refresh to inspect it."));},
                        _=>{},
                    }
                    }
                });
            });
        if let Some(intent) = versions_intent {
            match intent {
                versions::Intent::SaveThenCommit(message) => {
                    self.pending_commit = Some(message);
                    request_save = true;
                }
                versions::Intent::Commit(message) => {
                    self.message = message;
                    if let Some(Ok(Some(info))) = &self.result {
                        request_action = Some(Action::Commit(info.clone()));
                    }
                }
                versions::Intent::Identity(name, email) => {
                    if let Some(Ok(Some(info))) = &self.result {
                        request_action = Some(Action::Identity(info.clone(), name, email));
                    }
                }
                versions::Intent::Compare(base) => {
                    if let Some(Ok(Some(info))) = &self.result {
                        let mut inspected = info.clone();
                        if let Some(id) = &base {
                            if !inspected.history.iter().any(|c| &c.id == id) {
                                inspected.history.push(Commit { id: id.clone(), date: String::new(), subject: String::new() });
                            }
                        }
                        request_diff = Some((inspected, base, None));
                    }
                }
                versions::Intent::ServerCompare => {
                    if let Some(versions::Synced::Diverged { info, target, .. }) = self.synced.take() {
                        let file = info.relative.clone();
                        self.begin_incoming_diff(ctx, info, target, file, None);
                    }
                }
                versions::Intent::Synchronize => self.start_sync(),
                versions::Intent::Copy(commit) => self.start_copy(commit),
                versions::Intent::Server => {
                    self.open_advanced = true;
                    self.tab = GitTab::Repository;
                    self.server_page = ServerPage::Setup;
                }
                versions::Intent::More => request_more = true,
            }
        }
        self.update_review.show(
            ctx,
            self.path.as_deref(),
            unsaved,
            self.action_receiver.is_some()
                || self.receiver.is_some()
                || self.diff_receiver.is_some(),
        );
        self.local_branches.show(
            ctx,
            self.path.as_deref(),
            unsaved,
            self.action_receiver.is_some()
                || self.receiver.is_some()
                || self.diff_receiver.is_some()
                || self.update_review.is_busy(),
        );
        if let Some((info, target, name, file)) = self.local_branches.comparison.take() {
            self.begin_incoming_diff(ctx, info, target, file, Some(name));
        }
        if self.update_review.take_refresh() {
            self.refresh();
        }
        if let Some((info, target, file)) = self.update_review.take_compare() {
            self.begin_incoming_diff(ctx, info, target, file, None);
        }
        self.opened = opened;
        if request_save {
            return true;
        }
        if self.comparison_open
            && request_diff.is_none()
            && request_remote_diff.is_none()
            && !request_more
            && request_action.is_none()
        {
            let mut comparison_open = self.comparison_open;
            let bounds = crate::page::work_area(ctx).shrink(12.);
            let maximum = (bounds.size() - egui::vec2(20., 45.)).max(egui::vec2(160., 120.));
            egui::Window::new(crate::i18n::tr("Project comparison"))
                .id(egui::Id::unique("project-git-comparison-window"))
                .open(&mut comparison_open)
                .resizable(true)
                .default_pos(bounds.min)
                .constrain_to(bounds)
                .default_size(egui::vec2(1100., 900.).min(maximum))
                .min_size(egui::vec2(620., 300.).min(maximum))
                .max_size(maximum)
                .show(ctx, |ui| {
                    let content_height = ui.available_height();
                    egui::ScrollArea::vertical()
                        .id_salt(comparison_id(ctx, "project-comparison-overflow"))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let content_bottom = ui.cursor().top() + content_height;
                            request_highlight = self.diff_ui(ui, content_bottom);
                        });
                });
            self.comparison_open = comparison_open;
        }
        if request_more {
            self.history_limit = (self.history_limit.clamp(5, 100) + 5).min(100);
            self.refresh();
        }
        if let Some(action) = request_action {
            self.start_action(action);
        }
        if let Some((info, branch)) = request_remote_diff {
            self.begin_remote_diff(info, branch);
        }
        if let Some((info, base, index)) = request_diff {
            self.begin_diff(info, base, index);
        } else if let Some(index) = request_highlight {
            self.begin_highlight(index);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        false
    }
}
fn readable_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(unc) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned()
    }
}
fn commit_unavailable(info: &Inspection, message: &str, staged: bool) -> Option<&'static str> {
    if info.status == "!!" {
        return Some("Ignored files cannot be committed here.");
    }
    if info.status.contains('U') || matches!(info.status.as_str(), "AA" | "DD") {
        return Some("Resolve merge conflicts before committing.");
    }
    if staged && info.branch == "Detached HEAD" {
        return Some("Select a normal branch before committing a staged version.");
    }
    if staged && (!info.tracked || info.status.as_bytes().first().is_none_or(|ch| *ch == b' ')) {
        return Some("Stage the project file before committing its staged version.");
    }
    if !staged && info.tracked && info.status.is_empty() {
        return Some("No saved changes to commit. Edit and save the project first.");
    }
    if info.author_name.is_empty() || info.author_email.is_empty() {
        return Some("Set name and email in Server & settings before committing.");
    }
    if message.trim().is_empty() {
        return Some("Enter a commit message to continue.");
    }
    None
}
fn blob(root: &Path, id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Invalid source blob ID".into());
    }
    let mut command = git(root);
    command.args(["cat-file", "blob", id]);
    text(checked(run_limited(
        command,
        Instant::now() + Duration::from_secs(10),
        plc_studio::visu_project::MAX_PROJECT_BYTES as usize,
    )?)?)
}
fn revision_source(info: &Inspection, commit: &str) -> Result<Option<String>, String> {
    if !valid_id(commit) {
        return Err("Invalid source baseline commit".into());
    }
    let mut command = git(&info.root);
    command
        .args(["ls-tree", "-z", commit, "--"])
        .arg(info.relative.to_string_lossy().replace('\\', "/"));
    let bytes = checked(run(command, Instant::now() + Duration::from_secs(10))?)?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let record = bytes
        .split(|ch| *ch == 0)
        .find(|record| !record.is_empty())
        .ok_or("Missing source tree record")?;
    let header = record
        .split(|ch| *ch == b'\t')
        .next()
        .ok_or("Missing source tree header")?;
    let fields: Vec<_> = std::str::from_utf8(header)
        .map_err(|_| "Invalid source tree header")?
        .split(' ')
        .collect();
    if fields.len() != 3 || fields[1] != "blob" {
        return Err("Project baseline is not a regular source blob".into());
    }
    blob(&info.root, fields[2]).map(Some)
}
fn enrich_sources(
    path: &Path,
    info: &Inspection,
    index: Option<bool>,
    diff: &mut Diff,
) -> Result<(), String> {
    let verify = || -> Result<(), String> {
        let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
        if current.root != info.root
            || current.relative != info.relative
            || current.head != info.head
            || current.index_entry != info.index_entry
            || current.file_sha256 != info.file_sha256
            || current.status != info.status
        {
            return Err("Project file, HEAD or index changed while reading source snapshots. Refresh again.".into());
        }
        Ok(())
    };
    verify()?;
    let sources = (|| -> Result<Vec<source_compare::Change>, String> {
        let (before, after) = match index {
            Some(true) => {
                let before = match &info.head {
                    Some(head) => revision_source(info, head)?,
                    None => None,
                };
                let (_, id) = staged_object(&info.index_entry)?;
                (before, Some(blob(&info.root, &id)?))
            }
            Some(false) => {
                let (_, id) = staged_object(&info.index_entry)?;
                (
                    Some(blob(&info.root, &id)?),
                    Some(std::fs::read_to_string(path).map_err(|e| e.to_string())?),
                )
            }
            None => {
                let before = if diff.new_file {
                    None
                } else {
                    revision_source(info, &diff.base)?
                };
                (
                    before,
                    Some(std::fs::read_to_string(path).map_err(|e| e.to_string())?),
                )
            }
        };
        diff.diagrams = Some(diagram_compare::compare(
            before.as_deref(),
            after.as_deref(),
        ));
        diff.setup = Some(setup_compare::compare(before.as_deref(), after.as_deref()));
        source_compare::compare(before.as_deref(), after.as_deref())
    })();
    verify()?;
    diff.sources = Some(sources);
    Ok(())
}
fn config_value(root: &Path, key: &str, deadline: Instant) -> Result<String, String> {
    let mut command = git(root);
    command.args(["config", "--get", key]);
    let output = run(command, deadline)?;
    if output.code == 1 {
        return Ok(String::new());
    }
    Ok(text(checked(output)?)?.trim().to_owned())
}
fn validate_identity(name: &str, email: &str) -> Result<(), String> {
    for value in [name, email] {
        if value.trim().is_empty()
            || value.chars().count() > 256
            || value
                .chars()
                .any(|ch| ch.is_control() || matches!(ch, '<' | '>'))
        {
            return Err("Enter name and email without control characters or angle brackets (maximum 256 characters each).".into());
        }
    }
    let email = email.trim();
    let Some((local, domain)) = email.split_once('@') else {
        return Err("Enter an email address containing @.".into());
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || email.chars().any(char::is_whitespace)
    {
        return Err("Enter a valid author email address without spaces.".into());
    }
    Ok(())
}
fn save_identity(
    path: &Path,
    expected: &Inspection,
    name: &str,
    email: &str,
) -> Result<String, String> {
    validate_identity(name, email)?;
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.author_name != expected.author_name
        || current.author_email != expected.author_email
    {
        return Err(
            "Repository or author settings changed. Refresh before saving the author.".into(),
        );
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    for (key, value) in [("user.name", name.trim()), ("user.email", email.trim())] {
        let mut command = git(&current.root);
        command.args(["config", "--local", "--replace-all", key, value]);
        checked(run(command,deadline)?).map_err(|error|format!("{error}. Some local author settings may already have been saved; Refresh to inspect."))?;
    }
    Ok("Commit author saved for this repository. Global Git settings were not changed.".into())
}
fn initialize(path: &Path) -> Result<String, String> {
    hash(path)?;
    if inspect(path)?.is_some() {
        return Err("A repository now exists. Refresh before continuing.".into());
    }
    let directory = path.parent().ok_or("Missing project folder")?;
    let mut command = git(directory);
    command.args(["init", "--initial-branch=main"]);
    checked(run(command, Instant::now() + Duration::from_secs(10))?)?;
    Ok("Local repository created. Enter a message to make the first commit.".into())
}
struct TemporaryIndex(PathBuf);
impl TemporaryIndex {
    fn new() -> Result<Self, String> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_nanos();
        let directory = std::env::temp_dir().join(format!(
            "procerion-commit-index-{}-{stamp}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir(&directory).map_err(|e| e.to_string())?;
        Ok(Self(directory))
    }
    fn file(&self) -> PathBuf {
        self.0.join("index")
    }
}
impl Drop for TemporaryIndex {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.file());
        let _ = std::fs::remove_file(self.0.join("index.lock"));
        let _ = std::fs::remove_dir(&self.0);
    }
}
fn staged_object(entry: &[u8]) -> Result<(String, String), String> {
    let records: Vec<_> = entry
        .split(|ch| *ch == 0)
        .filter(|record| !record.is_empty())
        .collect();
    if records.len() != 1 {
        return Err("Choose one staged project file without conflicts.".into());
    }
    let header = records[0]
        .split(|ch| *ch == b'\t')
        .next()
        .ok_or("Missing staged file header")?;
    let header = std::str::from_utf8(header).map_err(|_| "Invalid staged file header")?;
    let parts: Vec<_> = header.split(' ').collect();
    if parts.len() != 3
        || !matches!(parts[0], "100644" | "100755")
        || !valid_id(parts[1])
        || parts[2] != "0"
    {
        return Err("A regular, conflict-free staged project file is required.".into());
    }
    Ok((parts[0].into(), parts[1].into()))
}
fn current_branch(root: &Path, deadline: Instant) -> Result<String, String> {
    let mut command = git(root);
    command.args(["symbolic-ref", "--quiet", "HEAD"]);
    let output = run(command, deadline)?;
    if output.code == 1 {
        return Err(
            "Commit staged file requires a normal branch. Detached HEAD is not supported.".into(),
        );
    }
    let branch = text(checked(output)?)?.trim().to_owned();
    if !branch.starts_with("refs/heads/") {
        return Err(
            "Commit staged file requires a normal branch. Detached HEAD is not supported.".into(),
        );
    }
    Ok(branch)
}
fn commit_staged(path: &Path, expected: &Inspection, message: &str) -> Result<String, String> {
    if message.trim().is_empty() || message.chars().count() > 2000 || message.contains('\0') {
        return Err("Enter a commit message of at most 2000 characters.".into());
    }
    let verify = || -> Result<(), String> {
        let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
        if current.root != expected.root
            || current.relative != expected.relative
            || current.head != expected.head
            || current.branch != expected.branch
            || current.file_sha256 != expected.file_sha256
            || current.index_entry != expected.index_entry
            || current.status != expected.status
        {
            return Err(
                "Project file, branch, HEAD or staging area changed. Refresh before committing."
                    .into(),
            );
        }
        if !current.tracked
            || current
                .status
                .as_bytes()
                .first()
                .is_none_or(|ch| *ch == b' ')
            || current.status.contains('U')
            || matches!(current.status.as_str(), "AA" | "DD" | "!!")
        {
            return Err("Stage the project file before committing its staged version.".into());
        }
        Ok(())
    };
    verify()?;
    let deadline = Instant::now() + Duration::from_secs(20);
    let root = &expected.root;
    let reference = current_branch(root, deadline)?;
    let mut directory = git(root);
    directory.args(["rev-parse", "--absolute-git-dir"]);
    let directory = PathBuf::from(text(checked(run(directory, deadline)?)?)?.trim());
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
    ] {
        if directory.join(state).exists() {
            return Err("Finish the current merge, rebase or cherry-pick before committing the staged project file.".into());
        }
    }
    let (mode, object) = staged_object(&expected.index_entry)?;
    let temporary = TemporaryIndex::new()?;
    let mut read = git(root);
    read.env("GIT_INDEX_FILE", temporary.file());
    read.arg("read-tree");
    if let Some(head) = &expected.head {
        read.arg(head);
    } else {
        read.arg("--empty");
    }
    checked(run(read, deadline)?)?;
    let relative = expected.relative.to_string_lossy().replace('\\', "/");
    let mut update = git(root);
    update.env("GIT_INDEX_FILE", temporary.file()).args([
        "update-index",
        "--add",
        "--cacheinfo",
        &mode,
        &object,
        &relative,
    ]);
    checked(run(update, deadline)?)?;
    let mut tree = git(root);
    tree.env("GIT_INDEX_FILE", temporary.file())
        .arg("write-tree");
    let tree = text(checked(run(tree, deadline)?)?)?.trim().to_owned();
    if !valid_id(&tree) {
        return Err("Invalid Git tree ID".into());
    }
    let mut commit = git(root);
    commit.args(["-c", "commit.gpgsign=false", "commit-tree", &tree]);
    if let Some(parent) = &expected.head {
        commit.args(["-p", parent]);
    }
    commit.args(["-m", message]);
    let id = text(checked(run(commit, deadline)?)?)?.trim().to_owned();
    if !valid_id(&id) {
        return Err("Invalid Git commit ID".into());
    }
    verify()?;
    if current_branch(root, deadline)? != reference {
        return Err("Branch changed. Refresh before committing.".into());
    }
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "sequencer",
    ] {
        if directory.join(state).exists() {
            return Err(
                "Repository operation started during preparation. Refresh after completing it."
                    .into(),
            );
        }
    }
    let old = expected
        .head
        .clone()
        .unwrap_or_else(|| "0".repeat(id.len()));
    let mut publish = git(root);
    publish.args([
        "update-ref",
        "-m",
        "Procerion: commit staged project file",
        &reference,
        &id,
        &old,
    ]);
    checked(run(publish, deadline)?).map_err(|error| {
        format!("{error}. Refresh to inspect whether the local commit was published.")
    })?;
    Ok(format!(
        "Staged project file committed locally: {}. Saved edits and other staged files were kept.",
        &id[..12]
    ))
}
fn stage_file(path: &Path, expected: &Inspection, stage: bool) -> Result<String, String> {
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.head != expected.head
        || current.file_sha256 != expected.file_sha256
        || current.index_entry != expected.index_entry
        || current.status != expected.status
    {
        return Err(
            "Project file, HEAD or staging area changed. Refresh before changing staging.".into(),
        );
    }
    if current.status == "!!"
        || current.status.contains('U')
        || matches!(current.status.as_str(), "AA" | "DD")
    {
        return Err("Ignored or conflicted project files cannot use these staging actions.".into());
    }
    if !stage && !current.tracked {
        return Err("This project file is not staged.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut command = git(&current.root);
    if stage {
        command.args(["add", "--"]);
    } else if let Some(head) = &current.head {
        command.args(["restore", "--staged", "--source", head, "--"]);
    } else {
        command.args(["rm", "--cached", "--force", "--"]);
    }
    command.arg(current.relative.to_string_lossy().replace('\\', "/"));
    checked(run(command, deadline)?)?;
    if hash(path)? != expected.file_sha256 || head(&current.root, deadline)? != expected.head {
        return Err("Saved file or HEAD changed during staging. Staging may have changed; Refresh to inspect.".into());
    }
    Ok(if stage {
        "Saved project file staged. Other staged files were left unchanged."
    } else {
        "Project file unstaged. Saved contents and other staged files were kept."
    }
    .into())
}
fn commit_file(path: &Path, expected: &Inspection, message: &str) -> Result<String, String> {
    if message.trim().is_empty() || message.chars().count() > 2000 || message.contains('\0') {
        return Err("Enter a commit message of at most 2000 characters.".into());
    }
    let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
    if current.root != expected.root
        || current.relative != expected.relative
        || current.head != expected.head
        || current.file_sha256 != expected.file_sha256
        || current.status != expected.status
        || current.index_entry != expected.index_entry
    {
        return Err("Project file or repository changed. Refresh before committing.".into());
    }
    if current.status == "!!" {
        return Err("The project file is ignored. Save outside the ignored folder first.".into());
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    let directory = &current.root;
    for key in ["user.name", "user.email"] {
        let mut command = git(directory);
        command.args(["config", "--get", key]);
        let value = run(command, deadline)?;
        if value.code != 0 || text(value.stdout)?.trim().is_empty() {
            return Err(crate::i18n::format("Configure Git {} before committing. No files were staged.", &[key]));
        }
    }
    let mut conflicts = git(directory);
    conflicts.args(["ls-files", "--unmerged", "-z"]);
    if !checked(run(conflicts, deadline)?)?.is_empty() {
        return Err("Resolve repository merge conflicts before committing.".into());
    }
    let relative = current.relative.to_string_lossy().replace('\\', "/");
    let mut add = git(directory);
    add.args(["add", "--"]).arg(&relative);
    checked(run(add, deadline)?)?;
    if hash(path)? != expected.file_sha256 || head(directory, deadline)? != expected.head {
        return Err(
            "File or HEAD changed after staging. Refresh; the file may remain staged.".into(),
        );
    }
    let mut commit = git(directory);
    commit
        .args([
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--only",
            "-m",
            message,
            "--",
        ])
        .arg(&relative);
    checked(run(commit, deadline)?)
        .map_err(|e| format!("{e}. The file may remain staged; Refresh to inspect the outcome."))?;
    let id =
        head(directory, deadline)?.ok_or("Commit finished without HEAD. Refresh to inspect.")?;
    Ok(format!(
        "Saved project file committed locally: {}",
        &id[..12]
    ))
}
fn index_status(status: &str, column: usize) -> &'static str {
    if status == "??" {
        return if column == 0 { "Not added" } else { "New file" };
    }
    if status == "!!" {
        return "Ignored";
    }
    match status.as_bytes().get(column).copied() {
        None | Some(b' ') => "No changes",
        Some(b'M') => "Modified",
        Some(b'A') => "Added",
        Some(b'D') => "Deleted",
        Some(b'R') => "Renamed",
        Some(b'C') => "Copied",
        Some(b'T') => "Type changed",
        Some(b'U') => "Conflict",
        _ => "Changed",
    }
}
fn read_index(root: &Path, relative: &Path, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut command = git(root);
    command
        .args(["ls-files", "--stage", "-z", "--"])
        .arg(relative.to_string_lossy().replace('\\', "/"));
    checked(run(command, deadline)?)
}
fn compare_index(path: &Path, expected: &Inspection, staged: bool) -> Result<Diff, String> {
    let check = || -> Result<(), String> {
        let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
        if current.root != expected.root
            || current.relative != expected.relative
            || current.head != expected.head
            || current.file_sha256 != expected.file_sha256
            || current.index_entry != expected.index_entry
            || current.status != expected.status
        {
            return Err(
                "Project file, HEAD or staging area changed. Refresh before comparing.".into(),
            );
        }
        if !current.tracked
            || current.status == "!!"
            || current.status.contains('U')
            || matches!(current.status.as_str(), "AA" | "DD")
        {
            return Err("Choose a tracked project file without merge conflicts.".into());
        }
        Ok(())
    };
    check()?;
    let mut command = git(&expected.root);
    command.args([
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-renames",
        "--unified=3",
    ]);
    if staged {
        command.arg("--cached");
        if let Some(head) = &expected.head {
            command.arg(head);
        }
    }
    command
        .arg("--")
        .arg(expected.relative.to_string_lossy().replace('\\', "/"));
    let patch = text(checked(run_limited(
        command,
        Instant::now() + Duration::from_secs(10),
        4 * 1024 * 1024,
    )?)?)?;
    check()?;
    Ok(Diff{diagrams:None,sources:None,setup:None,new_file:false,versions:if staged {("HEAD commit".into(),"Staging area".into())}else{("Staging area".into(),"Saved project file".into())},baseline_label:None,branch_status:None,base:if staged {"HEAD → staging area"}else{"Staging area → saved file"}.into(),description:if staged {"Only staged changes for this project file. Commit saved file includes the whole saved file, including any unstaged changes."}else{"Only saved changes made after the staged version. Commit saved file includes the whole saved file."}.into(),lines:diff_lines(&patch),patch})
}
fn file_status(info: &Inspection) -> String {
    match info.status.as_str() {
        "!!" => crate::i18n::tr("Project file is excluded by Git ignore rules").into(),
        "" if info.tracked => crate::i18n::tr("Saved project matches the latest commit").into(),
        "??" | "" => crate::i18n::tr("This project file has not been committed yet").into(),
        code if code.contains('U') || matches!(code, "AA" | "DD") => {
            crate::i18n::tr("Resolve merge conflicts before creating a commit").into()
        }
        _ => crate::i18n::tr("Project changes are waiting to be reviewed and committed").into(),
    }
}

fn git(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .args([
            "--no-pager",
            "--no-optional-locks",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.untrackedCache=false",
            "-C",
        ])
        .arg(directory)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_NO_LAZY_FETCH", "1")
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
        "GIT_PREFIX",
        "GIT_OBJECT_DIRECTORY",
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_NAMESPACE",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_PARAMETERS",
    ] {
        command.env_remove(name);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
}
fn drain(mut pipe: impl Read, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut exceeded = false;
    loop {
        let count = pipe.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        if bytes.len() + count > limit {
            exceeded = true;
        } else if !exceeded {
            bytes.extend_from_slice(&buffer[..count]);
        }
    }
    if exceeded {
        Err(format!("Git output exceeds the {} KiB limit", limit / 1024))
    } else {
        Ok(bytes)
    }
}
struct Output {
    code: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}
fn run(command: Command, deadline: Instant) -> Result<Output, String> {
    run_limited(command, deadline, 131072)
}
fn run_limited(mut command: Command, deadline: Instant, limit: usize) -> Result<Output, String> {
    if Instant::now() >= deadline {
        return Err("Git inspection timed out".into());
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("Could not start Git. Check that Git is installed: {e}"))?;
    let stdout = child.stdout.take().ok_or("Missing Git output pipe")?;
    let stderr = child.stderr.take().ok_or("Missing Git error pipe")?;
    let (out_sender, out) = mpsc::channel();
    let (err_sender, err) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = out_sender.send(drain(stdout, limit));
    });
    std::thread::spawn(move || {
        let _ = err_sender.send(drain(stderr, limit));
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(error.to_string());
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break Err("Git operation timed out".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let status = status?;
    // A transport/credential child can keep inherited pipes open after Git exits.
    // Both pipe readers share the operation deadline instead of an unbounded join.
    let read_output = |receiver: mpsc::Receiver<Result<Vec<u8>, String>>| {
        receiver
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|error| match error {
                mpsc::RecvTimeoutError::Timeout => {
                    "Git operation timed out while waiting for output".to_owned()
                }
                mpsc::RecvTimeoutError::Disconnected => {
                    "Git output reader stopped unexpectedly".to_owned()
                }
            })?
    };
    let stdout = read_output(out)?;
    let stderr = read_output(err)?;
    Ok(Output {
        code: status.code().unwrap_or(-1),
        stdout,
        stderr,
    })
}
fn checked(output: Output) -> Result<Vec<u8>, String> {
    if output.code == 0 {
        Ok(output.stdout)
    } else {
        Err(format!(
            "Git inspection failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}
fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| crate::i18n::tr("Git returned text that is not UTF-8").into())
}
fn hash(path: &Path) -> Result<String, String> {
    let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > plc_studio::visu_project::MAX_PROJECT_BYTES {
        return Err("Choose a saved project file no larger than 64 MiB".into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|e| e.to_string())?
        .take(plc_studio::visu_project::MAX_PROJECT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > plc_studio::visu_project::MAX_PROJECT_BYTES {
        return Err("Project changed size during inspection".into());
    }
    Ok(format!("{:x}", Sha256::digest(bytes)))
}
fn head(directory: &Path, deadline: Instant) -> Result<Option<String>, String> {
    let mut command = git(directory);
    command.args(["rev-parse", "--verify", "--quiet", "HEAD"]);
    let output = run(command, deadline)?;
    if output.code == 1 {
        return Ok(None);
    }
    let value = text(checked(output)?)?.trim().to_owned();
    if !valid_id(&value) {
        return Err("Invalid Git commit ID".into());
    }
    Ok(Some(value))
}
fn valid_id(value: &str) -> bool {
    matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn history(bytes: &[u8]) -> Result<Vec<Commit>, String> {
    let mut fields: Vec<_> = bytes.split(|byte| *byte == 0).collect();
    if fields.last() == Some(&&b""[..]) {
        fields.pop();
    }
    if !fields.len().is_multiple_of(3) || fields.len() > 300 {
        return Err("Unexpected Git history response".into());
    }
    fields
        .chunks(3)
        .map(|chunk| {
            let id = text(chunk[0].to_vec())?;
            if !valid_id(&id) {
                return Err("Invalid commit ID in Git history".into());
            }
            Ok(Commit {
                id,
                date: text(chunk[1].to_vec())?,
                subject: text(chunk[2].to_vec())?,
            })
        })
        .collect()
}
fn inspect(path: &Path) -> Result<Option<Inspection>, String> {
    inspect_history(path, 5)
}
fn inspect_history(path: &Path, limit: usize) -> Result<Option<Inspection>, String> {
    if !(1..=100).contains(&limit) {
        return Err("History limit must be between 1 and 100 commits.".into());
    }
    let before = hash(path)?;
    let path = std::fs::canonicalize(path).map_err(|e| e.to_string())?;
    let directory = path
        .parent()
        .ok_or("Project file has no parent directory")?;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut command = git(directory);
    command.args(["rev-parse", "--show-toplevel"]);
    let output = run(command, deadline)?;
    if output.code != 0 && String::from_utf8_lossy(&output.stderr).contains("not a git repository")
    {
        return Ok(None);
    }
    let root_text = text(checked(output)?)?;
    let root = std::fs::canonicalize(root_text.trim_end_matches(['\r', '\n']))
        .map_err(|e| e.to_string())?;
    let relative = path
        .strip_prefix(&root)
        .map_err(|_| "Project is outside the detected repository")?
        .to_owned();
    let pathspec = relative.to_string_lossy().replace('\\', "/");
    let initial_head = head(directory, deadline)?;
    let index_entry = read_index(&root, &relative, deadline)?;
    let mut command = git(directory);
    command.args(["symbolic-ref", "--quiet", "--short", "HEAD"]);
    let output = run(command, deadline)?;
    let branch = if output.code == 1 {
        "Detached HEAD".into()
    } else {
        text(checked(output)?)?.trim().to_owned()
    };
    let mut command = git(&root);
    command
        .args(["ls-files", "--error-unmatch", "--"])
        .arg(&pathspec);
    let output = run(command, deadline)?;
    let tracked = match output.code {
        0 => true,
        1 => false,
        _ => {
            checked(output)?;
            false
        }
    };
    let mut command = git(&root);
    command
        .args([
            "status",
            "--porcelain=v1",
            "-z",
            "--no-renames",
            "--untracked-files=normal",
            "--ignored=matching",
            "--",
        ])
        .arg(&pathspec);
    let status = checked(run(command, deadline)?)?;
    let first = status
        .split(|byte| *byte == 0)
        .find(|record| !record.is_empty());
    let status = match first {
        Some(record) if record.len() >= 3 && record[2] == b' ' => text(record[..2].to_vec())?,
        Some(_) => return Err(crate::i18n::tr("Unexpected Git file status").into()),
        None => String::new(),
    };
    let commits = if initial_head.is_some() && tracked {
        let mut command = git(&root);
        command
            .args([
                "log",
                &format!("--max-count={limit}"),
                "-z",
                "--format=%H%x00%cI%x00%s",
                "--",
            ])
            .arg(&pathspec);
        history(&checked(run(command, deadline)?)?)?
    } else {
        Vec::new()
    };
    let remotes = remote::read(&root, deadline)?;
    let remote_branches = remote_branches::load(&root, deadline);
    let upstream = tracking::read(&root, &branch, deadline)?;
    let author_name = config_value(&root, "user.name", deadline)?;
    let author_email = config_value(&root, "user.email", deadline)?;
    if initial_head != head(directory, deadline)?
        || before != hash(&path)?
        || index_entry != read_index(&root, &relative, deadline)?
    {
        return Err("Project file or repository changed during inspection. Refresh again.".into());
    }
    Ok(Some(Inspection {
        root,
        relative,
        branch,
        upstream,
        head: initial_head,
        tracked,
        status,
        history: commits,
        file_sha256: before,
        index_entry,
        author_name,
        author_email,
        remotes,
        remote_branches,
    }))
}
fn diff_lines(patch: &str) -> Vec<(String, bool)> {
    let mut in_hunk = false;
    patch
        .lines()
        .map(|line| {
            if line.starts_with("diff --git ") {
                in_hunk = false;
            }
            if line.starts_with("@@ ") {
                in_hunk = true;
            }
            (display_line(line), in_hunk)
        })
        .collect()
}
fn display_line(line: &str) -> String {
    let mut chars = line.chars();
    let short: String = chars.by_ref().take(2000).collect();
    if chars.next().is_some() {
        format!("{short}… [display shortened]")
    } else {
        short
    }
}
fn preview_new_file(path: &Path, expected: &Inspection) -> Result<Diff, String> {
    fn check(path: &Path, expected: &Inspection) -> Result<(), String> {
        let current = inspect(path)?.ok_or("Repository disappeared. Refresh again.")?;
        if current.root != expected.root
            || current.relative != expected.relative
            || current.head != expected.head
            || current.file_sha256 != expected.file_sha256
            || current.status != expected.status
            || current.tracked != expected.tracked
        {
            return Err("Project file or repository changed. Refresh before previewing.".into());
        }
        if current.status == "!!" || (current.tracked && current.head.is_some()) {
            return Err("This is not a new project file. Refresh and use Show changes.".into());
        }
        Ok(())
    }
    check(path, expected)?;
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        return Err("Text preview requires a UTF-8 project file without null bytes.".into());
    }
    let relative = expected.relative.to_string_lossy().replace('\\', "/");
    let mut command = git(&expected.root);
    command
        .args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--unified=3",
            "--",
            "/dev/null",
        ])
        .arg(relative);
    let output = run_limited(
        command,
        Instant::now() + Duration::from_secs(10),
        4 * 1024 * 1024,
    )?;
    let patch = if matches!(output.code, 0 | 1) {
        text(output.stdout)?
    } else {
        return Err(crate::i18n::format("New file preview failed: {}", &[(String::from_utf8_lossy(&output.stderr)).as_ref()]));
    };
    check(path, expected)?;
    Ok(Diff {
        diagrams: None,
        sources: None,
        setup: None,
        new_file: true,
        versions: (
            "Empty baseline — new file".into(),
            "Saved project file".into(),
        ),
        baseline_label: None,
        branch_status: None,
        description:
            "New saved file versus an empty baseline. This preview does not stage the file.".into(),
        base: "New file — empty baseline".into(),
        lines: diff_lines(&patch),
        patch,
    })
}
#[cfg(test)]
fn compare(path: &Path, info: &Inspection) -> Result<Diff, String> {
    compare_at(path, info, None)
}
fn compare_cached_branch(
    path: &Path,
    info: &Inspection,
    branch: &remote_branches::Branch,
) -> Result<Diff, String> {
    if !info.remote_branches.as_ref().is_ok_and(|branches| {
        branches
            .iter()
            .any(|b| b.name == branch.name && b.id == branch.id)
    }) {
        return Err("Select a branch from the inspected cached snapshots. Refresh again.".into());
    }
    let mut diff = compare_at(path, info, Some(&branch.id))?;
    diff.versions.0 = format!("Cached {} · {}", branch.name, &branch.id[..12]);
    diff.baseline_label = Some(format!(
        "Remote: {} @ {} → saved local project",
        branch.name,
        &branch.id[..12]
    ));
    diff.branch_status = info
        .head
        .as_ref()
        .map(|local| branch_status::read(&info.root, local, &branch.id));
    diff.description = format!("Cached remote branch '{}' at {} versus the saved local project. Before = remote snapshot; After = local file. Unsaved editor changes are excluded; no checkout or merge is performed.", branch.name, &branch.id[..12]);
    Ok(diff)
}
/// Two project texts compared as the versions are: sources, diagrams and setup, and the text
/// lines when Git can give them.
fn compare_texts(plc: &str, now: &str, program: &str) -> Diff {
    let patch = text_patch(plc, now).unwrap_or_default();
    let short = &program[..program.len().min(12)];
    Diff {
        diagrams: Some(diagram_compare::compare(Some(plc), Some(now))),
        sources: Some(source_compare::compare(Some(plc), Some(now))),
        setup: Some(setup_compare::compare(Some(plc), Some(now))),
        new_file: false,
        versions: (format!("PLC · program {short}"), "Studio now".into()),
        baseline_label: Some(format!("The project on the PLC (program {short}) → the project in Studio now")),
        branch_status: None,
        description: format!(
            "Before = the project copy that went with the program running on the PLC (program {program}); After = the project in Studio now, unsaved changes included. Nothing on the PLC or in the project is changed."
        ),
        base: String::new(),
        lines: diff_lines(&patch),
        patch,
    }
}
/// The lines that differ, from `git diff --no-index` on two temporary files; None without Git.
fn text_patch(before: &str, after: &str) -> Option<String> {
    let dir = std::env::temp_dir().join(format!(
        "procerion-plc-compare-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default()
    ));
    std::fs::create_dir_all(&dir).ok()?;
    let result = (|| {
        std::fs::write(dir.join("plc.procerion"), before).ok()?;
        std::fs::write(dir.join("studio.procerion"), after).ok()?;
        let mut command = git(&dir);
        command.args([
            "diff",
            "--no-index",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--unified=3",
            "plc.procerion",
            "studio.procerion",
        ]);
        let output = run_limited(command, Instant::now() + Duration::from_secs(10), 4 * 1024 * 1024).ok()?;
        // 1 = the files differ.
        matches!(output.code, 0 | 1)
            .then(|| String::from_utf8(output.stdout).ok())
            .flatten()
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
fn compare_at(path: &Path, info: &Inspection, selected: Option<&str>) -> Result<Diff, String> {
    if selected.is_none() && (!info.tracked || info.head.is_none()) {
        return preview_new_file(path, info);
    }
    let inspected_head = info
        .head
        .as_ref()
        .ok_or("No committed baseline. Refresh after the first commit.")?;
    let base = selected.unwrap_or(inspected_head);
    let cached_branch = info
        .remote_branches
        .as_ref()
        .ok()
        .and_then(|branches| branches.iter().find(|branch| branch.id == base));
    if selected.is_some()
        && !info.history.iter().any(|commit| commit.id == base)
        && cached_branch.is_none()
    {
        return Err(
            "Select a commit from inspected history or cached remote branches. Refresh again."
                .into(),
        );
    }
    if !info.tracked {
        return Err("This file is not tracked. No committed comparison is available.".into());
    }
    let directory = &info.root;
    let deadline = Instant::now() + Duration::from_secs(10);
    if hash(path)? != info.file_sha256
        || head(directory, deadline)?.as_ref() != Some(inspected_head)
    {
        return Err("Project file or HEAD changed. Refresh before comparing.".into());
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        return Err("Text comparison requires a UTF-8 project file without null bytes.".into());
    }
    let pathspec = info.relative.to_string_lossy().replace('\\', "/");
    let mut command = git(directory);
    command
        .args([
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--no-renames",
            "--unified=3",
            base,
            "--",
        ])
        .arg(pathspec);
    let patch = text(checked(run_limited(command, deadline, 4 * 1024 * 1024)?)?)?;
    if hash(path)? != info.file_sha256
        || head(directory, deadline)?.as_ref() != Some(inspected_head)
    {
        return Err("Project file or HEAD changed during comparison. Refresh again.".into());
    }
    let lines = diff_lines(&patch);
    Ok(Diff {
        diagrams: None,
        sources: None,
        setup: None,
        new_file: false,
        versions: (
            format!("Commit {}", &base[..12]),
            "Saved project file".into(),
        ),
        baseline_label: None,
        branch_status: None,
        description:
            "Saved file versus the displayed commit, including staged and unstaged changes.".into(),
        base: base.to_owned(),
        patch,
        lines,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;
    /// The comparisons read a project of the current schema (they stopped at 10, so a project
    /// of schema 16 gave «Unsupported project schema or object count»).
    #[test]
    fn the_comparisons_read_a_project_of_the_current_schema() {
        let before = "schema_version=10\nmain='PROGRAM Main END_PROGRAM'\n";
        let after = format!(
            "schema_version={}\nmain='PROGRAM Main VAR x : INT; END_VAR END_PROGRAM'\n",
            plc_studio::visu_project::PROJECT_SCHEMA
        );
        let diagrams = diagram_compare::compare(Some(before), Some(&after));
        assert!(diagrams.is_ok(), "{:?}", diagrams.err());
        assert!(!source_compare::compare(Some(before), Some(&after)).unwrap().is_empty());
        assert!(setup_compare::compare(Some(before), Some(&after)).is_ok());
    }
    #[test]
    fn staged_object_rejects_conflicts_symlinks_and_extra_paths() {
        let good = format!("100644 {} 0\tProject.procerion\0", "a".repeat(40));
        assert!(staged_object(good.as_bytes()).is_ok());
        assert!(staged_object(good.replace("100644", "120000").as_bytes()).is_err());
        assert!(staged_object(good.replace(" 0\t", " 2\t").as_bytes()).is_err());
        assert!(staged_object(format!("{good}{good}").as_bytes()).is_err());
        assert!(staged_object(b"bad").is_err());
    }
    #[test]
    fn staged_and_unstaged_labels_follow_porcelain_columns() {
        assert_eq!(index_status("MM", 0), "Modified");
        assert_eq!(index_status(" M", 0), "No changes");
        assert_eq!(index_status(" M", 1), "Modified");
        assert_eq!(index_status("A ", 0), "Added");
        assert_eq!(index_status("??", 0), "Not added");
        assert_eq!(index_status("!!", 1), "Ignored");
    }
    #[test]
    fn author_identity_validation_rejects_injected_or_empty_values() {
        assert!(validate_identity("Ola æøå", "ola@example.invalid").is_ok());
        for (name, email) in [
            ("", "a@b"),
            ("Name\nInjected", "a@b"),
            ("<Name>", "a@b"),
            ("Name", "bad"),
            ("Name", "a@@b"),
            ("Name", "a@ b"),
            ("Name", "@domain"),
        ] {
            assert!(validate_identity(name, email).is_err());
        }
        assert!(validate_identity(&"x".repeat(257), "a@b").is_err());
    }
    #[test]
    fn hunk_content_is_not_confused_with_file_headers() {
        let lines = diff_lines("--- a/file\n+++ b/file\n@@ -1 +1 @@\n---removed\n+++added\ndiff --git a/next b/next\n--- a/next");
        assert!(!lines[0].1);
        assert!(!lines[1].1);
        assert!(lines[3].1);
        assert!(lines[4].1);
        assert!(!lines[6].1);
    }
    #[test]
    fn long_unicode_lines_are_shortened_for_display_without_slicing_bytes() {
        let input = "ø".repeat(2001);
        let display = display_line(&input);
        assert!(display.ends_with("… [display shortened]"));
        assert_eq!(display.chars().filter(|ch| *ch == 'ø').count(), 2000);
        assert_eq!(display_line("+short line"), "+short line");
    }
    #[test]
    #[ignore = "subprocess helper, invoked explicitly by the deadline regression test"]
    #[allow(clippy::zombie_processes)] // Intentionally models a short-lived child outliving Git.
    fn pipe_deadline_process_helper() {
        let role = std::env::var("PROCERION_PIPE_TEST_ROLE").unwrap_or_default();
        if role == "parent" || role == "parent-stderr" {
            let mut child = Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--ignored",
                    "--exact",
                    "project_git::tests::pipe_deadline_process_helper",
                    "--nocapture",
                ])
                .env("PROCERION_PIPE_TEST_ROLE", "holder")
                .stdin(Stdio::null())
                .stdout(if role == "parent-stderr" {
                    Stdio::null()
                } else {
                    Stdio::inherit()
                })
                .stderr(Stdio::inherit());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                child.creation_flags(0x08000000);
            }
            let _child = child.spawn().unwrap();
        } else if std::env::var("PROCERION_PIPE_TEST_ROLE").as_deref() == Ok("holder") {
            std::thread::sleep(Duration::from_secs(3));
        }
    }
    fn deadline_helper(role: &str) -> Command {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--ignored",
                "--exact",
                "project_git::tests::pipe_deadline_process_helper",
                "--nocapture",
            ])
            .env("PROCERION_PIPE_TEST_ROLE", role)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
    }
    #[test]
    fn inherited_output_handles_cannot_extend_the_git_operation_deadline() {
        for role in ["parent", "parent-stderr"] {
            let start = Instant::now();
            let result = run_limited(
                deadline_helper(role),
                start + Duration::from_millis(600),
                131072,
            );
            assert!(result.err().unwrap().contains("timed out"));
            assert!(start.elapsed() < Duration::from_secs(2));
        }
        let result = run_limited(
            deadline_helper("normal"),
            Instant::now() + Duration::from_secs(5),
            131072,
        )
        .unwrap();
        assert_eq!(result.code, 0);
        assert!(String::from_utf8_lossy(&result.stdout).contains("test result: ok"));
    }
    #[test]
    fn oversized_output_is_drained_and_rejected() {
        assert!(drain(std::io::Cursor::new(vec![b'x'; 131073]), 131072).is_err());
    }
    /// A project file in a folder below the repository root (Studio 0.999.251): Git ran in the
    /// project's folder with a path from the root, so a committed file looked untracked.
    #[test]
    #[ignore = "requires installed Git; creates an isolated temporary repository"]
    fn a_project_in_a_folder_below_the_root_is_seen_as_committed() {
        let root = std::env::temp_dir().join(format!(
            "procerion-git-test-sub-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        std::fs::create_dir_all(root.join("PFC test").join("empty-hooks")).unwrap();
        let _cleanup = Cleanup(root.clone());
        let call = |args: &[&str]| {
            let mut command = git(&root);
            command.args(args);
            checked(run(command, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
        };
        call(&["init", "-b", "main"]);
        let project = root.join("PFC test").join("plant.procerion");
        std::fs::write(&project, "saved").unwrap();
        call(&["add", "--", "PFC test/plant.procerion"]);
        let hooks = root.join("PFC test").join("empty-hooks");
        call(&[
            "-c", "user.name=Procerion test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false",
            "-c", &format!("core.hooksPath={}", hooks.display()), "commit", "-m", "First",
        ]);
        let clean = inspect(&project).unwrap().unwrap();
        assert!(clean.tracked, "the committed file is tracked");
        assert!(clean.status.is_empty());
        assert_eq!(clean.history.len(), 1);
        assert_eq!(file_status(&clean), crate::i18n::tr("Saved project matches the latest commit"));
        std::fs::write(&project, "changed").unwrap();
        let modified = inspect(&project).unwrap().unwrap();
        assert_eq!(modified.status, " M");
        assert!(compare(&project, &modified).unwrap().patch.contains("+changed"));
    }
    #[test]
    #[ignore = "requires installed Git; creates an isolated temporary repository"]
    fn real_git_inspects_unborn_tracked_modified_ignored_and_detached_files() {
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                if self.0.parent() == Some(std::env::temp_dir().as_path())
                    && self
                        .0
                        .file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("procerion-git-test-")
                {
                    let _ = std::fs::remove_dir_all(&self.0);
                }
            }
        }
        let root = Temp(std::env::temp_dir().join(format!(
                "procerion-git-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            )));
        std::fs::create_dir(&root.0).unwrap();
        std::fs::create_dir(root.0.join("empty-hooks")).unwrap();
        let call = |args: &[&str]| {
            let mut command = git(&root.0);
            command.args(args);
            checked(run(command, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
        };
        call(&["init", "-b", "main"]);
        let project = root.0.join("Blink[lab] æ.procerion");
        std::fs::write(&project, "first saved state").unwrap();
        let untracked = inspect(&project).unwrap().unwrap();
        assert!(untracked.head.is_none());
        assert_eq!(untracked.branch, "main");
        assert_eq!(untracked.status, "??");
        assert!(!untracked.tracked);
        let first_preview = compare(&project, &inspect(&project).unwrap().unwrap()).unwrap();
        assert!(first_preview.new_file);
        assert!(first_preview.patch.contains("+first saved state"));
        assert!(!inspect(&project).unwrap().unwrap().tracked);
        call(&["add", "--", "Blink[lab] æ.procerion"]);
        let unborn_staged = inspect(&project).unwrap().unwrap();
        assert!(compare_index(&project, &unborn_staged, true)
            .unwrap()
            .patch
            .contains("+first saved state"));
        assert!(compare_index(&project, &unborn_staged, false)
            .unwrap()
            .patch
            .is_empty());
        let hooks = root.0.join("empty-hooks");
        call(&[
            "-c",
            "user.name=Procerion test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            &format!("core.hooksPath={}", hooks.display()),
            "commit",
            "-m",
            "Initial æøå project",
        ]);
        let clean = inspect(&project).unwrap().unwrap();
        assert!(clean.tracked);
        assert!(clean.status.is_empty());
        assert!(compare(&project, &clean).unwrap().patch.is_empty());
        assert_eq!(clean.history.len(), 1);
        assert_eq!(clean.history[0].subject, "Initial æøå project");
        assert_eq!(clean.relative, Path::new("Blink[lab] æ.procerion"));
        std::fs::write(&project, "changed saved state").unwrap();
        let modified = inspect(&project).unwrap().unwrap();
        assert_eq!(modified.status, " M");
        assert_eq!(modified.head, clean.head);
        let diff = compare(&project, &modified).unwrap();
        assert!(diff.patch.contains("-first saved state"));
        assert!(diff.patch.contains("+changed saved state"));
        assert_eq!(diff.base, modified.head.clone().unwrap());

        assert_eq!(
            std::fs::read_to_string(&project).unwrap(),
            "changed saved state"
        );

        call(&["add", "--", "Blink[lab] æ.procerion"]);
        std::fs::write(&project, "saved after staged edit").unwrap();
        let staged = inspect(&project).unwrap().unwrap();
        let staged_diff = compare_index(&project, &staged, true).unwrap();
        assert!(staged_diff.patch.contains("+changed saved state"));
        assert!(!staged_diff.patch.contains("+saved after staged edit"));
        let unstaged_diff = compare_index(&project, &staged, false).unwrap();
        assert!(unstaged_diff.patch.contains("-changed saved state"));
        assert!(unstaged_diff.patch.contains("+saved after staged edit"));
        call(&["add", "--", "Blink[lab] æ.procerion"]);
        assert!(compare_index(&project, &staged, true)
            .unwrap_err()
            .contains("Refresh"));
        std::fs::write(&project, "changed saved state").unwrap();
        call(&["add", "--", "Blink[lab] æ.procerion"]);
        std::fs::write(&project, "saved after staged edit").unwrap();
        let combined = compare(&project, &staged).unwrap();
        assert!(combined.patch.contains("-first saved state"));
        assert!(combined.patch.contains("+saved after staged edit"));
        std::fs::write(&project, "newer edit").unwrap();
        assert!(compare(&project, &staged).unwrap_err().contains("Refresh"));
        call(&[
            "-c",
            "user.name=Procerion test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            &format!("core.hooksPath={}", hooks.display()),
            "commit",
            "-m",
            "Second state",
        ]);
        let later = inspect(&project).unwrap().unwrap();
        assert_ne!(later.head, clean.head);
        let original = clean.head.as_deref().unwrap();
        let historical = compare_at(&project, &later, Some(original)).unwrap();
        assert_eq!(historical.base, original);
        assert!(historical.patch.contains("-first saved state"));
        assert!(historical.patch.contains("+newer edit"));
        assert!(compare_at(&project, &later, Some("--unsafe"))
            .unwrap_err()
            .contains("Select a commit"));
        assert!(compare(&project, &staged).unwrap_err().contains("Refresh"));
        assert_eq!(
            head(&root.0, Instant::now() + Duration::from_secs(10)).unwrap(),
            later.head
        );
        assert_eq!(std::fs::read_to_string(&project).unwrap(), "newer edit");
        let added = root.0.join("New file æ.procerion");
        std::fs::write(&added, "new file without final newline").unwrap();
        let new_info = inspect(&added).unwrap().unwrap();
        let new_diff = compare(&added, &new_info).unwrap();
        assert!(new_diff.patch.contains("+new file without final newline"));
        assert!(new_diff.patch.contains("No newline at end of file"));
        assert_eq!(inspect(&added).unwrap().unwrap().status, "??");
        std::fs::write(&added, "changed").unwrap();
        assert!(compare(&added, &new_info).unwrap_err().contains("Refresh"));
        let ignored = root.0.join("draft.ignored.procerion");
        std::fs::write(root.0.join(".gitignore"), "*.ignored.procerion\n").unwrap();
        std::fs::write(&ignored, "ignored").unwrap();
        let ignored = inspect(&ignored).unwrap().unwrap();
        assert_eq!(ignored.status, "!!");
        assert!(!ignored.tracked);
        assert!(compare(&root.0.join("draft.ignored.procerion"), &ignored).is_err());
        call(&[
            "-c",
            &format!("core.hooksPath={}", hooks.display()),
            "checkout",
            "--detach",
            "HEAD",
        ]);
        assert_eq!(inspect(&project).unwrap().unwrap().branch, "Detached HEAD");
        let plain = Temp(
            std::env::temp_dir().join(format!("procerion-git-test-plain-{}", std::process::id())),
        );
        std::fs::create_dir(&plain.0).unwrap();
        let path = plain.0.join("Outside.procerion");
        std::fs::write(&path, "outside git").unwrap();
        assert!(inspect(&path).unwrap().is_none());
        initialize(&path).unwrap();
        let local = |args: &[&str]| {
            let mut command = git(&plain.0);
            command.args(args);
            checked(run(command, Instant::now() + Duration::from_secs(10))?).map(|_| ())
        };
        local(&["config", "user.name", "Procerion test"]).unwrap();
        local(&["config", "user.email", "test@example.invalid"]).unwrap();
        local(&["config", "core.hooksPath", &hooks.to_string_lossy()]).unwrap();
        let settings = inspect(&path).unwrap().unwrap();
        save_identity(
            &path,
            &settings,
            "Updated æøå author",
            "new@example.invalid",
        )
        .unwrap();
        let updated = inspect(&path).unwrap().unwrap();
        assert_eq!(updated.author_name, "Updated æøå author");
        assert_eq!(updated.author_email, "new@example.invalid");
        assert!(
            save_identity(&path, &settings, "Stale author", "stale@example.invalid")
                .unwrap_err()
                .contains("Refresh")
        );
        let other = plain.0.join("other.txt");
        std::fs::write(&other, "keep staged").unwrap();
        local(&["add", "--", "other.txt"]).unwrap();
        let initial = inspect(&path).unwrap().unwrap();
        let saved = std::fs::read(&path).unwrap();
        stage_file(&path, &initial, true).unwrap();
        let first_staged = inspect(&path).unwrap().unwrap();
        assert!(first_staged.tracked);
        assert!(compare_index(&path, &first_staged, true)
            .unwrap()
            .patch
            .contains("+outside git"));
        stage_file(&path, &first_staged, false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), saved);
        assert_eq!(inspect(&path).unwrap().unwrap().status, "??");
        assert!(stage_file(&path, &first_staged, false)
            .unwrap_err()
            .contains("Refresh"));
        let pre_first = inspect(&path).unwrap().unwrap();
        stage_file(&path, &pre_first, true).unwrap();
        let staged_first = inspect(&path).unwrap().unwrap();
        std::fs::write(&path, "newer than initial staging").unwrap();
        let first_snapshot = inspect(&path).unwrap().unwrap();
        commit_staged(&path, &first_snapshot, "First staged snapshot").unwrap();
        let first_id = head(&plain.0, Instant::now() + Duration::from_secs(10))
            .unwrap()
            .unwrap();
        let mut contents = git(&plain.0);
        contents.args(["show", "HEAD:Outside.procerion"]);
        assert_eq!(
            text(
                checked(run(contents, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
            )
            .unwrap(),
            "outside git"
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "newer than initial staging"
        );
        assert!(commit_staged(&path, &staged_first, "Stale staged commit")
            .unwrap_err()
            .contains("Refresh"));
        std::fs::write(&path, "first saved after staged commit").unwrap();
        let before = inspect(&path).unwrap().unwrap();
        assert!(before.head.is_some());
        assert!(commit_file(&path, &before, "First project version")
            .unwrap()
            .contains("committed locally"));
        let committed = inspect(&path).unwrap().unwrap();
        assert!(commit_unavailable(&committed, "Review", false)
            .unwrap()
            .contains("No saved changes"));
        assert!(committed.status.is_empty());
        assert_eq!(committed.history[0].subject, "First project version");
        let mut tree = git(&plain.0);
        tree.args(["ls-tree", "--name-only", "HEAD"]);
        assert_eq!(
            text(checked(run(tree, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap())
                .unwrap()
                .trim(),
            "Outside.procerion"
        );
        let mut staged = git(&plain.0);
        staged.args(["diff", "--cached", "--name-only"]);
        assert_eq!(
            text(checked(run(staged, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap())
                .unwrap()
                .trim(),
            "other.txt"
        );
        std::fs::write(&path, "edited").unwrap();
        assert!(commit_file(&path, &committed, "Stale version")
            .unwrap_err()
            .contains("Refresh"));
        let edited = inspect(&path).unwrap().unwrap();
        commit_file(&path, &edited, "Second project version").unwrap();
        std::fs::write(&path, "third saved version").unwrap();
        let unstaged = inspect(&path).unwrap().unwrap();
        stage_file(&path, &unstaged, true).unwrap();
        let staged = inspect(&path).unwrap().unwrap();
        assert_eq!(staged.status, "M ");
        stage_file(&path, &staged, false).unwrap();
        assert_eq!(inspect(&path).unwrap().unwrap().status, " M");
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "third saved version"
        );
        let mut other_staged = git(&plain.0);
        other_staged.args(["diff", "--cached", "--name-only"]);
        assert_eq!(
            text(
                checked(run(other_staged, Instant::now() + Duration::from_secs(10)).unwrap())
                    .unwrap()
            )
            .unwrap()
            .trim(),
            "other.txt"
        );
        commit_file(
            &path,
            &inspect(&path).unwrap().unwrap(),
            "Third project version",
        )
        .unwrap();
        assert!(compare(&path, &inspect(&path).unwrap().unwrap())
            .unwrap()
            .patch
            .is_empty());
        std::fs::write(&path, "staged fourth version").unwrap();
        stage_file(&path, &inspect(&path).unwrap().unwrap(), true).unwrap();
        std::fs::write(&path, "unstaged fifth version").unwrap();
        let split = inspect(&path).unwrap().unwrap();
        assert!(commit_unavailable(&split, "Review", true).is_none());
        assert!(commit_unavailable(&split, "", true)
            .unwrap()
            .contains("Enter a commit message"));
        let merge_state = plain.0.join(".git").join("MERGE_HEAD");
        std::fs::write(&merge_state, split.head.as_deref().unwrap()).unwrap();
        assert!(commit_staged(&path, &split, "Refuse during merge")
            .unwrap_err()
            .contains("Finish the current"));
        assert_eq!(inspect(&path).unwrap().unwrap().head, split.head);
        std::fs::remove_file(merge_state).unwrap();
        commit_staged(&path, &split, "Fourth staged version").unwrap();
        let mut contents = git(&plain.0);
        contents.args(["show", "HEAD:Outside.procerion"]);
        assert_eq!(
            text(
                checked(run(contents, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap()
            )
            .unwrap(),
            "staged fourth version"
        );
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "unstaged fifth version"
        );
        let after = inspect(&path).unwrap().unwrap();
        assert_eq!(after.status, " M");
        let mut others = git(&plain.0);
        others.args(["diff", "--cached", "--name-only"]);
        assert_eq!(
            text(checked(run(others, Instant::now() + Duration::from_secs(10)).unwrap()).unwrap())
                .unwrap()
                .trim(),
            "other.txt"
        );
        commit_file(
            &path,
            &inspect(&path).unwrap().unwrap(),
            "Fifth saved version",
        )
        .unwrap();
        assert_eq!(inspect(&path).unwrap().unwrap().history.len(), 5);
        let expanded = inspect_history(&path, 10).unwrap().unwrap();
        assert_eq!(expanded.history.len(), 6);
        assert_eq!(expanded.history.last().unwrap().id, first_id);
        let oldest = compare_at(&path, &expanded, Some(&first_id)).unwrap();
        assert!(oldest.patch.contains("-outside git"));
        assert!(oldest.patch.contains("+unstaged fifth version"));
        let sources_path = plain.0.join("Sources.procerion");
        let snapshot = |main: &str, child: &str| {
            format!("schema_version=8\nmain={}\ntask = {{ interval_ms = {} }}\n[[objects]]\nname='Child'\nkind='Program'\nlanguage='St'\nsource={}\n",toml::Value::String(main.into()),if main.starts_with("staged") {200} else {100},toml::Value::String(child.into()))
        };
        std::fs::write(&sources_path, snapshot("old main", "old child")).unwrap();
        let new_info = inspect(&sources_path).unwrap().unwrap();
        let mut new_diff = compare(&sources_path, &new_info).unwrap();
        enrich_sources(&sources_path, &new_info, None, &mut new_diff).unwrap();
        assert_eq!(new_diff.setup.as_ref().unwrap().as_ref().unwrap().len(), 1);
        assert_eq!(new_diff.sources.unwrap().unwrap().len(), 2);
        commit_file(&sources_path, &new_info, "Initial sources").unwrap();
        std::fs::write(&sources_path, snapshot("staged main", "old child")).unwrap();
        stage_file(
            &sources_path,
            &inspect(&sources_path).unwrap().unwrap(),
            true,
        )
        .unwrap();
        std::fs::write(&sources_path, snapshot("staged main", "unstaged child")).unwrap();
        let source_info = inspect(&sources_path).unwrap().unwrap();
        let mut staged_sources = compare_index(&sources_path, &source_info, true).unwrap();
        enrich_sources(&sources_path, &source_info, Some(true), &mut staged_sources).unwrap();
        assert_eq!(
            staged_sources
                .setup
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .len(),
            1
        );
        let staged_sources = staged_sources.sources.unwrap().unwrap();
        assert_eq!(staged_sources.len(), 1);
        assert!(staged_sources[0].label.contains("Main"));
        let mut unstaged_sources = compare_index(&sources_path, &source_info, false).unwrap();
        enrich_sources(
            &sources_path,
            &source_info,
            Some(false),
            &mut unstaged_sources,
        )
        .unwrap();
        assert!(unstaged_sources
            .setup
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_empty());
        let unstaged_sources = unstaged_sources.sources.unwrap().unwrap();
        assert_eq!(unstaged_sources.len(), 1);
        assert!(unstaged_sources[0].label.contains("Child"));
        let mut all_sources = compare(&sources_path, &source_info).unwrap();
        enrich_sources(&sources_path, &source_info, None, &mut all_sources).unwrap();
        assert_eq!(
            all_sources
                .sources
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .len(),
            2
        );
        std::fs::write(
            &sources_path,
            snapshot("newer saved main", "unstaged child"),
        )
        .unwrap();
        assert!(
            enrich_sources(&sources_path, &source_info, None, &mut all_sources)
                .unwrap_err()
                .contains("Refresh")
        );
    }
    #[test]
    fn history_handles_unicode_and_rejects_malformed_records() {
        let bytes = format!(
            "{}\0{}\0{}\0",
            "a".repeat(40),
            "2026-11-02T10:00:00+01:00",
            "Endring æøå"
        )
        .into_bytes();
        let commits = history(&bytes).unwrap();
        assert_eq!(commits[0].subject, "Endring æøå");
        assert!(history(b"bad\0fields\0").is_err());
        assert!(history(b"invalid\0date\0subject\0").is_err());
        let record = format!(
            "{}\0{}\0{}\0",
            "a".repeat(40),
            "2026-11-02T10:00:00+01:00",
            "Entry"
        );
        assert_eq!(history(record.repeat(100).as_bytes()).unwrap().len(), 100);
        assert!(history(record.repeat(101).as_bytes()).is_err());
        assert!(inspect_history(Path::new("not-read.procerion"), 101)
            .unwrap_err()
            .contains("History limit"));
    }
    #[test]
    fn repository_environment_is_not_inherited() {
        let command = git(Path::new("project"));
        let removals: Vec<_> = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(key, _)| key.to_owned())
            .collect();
        assert!(removals.contains(&OsStr::new("GIT_DIR").to_owned()));
        assert!(removals.contains(&OsStr::new("GIT_WORK_TREE").to_owned()));
        assert!(command
            .get_args()
            .any(|arg| arg == OsStr::new("--literal-pathspecs")));
    }
    #[test]
    fn copy_feedback_queues_exact_text_expires_and_is_scoped_to_comparison() {
        let ctx = egui::Context::default();
        let value = "Ægir\ncomplete value".to_owned();
        copy_comparison(&ctx, value.clone(), "Value copied");
        assert!(ctx
            .output(|out| out.commands.iter().any(
                |command| matches!(command,egui::OutputCommand::CopyText(text) if text==&value)
            )));
        let id = comparison_id(&ctx, "copy-feedback");
        assert_eq!(
            ctx.data(|data| data.get_temp::<CopyNotice>(id))
                .unwrap()
                .message,
            "Value copied"
        );
        ctx.data_mut(|data| {
            data.insert_temp(
                id,
                CopyNotice {
                    message: "Value copied",
                    copied_at: Instant::now() - Duration::from_secs(4),
                },
            )
        });
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, show_copy_feedback);
        });
        assert!(ctx.data(|data| data.get_temp::<CopyNotice>(id)).is_none());
        copy_comparison(&ctx, "second".into(), "Diff copied");
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("git-comparison-generation"), 1u64));
        assert!(ctx
            .data(|data| data.get_temp::<CopyNotice>(id.with(1u64)))
            .is_none());
    }
    #[test]
    fn comparison_searches_and_selections_are_isolated_but_survive_repaints() {
        let ctx = egui::Context::default();
        let key = "project-git-source-search";
        assert_eq!(comparison_id(&ctx, key), egui::Id::unique(key));
        let generation = egui::Id::unique("git-comparison-generation");
        ctx.data_mut(|data| data.insert_temp(generation, 1u64));
        let first = comparison_id(&ctx, key);
        ctx.data_mut(|data| data.insert_temp(first, "previous-only source".to_owned()));
        let repaint_id = comparison_id(&ctx, key);
        assert_eq!(
            ctx.data(|data| data.get_temp::<String>(repaint_id)),
            Some("previous-only source".into())
        );
        ctx.data_mut(|data| data.insert_temp(generation, 2u64));
        let second = comparison_id(&ctx, key);
        assert_ne!(first, second);
        assert!(ctx.data(|data| data.get_temp::<String>(second)).is_none());
        ctx.data_mut(|data| data.insert_temp(second, "current source".to_owned()));
        assert_eq!(
            ctx.data(|data| data.get_temp::<String>(second)),
            Some("current source".into())
        );
    }
    #[test]
    fn first_comparison_view_uses_real_changes_and_keeps_parse_errors_visible() {
        let mut diff = Diff {
            diagrams: Some(Ok(vec![])),
            sources: Some(Ok(vec![])),
            setup: Some(Ok(vec![])),
            new_file: false,
            baseline_label: None,
            versions: ("Before".into(), "After".into()),
            branch_status: None,
            description: String::new(),
            base: String::new(),
            patch: String::new(),
            lines: vec![],
        };
        assert_eq!(preferred_comparison_view(&diff), 4);
        diff.sources = Some(Err("Malformed source snapshot".into()));
        assert_eq!(preferred_comparison_view(&diff), 0);
        for (language, field, document, expected) in [
            (
                "Fbd",
                "fbd",
                toml::Value::try_from(crate::networks::Document::demo()).unwrap(),
                1,
            ),
            (
                "Ld",
                "ladder",
                toml::Value::try_from(crate::ladder::Document::default()).unwrap(),
                2,
            ),
        ] {
            let mut project: toml::Value =
                format!("schema_version=8\n[[objects]]\nname='Test'\nlanguage='{language}'\n")
                    .parse()
                    .unwrap();
            project["objects"].as_array_mut().unwrap()[0]
                .as_table_mut()
                .unwrap()
                .insert(field.into(), document);
            diff.diagrams = Some(diagram_compare::compare(None, Some(&project.to_string())));
            assert_eq!(preferred_comparison_view(&diff), expected);
        }
        diff.diagrams = Some(Ok(vec![]));
        diff.setup = Some(setup_compare::compare(
            Some("schema_version=8\nmain='code'\n[task]\ninterval_ms=100\n"),
            Some("schema_version=8\nmain='code'\n[task]\ninterval_ms=200\n"),
        ));
        assert_eq!(preferred_comparison_view(&diff), 3);
        diff.sources = Some(source_compare::compare(
            Some("schema_version=8\nmain='old'\n"),
            Some("schema_version=8\nmain='new'\n"),
        ));
        assert_eq!(preferred_comparison_view(&diff), 0);
    }
    #[test]
    fn completed_comparison_opens_its_window_and_refresh_discards_it() {
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Ok(Diff {
                diagrams: None,
                sources: None,
                setup: None,
                new_file: false,
                versions: ("Captured commit".into(), "Saved project file".into()),
                baseline_label: None,
                branch_status: None,
                description: "Captured test comparison".into(),
                base: "a".repeat(40),
                patch: String::new(),
                lines: Vec::new(),
            }))
            .unwrap();
        let mut panel = Panel {
            opened: true,
            diff_receiver: Some(receiver),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            let _ = panel.show(ctx, None, false);
        });
        assert!(panel.comparison_open);
        assert!(panel.diff.is_some());
        panel.refresh();
        assert!(!panel.comparison_open);
        assert!(panel.diff.is_none());
    }
    #[test]
    fn repository_window_does_not_grow_between_frames_with_remote_cards() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        ctx.global_style_mut(|style| {
            style.spacing.button_padding.x = 18.;
            for font in style.text_styles.values_mut() {
                font.size *= 1.25;
            }
        });
        let path = PathBuf::from("Blink.procerion");
        let id = "a".repeat(40);
        let info = Inspection {
            root: PathBuf::from("C:/Projects/Blink"),
            relative: path.clone(),
            branch: "main".into(),
            upstream: None,
            head: Some(id.clone()),
            tracked: true,
            status: " M".into(),
            history: vec![],
            file_sha256: String::new(),
            index_entry: vec![],
            author_name: "Test Author".into(),
            author_email: "test@example.invalid".into(),
            remotes: vec![(
                "origin".into(),
                "http://git.example.invalid:3000/Procerion/plc-project-1000.git".into(),
            )],
            remote_branches: Ok(vec![remote_branches::Branch {
                name: "origin/main".into(),
                id,
            }]),
        };
        let mut panel = Panel {
            opened: true,
            tab: GitTab::Repository,
            path: Some(path.clone()),
            identity_root: Some(info.root.clone()),
            result: Some(Ok(Some(info))),
            action_result: Some(Ok(
                "Push completed. Fetch to refresh cached remote history.".repeat(6),
            )),
            ..Default::default()
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600., 1000.));
        let mut widths = vec![];
        for frame in 0..90 {
            let pos = egui::pos2(350. + (frame % 20) as f32, 450.);
            let mut events = vec![egui::Event::PointerMoved(pos)];
            if frame % 10 == 5 || frame % 10 == 6 {
                events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: frame % 10 == 5,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    time: Some(frame as f64 * 0.1),
                    ..Default::default()
                },
                |ctx| {
                    panel.show(ctx, Some(&path), false);
                },
            );
            let rect = egui::AreaState::load(&ctx, egui::Id::unique("project-git-status"))
                .unwrap()
                .rect();
            widths.push(rect.width());
        }
        assert!(
            widths[89] <= widths[10] + 1.,
            "Window keeps growing: frame 10={}, frame 89={}",
            widths[10],
            widths[89]
        );
        assert!(
            widths[89] < 1200.,
            "Unexpected window expansion: {}",
            widths[89]
        );
    }
    #[test]
    fn comparison_stays_inside_a_short_screen_with_long_diff() {
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(egui::Id::unique("project-git-diff-view"), false));
        let mut panel = Panel {
            opened: true,
            comparison_open: true,
            diff: Some(Ok(Diff {
                diagrams: None,
                sources: None,
                setup: None,
                new_file: false,
                versions: ("Captured commit".into(), "Saved project file".into()),
                baseline_label: None,
                branch_status: None,
                description: "Saved file comparison".into(),
                base: "a".repeat(40),
                patch: "+changed line\n".repeat(500),
                lines: (0..500).map(|_| ("+changed line".into(), true)).collect(),
            })),
            ..Default::default()
        };
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000., 600.));
        for _ in 0..4 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                let _ = panel.show(ctx, None, false);
            });
        }
        let rect = egui::AreaState::load(&ctx, egui::Id::unique("project-git-comparison-window"))
            .unwrap()
            .rect();
        assert!(
            screen.contains_rect(rect),
            "Comparison outside screen: {rect:?}"
        );
    }
    #[test]
    fn changing_project_discards_old_inspection_without_a_context_lock() {
        let mut panel = Panel {
            opened: true,
            comparison_open: true,
            path: Some(PathBuf::from("old.procerion")),
            result: Some(Ok(None)),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            let _ = panel.show(ctx, Some(Path::new("new.procerion")), true);
        });
        assert!(panel.result.is_none());
        assert!(!panel.comparison_open);
        assert_eq!(panel.path.as_deref(), Some(Path::new("new.procerion")));
    }
}

/// The commit a project file stands on, for a report (0.999.247): the full commit, the branch
/// (empty when detached) and whether the file differs from that commit. `None` outside a Git
/// working tree, before the first commit or without Git.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ReportHead {
    pub commit: String,
    pub branch: String,
    pub file_changed: bool,
}

pub fn report_head(project: &Path) -> Option<ReportHead> {
    let directory = project.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let file = project.file_name()?;
    let deadline = Instant::now() + Duration::from_secs(5);
    let text = |args: &[&std::ffi::OsStr]| -> Option<String> {
        let mut command = git(directory);
        command.args(args);
        let output = run(command, deadline).ok()?;
        (output.code == 0).then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    let os = std::ffi::OsStr::new;
    let commit = text(&[os("rev-parse"), os("--verify"), os("HEAD")]).filter(|c| c.len() >= 40)?;
    let branch = text(&[os("symbolic-ref"), os("--short"), os("-q"), os("HEAD")]).unwrap_or_default();
    let status = text(&[os("status"), os("--porcelain"), os("--"), file])?;
    Some(ReportHead { commit, branch, file_changed: !status.is_empty() })
}
