//! «Import electrical design…» (Studio 0.999.349): the I/O cards, channels, tag names and
//! function texts of an electrical design come onto the selected PLC. A package's design tool
//! (`[[tools]]` with `scope = "design"`, for example org.procerion.openecraft) reads the
//! design tool's file and writes `plc_runtime_client::electrical::Design`; a file that is one
//! already (`.json`) is read as it is. The window shows what changes (`electrical_plan`), and
//! nothing is changed before the user imports. The import can be taken back while the window
//! is open.
use crate::electrical_files as files;
use crate::electrical_plan::{self as plan, Choices, Destination, Now, Plan, State, Text};
use crate::i18n::{format, tr};
use crate::objects::{Kind, Language, Object};
use crate::{theme, Studio};
use eframe::egui;
use plc_catalog::ToolContext;
use plc_runtime_client::electrical::{self, Design};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// How long a design tool may take.
const TIMEOUT: Duration = Duration::from_secs(120);
/// The most variables shown at once.
const MAX_ROWS: usize = 400;
/// The global variable list offered for new variables.
const GVL: &str = "GVL_IO";

#[derive(Default)]
pub struct Dialog {
    open: bool,
    /// The PLC the design comes onto.
    device: u64,
    file: PathBuf,
    /// The designs in the project folder, when there are several to choose from.
    found: Vec<PathBuf>,
    reading: Option<Reading>,
    design: Option<Design>,
    error: String,
    choices: Choices,
    /// Main or the name of a global variable list, for new variables.
    target: String,
    all: bool,
    search: String,
    /// The plan and what it was made from.
    plan: Option<(Now, Plan)>,
    stale: bool,
    done: Option<Done>,
    /// Taking in a followed design: without a window as long as nothing needs a decision.
    quiet: bool,
}

struct Reading {
    started: Instant,
    receiver: mpsc::Receiver<Result<Design, String>>,
}

/// An import that was carried out: the PLC before and after it.
struct Done {
    text: String,
    before: Now,
    after: Now,
}

/// Starts a design tool on `input` and reads what it writes.
fn run_tool(executable: &Path, arguments: Vec<String>, output: &Path) -> Result<Design, String> {
    let mut command = Command::new(executable);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child: Child = command.spawn().map_err(|e| {
        format(
            "Could not start {}: {}",
            &[&executable.display().to_string(), &e.to_string()],
        )
    })?;
    // Read beside the wait, so a tool that says much does not stop on a full pipe.
    let stderr = child.stderr.take().map(|mut pipe| {
        std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = std::io::Read::read_to_end(
                &mut std::io::Read::take(&mut pipe, 64 * 1024),
                &mut text,
            );
            String::from_utf8_lossy(&text).into_owned()
        })
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr("The design tool did not finish within two minutes.").into());
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    if !status.success() {
        let said = stderr.and_then(|t| t.join().ok()).unwrap_or_default();
        let said = said
            .lines()
            .map(str::trim)
            .rfind(|l| !l.is_empty())
            .unwrap_or_default()
            .to_owned();
        return Err(if said.is_empty() {
            tr("The design tool stopped without a message.").into()
        } else {
            said
        });
    }
    read_design(output)
}

fn read_design(path: &Path) -> Result<Design, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .len();
    if size > electrical::MAX_BYTES {
        return Err(tr("The file is too large for an electrical design.").into());
    }
    let design: Design = electrical::read(path)?;
    design.check()?;
    Ok(design)
}

type Job = Box<dyn FnOnce() -> Result<Design, String> + Send>;

/// How a design file is read: as it is, or by the tool of an installed package.
pub(crate) fn reader(path: &Path) -> Result<Job, String> {
    let extension = files::extension(path);
    if extension == "json" {
        let path = path.to_owned();
        return Ok(Box::new(move || read_design(&path)));
    }
    let catalog = crate::packages::discover();
    let (executable, tool) = catalog
        .packages
        .iter()
        .find_map(|package| {
            let tool = package
                .design_tools()
                .find(|t| t.files.contains(&extension))?;
            Some(
                package
                    .tool_executable(tool)
                    .map(|executable| (executable, tool.clone())),
            )
        })
        .ok_or_else(|| format("No package reads .{} files (Extensions).", &[&extension]))?
        .map_err(|error| tr(&error).to_owned())?;
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder =
        std::env::temp_dir().join(format!("procerion-electrical-{}-{n}", std::process::id()));
    let output = folder.join("design.json");
    let arguments = tool.command_arguments(&ToolContext {
        input: path.display().to_string(),
        output: output.display().to_string(),
        language: crate::i18n::code().to_owned(),
        ..Default::default()
    });
    Ok(Box::new(move || {
        std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let result = run_tool(&executable, arguments, &output);
        let _ = std::fs::remove_dir_all(&folder);
        result
    }))
}

impl Dialog {
    #[cfg(test)]
    pub(crate) fn with_design(device: u64, design: Design) -> Self {
        Self {
            open: true,
            device,
            file: "Pumps.oec".into(),
            design: Some(design),
            target: "Main".into(),
            stale: true,
            ..Default::default()
        }
    }
}

impl Studio {
    /// Reads the design the PLC came from, else the one in the project folder; asks when there
    /// are several or none.
    pub(crate) fn choose_electrical_import(&mut self) {
        let Some(device) = self
            .active_device
            .and_then(|id| self.instances.iter().find(|d| d.id == id))
        else {
            self.project_message = tr("Select a controller in the project tree first: the cards and variables come onto it.").into();
            return;
        };
        // What was last taken in by itself, to see it and take it back.
        let last = &self.electrical_import;
        let news = device.design.as_ref().is_some_and(|l| self.design_standing(l) == files::Standing::Changed);
        if last.quiet && last.done.is_some() && last.device == device.id && !news {
            self.electrical_import.open = true;
            self.electrical_import.quiet = false;
            return;
        }
        let project = self.project_path.as_deref();
        let known = device
            .design
            .as_ref()
            .and_then(|link| files::located(link, project))
            .filter(|file| file.is_file());
        let mut found = match (known, project.and_then(Path::parent)) {
            (Some(file), _) => vec![file],
            (None, Some(folder)) => files::find(folder, &files::Kinds::installed()),
            (None, None) => Vec::new(),
        };
        match found.len() {
            0 => self.pick_electrical_import(),
            1 => self.start_electrical_import(found.remove(0)),
            _ => {
                self.electrical_import = Dialog {
                    open: true,
                    device: device.id,
                    found,
                    ..Default::default()
                }
            }
        }
    }

    pub(crate) fn electrical_import_open(&self) -> bool {
        self.electrical_import.open
    }

    /// Reads a followed design and takes it in without a window when that is safe.
    pub(crate) fn follow_electrical_design(&mut self, file: PathBuf) {
        self.start_electrical_import(file);
        self.electrical_import.quiet = true;
    }

    /// Asks for the design file and starts reading it.
    pub(crate) fn pick_electrical_import(&mut self) {
        let catalog = crate::packages::discover();
        let language = crate::i18n::code();
        let tools: Vec<(String, Vec<String>)> = catalog
            .packages
            .iter()
            .flat_map(|p| p.design_tools())
            .map(|t| (t.name_in(language).to_owned(), t.files.clone()))
            .collect();
        let mut dialog = rfd::FileDialog::new();
        if tools.len() > 1 {
            let every: Vec<String> = tools.iter().flat_map(|(_, files)| files.clone()).collect();
            dialog = dialog.add_filter(tr("Electrical designs"), &every);
        }
        for (name, files) in &tools {
            dialog = dialog.add_filter(name, files);
        }
        dialog = dialog.add_filter(tr("Electrical design (JSON)"), &["json"]);
        if let Some(folder) = self.project_path.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(path) = dialog.pick_file() {
            self.start_electrical_import(path);
        }
    }

    pub(crate) fn start_electrical_import(&mut self, path: PathBuf) {
        let Some(device) = self.active_device else {
            return;
        };
        let mut dialog = Dialog {
            open: true,
            device,
            file: path.clone(),
            target: GVL.into(),
            stale: true,
            ..Default::default()
        };
        match reader(&path) {
            Ok(job) => {
                let (sender, receiver) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = sender.send(job());
                });
                dialog.reading = Some(Reading {
                    started: Instant::now(),
                    receiver,
                });
            }
            Err(error) => dialog.error = error,
        }
        self.electrical_import = dialog;
    }

    /// What the PLC remembers of the design it was given: its file and its PLC part.
    fn design_link(&self, link: &plan::Link, file: &Path, design: &Design) -> plan::Link {
        let folder = self.project_path.as_deref().and_then(Path::parent);
        plan::Link {
            file: folder
                .and_then(|folder| files::relative(folder, file))
                .unwrap_or_default(),
            taken: files::fingerprint(design),
            located: file.to_owned(),
            ..link.clone()
        }
    }

    /// The PLC as the plan sees it. Main is the active device's.
    fn electrical_now(&self, device: u64) -> Option<Now> {
        let instance = self.instances.iter().find(|d| d.id == device)?;
        if self.active_device != Some(device) {
            return None;
        }
        let gvl =
            |o: &&Object| o.owner == Some(device) && o.kind == Kind::Gvl && o.library.is_none();
        let endpoint =
            crate::device_view::endpoint_host(instance.runtime.endpoint().trim()).to_owned();
        Some(Now {
            host: endpoint
                .rsplit_once(':')
                .map_or(endpoint.clone(), |(host, _)| host.to_owned()),
            local: instance.local_io.clone(),
            couplers: instance.remote_io.clone(),
            sizes: instance
                .remote_io
                .iter()
                .filter_map(|c| {
                    Some((
                        c.id,
                        self.device_view.overrides.get(&(device, c.id))?.clone(),
                    ))
                })
                .collect(),
            texts: std::iter::once(Text {
                name: "Main".into(),
                source: self.source.clone(),
            })
            .chain(self.objects.iter().filter(gvl).map(|o| Text {
                name: o.name.clone(),
                source: o.source.clone(),
            }))
            .collect(),
            names: self
                .objects
                .iter()
                .filter(|o| o.owner == Some(device) && !o.kind.is_member() && !gvl(o))
                .map(|o| o.name.clone())
                .collect(),
            link: instance.design.clone().unwrap_or_default(),
        })
    }

    /// Makes the PLC as `wanted` has it: racks, couplers, Main, global variable lists, link.
    fn electrical_set(&mut self, device: u64, wanted: &Now) {
        let Some(index) = self.instances.iter().position(|d| d.id == device) else {
            return;
        };
        let instance = &mut self.instances[index];
        instance.local_io = wanted.local.clone();
        instance.remote_io = wanted.couplers.clone();
        instance.design = (wanted.link != plan::Link::default()).then(|| wanted.link.clone());
        self.device_view.overrides.retain(|(d, _), _| *d != device);
        for (id, sizes) in &wanted.sizes {
            self.device_view
                .overrides
                .insert((device, *id), sizes.clone());
        }
        // The rows the device view had chosen names for may be other channels now.
        self.device_view.choices.retain(|(d, ..), _| *d != device);
        self.device_view.endpoints.clear();
        self.device_view.undo.retain(|(d, _), _| *d != device);
        self.device_view.redo.retain(|(d, _), _| *d != device);
        if !wanted.couplers.iter().any(|c| {
            self.device_view.station.get(&device)
                == Some(&crate::device_view::Station::Coupler(c.id))
        }) {
            self.device_view
                .station
                .insert(device, crate::device_view::Station::Local);
        }
        if let Some(main) = wanted.texts.first() {
            self.source = main.source.clone();
        }
        let lists = &wanted.texts[1.min(wanted.texts.len())..];
        self.objects.retain(|o| {
            o.owner != Some(device)
                || o.kind != Kind::Gvl
                || o.library.is_some()
                || lists.iter().any(|t| t.name == o.name)
        });
        for text in lists {
            match self
                .objects
                .iter_mut()
                .find(|o| o.owner == Some(device) && o.kind == Kind::Gvl && o.name == text.name)
            {
                Some(object) => object.source = text.source.clone(),
                None => {
                    let mut object = Object::new(
                        Some(device),
                        text.name.clone(),
                        Kind::Gvl,
                        Language::St,
                        "BOOL",
                    );
                    object.source = text.source.clone();
                    self.objects.push(object);
                }
            }
        }
        self.project_dirty = true;
        self.dirty_checked = None;
    }

    pub(crate) fn electrical_import_window(&mut self, ctx: &egui::Context) {
        if !self.electrical_import.open {
            return;
        }
        let mut dialog = std::mem::take(&mut self.electrical_import);
        if let Some(reading) = &dialog.reading {
            match reading.receiver.try_recv() {
                Ok(Ok(design)) => {
                    dialog.design = Some(design);
                    dialog.reading = None;
                    // New variables go where the last ones went, else to a list of their own.
                    if let Some(now) = self.electrical_now(dialog.device) {
                        let known = |t: &&Text| {
                            let names = crate::knx_setup::declared_names(&t.source);
                            now.link
                                .signals
                                .iter()
                                .any(|s| names.contains(&s.name.to_ascii_uppercase()))
                        };
                        if let Some(text) = now.texts.iter().find(known) {
                            dialog.target = text.name.clone();
                        }
                    }
                }
                Ok(Err(error)) => {
                    dialog.error = error;
                    dialog.reading = None;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100))
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    dialog.error = tr("The design tool stopped without a message.").into();
                    dialog.reading = None;
                }
            }
        }
        let now = self.electrical_now(dialog.device);
        if let (Some(design), Some(now), None) = (&dialog.design, &now, &dialog.done) {
            // The project can change behind the window: the plan always fits it.
            let old = dialog
                .plan
                .as_ref()
                .is_none_or(|(from, _)| !same(from, now));
            if dialog.stale || old {
                dialog.plan = Some((now.clone(), plan::plan(design, now, &dialog.choices)));
                dialog.stale = false;
            }
        }
        // Nothing to change: the PLC has this design, also when it was drawn anew or when an
        // earlier Studio did not remember where it is.
        if let (Some(design), Some((now, made)), None) =
            (&dialog.design, &dialog.plan, &dialog.done)
        {
            let link = &now.link;
            if link.source == design.source
                && link.project == design.project
                && made.problems.is_empty()
                && !plan::changes(made, &dialog.choices)
            {
                let wanted = self.design_link(link, &dialog.file, design);
                if (&wanted.file, &wanted.taken) != (&link.file, &link.taken) {
                    if let Some(device) = self.instances.iter_mut().find(|d| d.id == dialog.device)
                    {
                        device.design = Some(wanted);
                        self.project_dirty = true;
                        self.dirty_checked = None;
                    }
                }
            }
        }
        if dialog.quiet {
            if dialog.reading.is_some() {
                self.electrical_import = dialog;
                return;
            }
            let safe = dialog.error.is_empty()
                && dialog.plan.as_ref().is_some_and(|(_, made)| {
                    made.problems.is_empty()
                        && made.warnings.is_empty()
                        && !made.signals.iter().any(|s| matches!(s.state, plan::State::Problem(_)))
                });
            if safe {
                if dialog.plan.as_ref().is_some_and(|(_, made)| plan::changes(made, &dialog.choices)) {
                    self.electrical_apply(&mut dialog);
                }
                if dialog.error.is_empty() {
                    dialog.open = false;
                    self.electrical_import = dialog;
                    return;
                }
            }
            // The user has to look at it.
            dialog.quiet = false;
        }
        let name = self
            .instances
            .iter()
            .find(|d| d.id == dialog.device)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        let mut open = true;
        let mut action = None;
        let size = ctx.content_rect().size();
        egui::Window::new(tr("Import electrical design"))
            .id(egui::Id::unique("electrical-import"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .max_width(size.x - 24.0)
            .default_size([
                (size.x - 60.0).clamp(480.0, 1080.0),
                (size.y - 120.0).clamp(320.0, 680.0),
            ])
            .show(ctx, |ui| {
                action = contents(ui, &mut dialog, now.as_ref(), &name)
            });
        match action {
            Some(Action::Close) => open = false,
            Some(Action::Import) => self.electrical_apply(&mut dialog),
            // These start a reading of their own, in a new dialog.
            Some(Action::Read(file)) => {
                self.start_electrical_import(file);
                return;
            }
            Some(Action::Choose) => {
                self.electrical_import = dialog;
                self.pick_electrical_import();
                return;
            }
            Some(Action::Undo) => {
                if let Some(done) = dialog.done.take() {
                    self.electrical_set(dialog.device, &done.before);
                    self.project_message = tr("The import is taken back.").into();
                    dialog.stale = true;
                }
            }
            None => {}
        }
        if open {
            self.electrical_import = dialog;
        }
    }

    fn electrical_apply(&mut self, dialog: &mut Dialog) {
        let (Some(design), Some((now, made))) = (&dialog.design, &dialog.plan) else {
            return;
        };
        match plan::apply(design, now, &dialog.choices, made, dialog.target.trim()) {
            Ok(after) => {
                let (modules, variables) = plan::counts(made, &dialog.choices);
                let after = Now {
                    local: after.local,
                    couplers: after.couplers,
                    sizes: after.sizes,
                    texts: after.texts,
                    link: self.design_link(&after.link, &dialog.file, design),
                    ..now.clone()
                };
                let text = format(
                    "Imported from {}. Changed modules: {}, variables: {}.",
                    &[
                        &dialog
                            .file
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        &modules.to_string(),
                        &variables.to_string(),
                    ],
                );
                self.electrical_set(dialog.device, &after);
                self.project_message = text.clone();
                dialog.done = Some(Done {
                    text,
                    before: now.clone(),
                    after,
                });
                dialog.error.clear();
            }
            Err(error) => dialog.error = tr(&error).to_owned(),
        }
    }
}

/// Whether two states of the PLC are the same for the import.
fn same(a: &Now, b: &Now) -> bool {
    a.texts == b.texts
        && a.local == b.local
        && a.couplers == b.couplers
        && a.sizes == b.sizes
        && a.link == b.link
        && a.names == b.names
}

enum Action {
    Import,
    Undo,
    Close,
    Read(PathBuf),
    /// Another file than the one found.
    Choose,
}

fn contents(
    ui: &mut egui::Ui,
    dialog: &mut Dialog,
    now: Option<&Now>,
    device: &str,
) -> Option<Action> {
    let mut action = None;
    if !dialog.found.is_empty() {
        ui.label(format(
            "The project folder has {} electrical designs. Which one belongs to {}?",
            &[&dialog.found.len().to_string(), device],
        ));
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .max_height(320.0)
            .show(ui, |ui| {
                for file in &dialog.found {
                    ui.horizontal(|ui| {
                        if ui.button(files::name_of(file)).clicked() {
                            action = Some(Action::Read(file.clone()));
                        }
                        let folder = file.parent().map(|f| f.display().to_string());
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(folder.unwrap_or_default())
                                    .color(theme::muted()),
                            )
                            .truncate(),
                        );
                    });
                }
            });
        ui.add_space(8.0);
        crate::page::dialog_buttons(ui, |ui| {
            if ui.button(tr("Avbryt")).clicked() {
                action = Some(Action::Close);
            }
            if ui.button(tr("Choose another file…")).clicked() {
                action = Some(Action::Choose);
            }
        });
        return action;
    }
    if let Some(reading) = &dialog.reading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format(
                "Reading {} … {} s",
                &[
                    &dialog.file.display().to_string(),
                    &reading.started.elapsed().as_secs().to_string(),
                ],
            ));
        });
        return None;
    }
    if !dialog.error.is_empty() {
        ui.colored_label(theme::error(), &dialog.error);
    }
    if let Some(done) = &dialog.done {
        ui.label(&done.text);
        ui.label(tr("The names, addresses and cards are remembered in the project: the next import of the same design shows only what changed."));
        ui.add_space(8.0);
        let untouched = now.is_some_and(|now| same(now, &done.after));
        crate::page::dialog_buttons(ui, |ui| {
            if crate::page::primary(ui, true, tr("Lukk")).clicked() {
                action = Some(Action::Close);
            }
            if ui
                .add_enabled(untouched, egui::Button::new(tr("Undo the import")))
                .on_disabled_hover_text(tr("The PLC was changed after the import."))
                .clicked()
            {
                action = Some(Action::Undo);
            }
        });
        return action;
    }
    let Some(design) = &dialog.design else {
        crate::page::dialog_buttons(ui, |ui| {
            if ui.button(tr("Choose another file…")).clicked() {
                action = Some(Action::Choose);
            }
            if ui.button(tr("Lukk")).clicked() {
                action = Some(Action::Close);
            }
        });
        return action;
    };
    let (Some(now), Some((_, made))) = (now, &dialog.plan) else {
        ui.label(tr(
            "Select the controller the import was started for in the project tree.",
        ));
        return None;
    };
    let choices = &mut dialog.choices;
    let mut changed = false;

    ui.horizontal_wrapped(|ui| {
        ui.strong(if design.project.is_empty() {
            &design.source
        } else {
            &design.project
        });
        ui.weak(format!("{} · {}", design.source, dialog.file.display()));
        ui.label(format("onto {}", &[device]));
        if ui.link(tr("Choose another file…")).clicked() {
            action = Some(Action::Choose);
        }
    });
    let footer = 64.0 + 22.0 * (made.problems.len() + made.warnings.len()).min(4) as f32;
    let height = (ui.available_height() - footer).max(160.0);
    // Both ways: a row wider than the window scrolls, and never widens the window itself.
    egui::ScrollArea::both()
        .id_salt("electrical-import-all")
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for note in &design.notes {
                ui.small(egui::RichText::new(note).color(theme::muted()));
            }
            changed |= stations(ui, design, now, made, choices);
            changed |= cards(ui, made, choices);
            changed |= signals(ui, made, choices, &mut dialog.all, &mut dialog.search);
        });
    ui.separator();
    if !(made.problems.is_empty() && made.warnings.is_empty()) {
        egui::ScrollArea::vertical()
            .id_salt("electrical-import-problems")
            .max_height(80.0)
            .show(ui, |ui| {
                for problem in &made.problems {
                    ui.colored_label(theme::error(), problem);
                }
                for warning in &made.warnings {
                    ui.colored_label(theme::warning(), warning);
                }
            });
    }
    let (modules, variables) = plan::counts(made, choices);
    let anything = plan::changes(made, choices);
    crate::page::dialog_buttons(ui, |ui| {
        let label = if anything {
            format(
                "Import (modules: {}, variables: {})",
                &[&modules.to_string(), &variables.to_string()],
            )
        } else {
            tr("Nothing to change").to_owned()
        };
        if crate::page::primary(ui, anything && made.problems.is_empty(), &label).clicked() {
            action = Some(Action::Import);
        }
        if ui.button(tr("Avbryt")).clicked() {
            action = Some(Action::Close);
        }
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.label(tr("New variables in"));
            let lists: Vec<&str> = now.texts.iter().map(|t| t.name.as_str()).collect();
            egui::ComboBox::from_id_salt("electrical-import-target")
                .selected_text(dialog.target.clone())
                .show_ui(ui, |ui| {
                    for name in &lists {
                        ui.selectable_value(&mut dialog.target, (*name).to_owned(), *name);
                    }
                    if !lists.iter().any(|n| n.eq_ignore_ascii_case(GVL)) {
                        ui.selectable_value(
                            &mut dialog.target,
                            GVL.to_owned(),
                            format!("{} {GVL}", tr("Ny GVL")),
                        );
                    }
                });
        });
    });
    dialog.stale |= changed;
    action
}

fn stations(
    ui: &mut egui::Ui,
    design: &Design,
    now: &Now,
    made: &Plan,
    choices: &mut Choices,
) -> bool {
    let mut changed = false;
    ui.add_space(4.0);
    ui.strong(tr("Stations"));
    let offers = plan::offers();
    let title = |d: &Destination| match d {
        Destination::Skip => tr("Not imported").to_owned(),
        Destination::Local => tr("The PLC's own modules").to_owned(),
        Destination::Coupler(id) => now
            .couplers
            .iter()
            .find(|c| c.id == *id)
            .map_or_else(String::new, |c| c.name.clone()),
        Destination::New(label) => format("New: {}", &[label]),
    };
    egui::Grid::new("electrical-stations")
        .num_columns(3)
        .striped(true)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for (index, station) in design.stations.iter().enumerate() {
                let name = if station.name.is_empty() {
                    tr("Cards in no station")
                } else {
                    &station.name
                };
                ui.label(name);
                let about: Vec<&str> = [station.order_number.as_str(), station.address.as_str()]
                    .into_iter()
                    .filter(|t| !t.is_empty())
                    .collect();
                ui.weak(
                    std::iter::once(format("I/O cards: {}", &[&station.cards.len().to_string()]))
                        .chain(about.iter().map(|t| (*t).to_owned()))
                        .collect::<Vec<_>>()
                        .join(" · "),
                );
                let current = &made.destinations[index];
                let mut chosen = current.clone();
                egui::ComboBox::from_id_salt(("electrical-station", index))
                    .selected_text(title(current))
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        let options = [Destination::Skip, Destination::Local]
                            .into_iter()
                            .chain(
                                now.couplers
                                    .iter()
                                    .filter(|c| !c.bus.is_empty())
                                    .map(|c| Destination::Coupler(c.id)),
                            )
                            .chain(
                                offers
                                    .iter()
                                    .map(|(label, _)| Destination::New(label.clone())),
                            );
                        for option in options {
                            let label = title(&option);
                            ui.selectable_value(&mut chosen, option, label);
                        }
                    });
                if chosen != *current {
                    choices.stations.resize(design.stations.len(), None);
                    choices.stations[index] = Some(chosen);
                    changed = true;
                }
                ui.end_row();
            }
        });
    for rack in &made.racks {
        if let Some((from, to)) = &rack.endpoint {
            ui.label(format(
                "{}: address {} → {}",
                &[&rack.title, if from.is_empty() { "–" } else { from }, to],
            ));
        }
        let id = match rack.station {
            crate::device_view::Station::Local => 0,
            crate::device_view::Station::Coupler(id) => id,
        };
        for (slot, model, taken) in &rack.gone {
            let mut take = *taken;
            if ui
                .checkbox(
                    &mut take,
                    format(
                        "{}: take out {} in slot {}, whose card is no longer in the design",
                        &[&rack.title, model, &slot.to_string()],
                    ),
                )
                .changed()
            {
                if take {
                    choices.remove.insert((id, *slot));
                } else {
                    choices.remove.remove(&(id, *slot));
                }
                changed = true;
            }
        }
    }
    changed
}

/// The modules offered for a rack: those that fit its head, else all Studio knows.
fn models(head: &str) -> Vec<(String, String)> {
    crate::device_catalog::active()
        .and_then(|c| {
            let head = c.find(head)?;
            Some(
                c.modules_for(head)
                    .into_iter()
                    .map(|e| (e.article.clone(), format!("{} · {}", e.article, e.name)))
                    .collect::<Vec<_>>(),
            )
        })
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| {
            crate::device_view::ARTICLES
                .iter()
                .map(|a| ((*a).to_owned(), (*a).to_owned()))
                .collect()
        })
}

fn cards(ui: &mut egui::Ui, made: &Plan, choices: &mut Choices) -> bool {
    let mut changed = false;
    ui.add_space(8.0);
    ui.strong(tr("Cards"));
    let offered: Vec<Vec<(String, String)>> = made.racks.iter().map(|r| models(&r.head)).collect();
    egui::Grid::new("electrical-cards")
        .num_columns(5)
        .striped(true)
        .spacing([16.0, 4.0])
        .show(ui, |ui| {
            for heading in [
                tr("Card"),
                tr("Order number"),
                tr("Channels"),
                tr("Module"),
                tr("Endring"),
            ] {
                ui.small(egui::RichText::new(heading).color(theme::muted()));
            }
            ui.end_row();
            for card in made
                .cards
                .iter()
                .filter(|c| made.destinations[c.station] != Destination::Skip)
            {
                ui.label(&card.tag).on_hover_text(&card.description);
                ui.label(if card.order.is_empty() {
                    "–"
                } else {
                    &card.order
                });
                ui.label(card.channels.to_string());
                let at = made.racks.iter().enumerate().find_map(|(r, rack)| {
                    let slot = rack
                        .rows
                        .iter()
                        .position(|row| row.card.as_ref() == Some(&card.tag))?;
                    Some((r, slot))
                });
                let rack = at.map(|(r, _)| r).unwrap_or(0);
                let mut model = card.model.clone();
                let shown = if model.is_empty() {
                    tr("Not in the device view").to_owned()
                } else {
                    model.clone()
                };
                egui::ComboBox::from_id_salt(("electrical-card", &card.id))
                    .selected_text(shown)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut model,
                            String::new(),
                            tr("Not in the device view"),
                        );
                        for (article, label) in offered.get(rack).into_iter().flatten() {
                            ui.selectable_value(&mut model, article.clone(), label);
                        }
                    });
                if model != card.model {
                    choices.models.insert(card.id.clone(), model);
                    changed = true;
                }
                match at {
                    None if plan::resolve(&card.order).is_none() => {
                        ui.colored_label(
                            theme::warning(),
                            tr("Studio does not know the part: choose the module"),
                        );
                    }
                    None => {
                        ui.weak(tr("Left out"));
                    }
                    Some((r, slot)) => {
                        let row = &made.racks[r].rows[slot];
                        let place = slot as u16 + 1;
                        let slot = place.to_string();
                        ui.horizontal(|ui| {
                            match (&row.was, row.origin) {
                                (Some(was), _) => ui.colored_label(
                                    theme::accent(),
                                    format("slot {}, was {}", &[&slot, was]),
                                ),
                                (None, None) => ui.colored_label(
                                    theme::success(),
                                    format("new in slot {}", &[&slot]),
                                ),
                                (None, Some(old)) if old + 1 != slot.parse().unwrap_or(0) => ui
                                    .colored_label(
                                        theme::accent(),
                                        format("slot {} → {}", &[&(old + 1).to_string(), &slot]),
                                    ),
                                _ => ui.weak(format("slot {}", &[&slot])),
                            };
                            // A module of unknown size: every address after it waits for its bytes.
                            let known = choices.sizes.get(&card.id).copied();
                            if known.is_some() || made.racks[r].unknown.contains(&place) {
                                let (mut input, mut output) = known.unwrap_or_default();
                                let mut field = |label: &str, value: &mut u16| {
                                    ui.colored_label(
                                        if known.is_some() {
                                            theme::muted()
                                        } else {
                                            theme::warning()
                                        },
                                        label,
                                    );
                                    ui.add(egui::DragValue::new(value).range(0..=256)).changed()
                                };
                                let first = field(tr("Bytes in"), &mut input);
                                if field(tr("Bytes out"), &mut output) || first {
                                    choices.sizes.insert(card.id.clone(), (input, output));
                                    changed = true;
                                }
                            }
                        });
                    }
                }
                ui.end_row();
            }
        });
    changed
}

fn signals(
    ui: &mut egui::Ui,
    made: &Plan,
    choices: &mut Choices,
    all: &mut bool,
    search: &mut String,
) -> bool {
    let mut changed = false;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.strong(tr("Variabler"));
        ui.add(
            crate::theme::field(search)
                .hint_text(crate::theme::hint(tr("Søk")))
                .desired_width(172.0),
        );
        ui.checkbox(all, tr("Show unchanged too"));
    });
    if !made.followers.is_empty() {
        egui::CollapsingHeader::new(format(
            "Variables that follow their module to a new address: {}",
            &[&made.followers.len().to_string()],
        ))
        .id_salt("electrical-followers")
        .show(ui, |ui| {
            for follower in &made.followers {
                ui.monospace(format!(
                    "{}: {} → {}",
                    follower.name, follower.from, follower.to
                ));
            }
        });
    }
    let wanted = search.trim().to_lowercase();
    let mut rows: Vec<&plan::Signal> = made
        .signals
        .iter()
        .filter(|s| *all || s.state != State::Same || s.called.is_some())
        .filter(|s| {
            wanted.is_empty()
                || [&s.name, &s.card, &s.description, &s.address, &s.design]
                    .iter()
                    .any(|t| t.to_lowercase().contains(&wanted))
        })
        .collect();
    if rows.is_empty() {
        ui.weak(tr("No variables to show."));
        return false;
    }
    let more = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    // The function texts take what the other columns leave.
    let texts = (ui.available_width() - 780.0).clamp(120.0, 420.0);
    egui::Grid::new("electrical-signals")
        .num_columns(7)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for (column, heading) in [
                "",
                tr("Variabel"),
                tr("Address"),
                tr("Type"),
                tr("Card"),
                tr("Function text"),
                tr("Endring"),
            ]
            .into_iter()
            .enumerate()
            {
                ui.horizontal(|ui| {
                    // A field in a grid gets the width its column had: the heading holds it.
                    if column == 1 {
                        ui.set_min_width(200.0);
                    }
                    ui.small(egui::RichText::new(heading).color(theme::muted()));
                });
            }
            ui.end_row();
            for signal in rows {
                let mut on = signal.changes() && !choices.off.contains(&signal.id);
                if ui
                    .add_enabled(signal.changes(), egui::Checkbox::without_text(&mut on))
                    .changed()
                {
                    if on {
                        choices.off.remove(&signal.id);
                    } else {
                        choices.off.insert(signal.id.clone());
                    }
                    changed = true;
                }
                if signal.state == State::New {
                    let mut name = choices
                        .names
                        .get(&signal.id)
                        .cloned()
                        .unwrap_or_else(|| signal.name.clone());
                    if ui
                        .add(
                            crate::theme::field(&mut name)
                                .id_salt(("electrical-name", &signal.id))
                                .desired_width(212.0),
                        )
                        .changed()
                    {
                        choices.names.insert(signal.id.clone(), name);
                        changed = true;
                    }
                } else {
                    let label = ui.label(if signal.name.is_empty() {
                        "–"
                    } else {
                        &signal.name
                    });
                    if let Some(called) = &signal.called {
                        label.on_hover_text(format(
                            "The design calls it {}. The program keeps its own name.",
                            &[called],
                        ));
                    }
                }
                ui.monospace(if signal.address.is_empty() {
                    "–"
                } else {
                    &signal.address
                })
                .on_hover_text(format(
                    "{} in the design",
                    &[if signal.design.is_empty() {
                        "–"
                    } else {
                        &signal.design
                    }],
                ));
                ui.label(signal.kind);
                ui.label(&signal.card);
                ui.allocate_ui(egui::vec2(texts, ui.spacing().interact_size.y), |ui| {
                    ui.set_width(texts);
                    ui.add(egui::Label::new(&signal.description).truncate());
                });
                match &signal.state {
                    State::New => ui.colored_label(theme::success(), tr("New")),
                    State::Same => ui.weak(tr("Unchanged")),
                    State::Moved(from) => {
                        ui.colored_label(theme::accent(), format("from {}", &[from]))
                    }
                    State::Comment(old) => ui
                        .colored_label(theme::accent(), tr("New text"))
                        .on_hover_text(old),
                    State::Problem(why) => {
                        // Never wider than the window: the whole text on hover.
                        let width = ui.available_width().clamp(120.0, 260.0);
                        ui.allocate_ui(egui::vec2(width, ui.spacing().interact_size.y), |ui| {
                            ui.set_max_width(width);
                            ui.add(
                                egui::Label::new(egui::RichText::new(why).color(theme::warning()))
                                    .truncate(),
                            )
                        })
                        .inner
                    }
                };
                ui.end_row();
            }
        });
    if more > 0 {
        ui.weak(format(
            "… and {} more. Search to see them; they are imported too.",
            &[&more.to_string()],
        ));
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::electrical_plan::tests as sample;

    fn studio() -> (Studio, u64) {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances[0].id;
        // The brewery has variables of its own on the same addresses.
        let own = regex::Regex::new(r" AT %[IQ][A-Z]?[0-9.]+").unwrap();
        studio.source = own.replace_all(&studio.source, "").into_owned();
        studio.active_device = Some(device);
        (studio, device)
    }

    /// Clicks the button with `label` in the import window.
    fn press(studio: &mut Studio, ctx: &egui::Context, label: &str) {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0));
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            procerion_ui::preview::run(ctx, input, |ctx| studio.electrical_import_window(ctx))
        };
        frame(Vec::new());
        frame(Vec::new());
        let output = frame(Vec::new());
        fn find(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, label)),
                _ => None,
            }
        }
        let at = output
            .shapes
            .iter()
            .find_map(|s| find(&s.shape, label))
            .unwrap_or_else(|| panic!("no «{label}»"));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(true)]);
        frame(vec![button(false)]);
    }

    /// The window imports, the project keeps what was linked over save and open, the same
    /// design then has nothing to change, and the import can be taken back.
    #[test]
    fn the_window_imports_and_takes_back_and_the_project_remembers() {
        let (mut studio, device) = studio();
        let before = (
            studio.source.clone(),
            studio.objects.len(),
            studio.instances[0].local_io.clone(),
        );
        let ctx = egui::Context::default();
        studio.electrical_import = Dialog {
            target: GVL.into(),
            ..Dialog::with_design(device, sample::design())
        };
        press(
            &mut studio,
            &ctx,
            &format("Import (modules: {}, variables: {})", &["3", "4"]),
        );
        let list = studio
            .objects
            .iter()
            .find(|o| o.name == GVL)
            .expect("a new list");
        assert!(
            list.source
                .contains("Pump_1_ready AT %IX8.0 : BOOL; (* Pump 1 ready (-A1) *)"),
            "{}",
            list.source
        );
        assert!(!list.source.contains("Enable"), "{}", list.source);
        assert_eq!(studio.source, before.0);
        assert_eq!(
            studio.instances[0].local_io.as_ref().unwrap().modules.len(),
            3
        );

        let folder =
            std::env::temp_dir().join(format!("procerion-electrical-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("P.procerion");
        std::fs::write(&file, studio.project_text().unwrap()).unwrap();
        let opened = studio.prepare_project(&file).unwrap();
        // Where the file is on this computer is not saved.
        let mut kept = studio.instances[0].design.clone().expect("a link");
        kept.located = PathBuf::new();
        assert_eq!(opened.3[0].design, Some(kept));
        let _ = std::fs::remove_dir_all(&folder);

        let now = studio.electrical_now(device).unwrap();
        assert!(!plan::changes(
            &plan::plan(&sample::design(), &now, &Choices::default()),
            &Choices::default()
        ));

        press(&mut studio, &ctx, tr("Undo the import"));
        assert_eq!(
            (
                studio.source.clone(),
                studio.objects.len(),
                studio.instances[0].local_io.clone()
            ),
            before
        );
        assert_eq!(studio.instances[0].design, None);
    }

    #[test]
    fn a_design_file_is_read_and_a_bad_one_is_refused() {
        let folder =
            std::env::temp_dir().join(format!("procerion-electrical-read-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("design.json");
        electrical::write(&file, &sample::design()).unwrap();
        assert_eq!(read_design(&file).unwrap(), sample::design());
        electrical::write(
            &file,
            &Design {
                format: 9,
                ..sample::design()
            },
        )
        .unwrap();
        assert!(read_design(&file).is_err());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Runs the watch until it has looked at the files once more.
    fn look(studio: &mut Studio, ctx: &egui::Context) {
        studio.electrical_watch.look_now();
        let until = Instant::now() + Duration::from_secs(60);
        loop {
            let _ = procerion_ui::preview::run(ctx, Default::default(), |ctx| studio.electrical_tick(ctx));
            if !studio.electrical_watch.looking() {
                return;
            }
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn read(studio: &mut Studio, ctx: &egui::Context) {
        let until = Instant::now() + Duration::from_secs(60);
        while studio.electrical_import.reading.is_some() {
            let _ = procerion_ui::preview::run(ctx, Default::default(), |ctx| {
                studio.electrical_import_window(ctx)
            });
            assert!(Instant::now() < until);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(studio.electrical_import.error, "");
        for _ in 0..3 {
            let _ = procerion_ui::preview::run(ctx, Default::default(), |ctx| {
                studio.electrical_import_window(ctx)
            });
        }
    }

    /// The project remembers its design from its own folder, says when it changed, follows
    /// the folder when it is moved, and takes a design without news as seen.
    #[test]
    fn the_project_follows_its_design() {
        use crate::electrical_files::{tests::Folder, Standing};
        let root = Folder::new();
        let plant = root.0.join("plant");
        std::fs::create_dir_all(plant.join("plc")).unwrap();
        let (file, project) = (plant.join("Cabinet.json"), plant.join("plc/P.procerion"));
        electrical::write(&file, &sample::design()).unwrap();
        let (mut studio, _) = studio();
        let ctx = egui::Context::default();
        studio.start_electrical_import(file.clone());
        read(&mut studio, &ctx);
        press(
            &mut studio,
            &ctx,
            &format("Import (modules: {}, variables: {})", &["3", "4"]),
        );
        // Imported before the project had a file: the path comes when it is saved.
        assert_eq!(studio.instances[0].design.as_ref().unwrap().file, "");
        studio.project_path = Some(project.clone());
        assert!(studio.save_project(false), "{}", studio.project_message);
        assert_eq!(
            studio.instances[0].design.as_ref().unwrap().file,
            "../Cabinet.json"
        );
        let standing =
            |studio: &Studio| studio.design_standing(studio.instances[0].design.as_ref().unwrap());
        look(&mut studio, &ctx);
        assert_eq!(standing(&studio), Standing::Same);

        // The whole folder somewhere else, opened there, and the drawing saved with a new text.
        let moved = root.0.join("moved");
        std::fs::rename(&plant, &moved).unwrap();
        let mut studio = self::studio().0;
        assert!(studio.load_project(&moved.join("plc/P.procerion")));
        look(&mut studio, &ctx);
        assert_eq!(standing(&studio), Standing::Same);
        let mut design = sample::design();
        design.stations[0].cards[0].channels[0].description = "Pump 1 available".into();
        electrical::write(&moved.join("Cabinet.json"), &design).unwrap();
        look(&mut studio, &ctx);
        assert_eq!(standing(&studio), Standing::Changed);
        assert!(studio.project_message.contains("Cabinet.json"));

        // The command reads the remembered file without asking.
        studio.choose_electrical_import();
        read(&mut studio, &ctx);
        assert_eq!(studio.electrical_import.file, moved.join("Cabinet.json"));
        press(
            &mut studio,
            &ctx,
            &format("Import (modules: {}, variables: {})", &["0", "1"]),
        );
        assert_eq!(standing(&studio), Standing::Same);

        // A change that means nothing here is seen when the window has shown it.
        design.stations[0].cards[0].channels[0].connected = "-X9:1".into();
        electrical::write(&moved.join("Cabinet.json"), &design).unwrap();
        look(&mut studio, &ctx);
        assert_eq!(standing(&studio), Standing::Changed);
        studio.choose_electrical_import();
        read(&mut studio, &ctx);
        assert_eq!(standing(&studio), Standing::Same);
    }

    #[test]
    fn a_followed_design_goes_in_by_itself_unless_it_needs_a_decision() {
        use crate::electrical_files::{tests::Folder, Standing};
        let root = Folder::new();
        let file = root.0.join("Cabinet.json");
        let mut design = sample::design();
        electrical::write(&file, &design).unwrap();
        let (mut studio, _) = studio();
        studio.project_path = Some(root.0.join("P.procerion"));
        let ctx = egui::Context::default();
        studio.start_electrical_import(file.clone());
        read(&mut studio, &ctx);
        press(&mut studio, &ctx, &format("Import (modules: {}, variables: {})", &["3", "4"]));
        studio.electrical_import = Dialog::default();
        studio.engineering.follow(&file, true).unwrap();
        look(&mut studio, &ctx);
        let texts = |studio: &Studio| {
            let lists = studio.objects.iter().map(|o| o.source.clone());
            lists.collect::<Vec<_>>().join("\n") + &studio.source
        };
        assert!(!texts(&studio).contains("Pump 1 available"));

        design.stations[0].cards[0].channels[0].description = "Pump 1 available".into();
        electrical::write(&file, &design).unwrap();
        look(&mut studio, &ctx);
        assert!(studio.electrical_import.quiet);
        read(&mut studio, &ctx);
        assert!(texts(&studio).contains("Pump 1 available"));
        assert!(!studio.electrical_import_open());
        let standing = studio.design_standing(studio.instances[0].design.as_ref().unwrap());
        assert_eq!(standing, Standing::Same);
        // It can be seen and taken back afterwards.
        studio.choose_electrical_import();
        press(&mut studio, &ctx, tr("Undo the import"));
        assert!(!texts(&studio).contains("Pump 1 available"));
        studio.electrical_import = Dialog::default();

        // A channel that is gone leaves its variable: the user looks at that.
        design.stations[0].cards[0].channels.remove(0);
        electrical::write(&file, &design).unwrap();
        let before = texts(&studio);
        look(&mut studio, &ctx);
        read(&mut studio, &ctx);
        assert!(studio.electrical_import_open() && !studio.electrical_import.quiet);
        assert_eq!(texts(&studio), before);
    }

    /// Several designs in the folder: the user says which one.
    #[test]
    fn the_user_chooses_between_several_designs() {
        let (mut studio, device) = studio();
        let ctx = egui::Context::default();
        studio.electrical_import = Dialog {
            open: true,
            device,
            found: vec!["a/One.json".into(), "b/Two.json".into()],
            ..Default::default()
        };
        press(&mut studio, &ctx, "Two.json");
        assert_eq!(studio.electrical_import.file, Path::new("b/Two.json"));
        assert!(studio.electrical_import.found.is_empty());
    }

    /// OpenECraft's own project folder with the PLC project in it: PROCERION_OPENECRAFT_PROJECT
    /// is a .oec, which is only copied.
    #[test]
    #[ignore = "needs OpenECraft, the built package and PROCERION_OPENECRAFT_PROJECT"]
    fn an_openecraft_project_folder_is_found_and_followed() {
        use crate::electrical_files::{tests::Folder, Standing};
        let source = std::env::var_os("PROCERION_OPENECRAFT_PROJECT").expect("a .oec");
        let cli = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap())
            .join("Programs/OpenECraft/openecraft-cli.exe");
        let run = |project: &Path, arguments: &[&str]| {
            let out = Command::new(&cli)
                .arg("--project")
                .arg(project)
                .args(arguments)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        let root = Folder::new();
        let folder = root.0.join("Plant");
        let marker = folder.join("Plant.oecproj");
        run(
            Path::new(&source),
            &["save_project", "--path", &marker.display().to_string()],
        );
        assert!(marker.is_file());
        std::fs::create_dir_all(folder.join("plc")).unwrap();
        let (mut studio, _) = studio();
        let ctx = egui::Context::default();
        studio.project_path = Some(folder.join("plc/Plant.procerion"));
        studio.choose_electrical_import();
        assert_eq!(studio.electrical_import.file, marker);
        read(&mut studio, &ctx);
        let mut dialog = std::mem::take(&mut studio.electrical_import);
        studio.electrical_apply(&mut dialog);
        assert_eq!(dialog.error, "");
        assert!(studio.save_project(false), "{}", studio.project_message);
        let link = |studio: &Studio| studio.instances[0].design.clone().unwrap();
        assert_eq!(link(&studio).file, "../Plant.oecproj");
        look(&mut studio, &ctx);
        assert_eq!(studio.design_standing(&link(&studio)), Standing::Same);
        run(
            &marker,
            &["set_project_info", "--description", "Another text"],
        );
        look(&mut studio, &ctx);
        assert_eq!(studio.design_standing(&link(&studio)), Standing::Same);
        run(&marker, &["set_plc_card", "--card", "-A1", "--slot", "50"]);
        look(&mut studio, &ctx);
        assert_eq!(
            studio.design_standing(&link(&studio)),
            Standing::Changed,
            "{:?}",
            studio.project_message
        );
    }

    /// The installed package and OpenECraft itself: `PROCERION_OPENECRAFT_PROJECT=file.oec`.
    #[test]
    #[ignore = "needs OpenECraft, the built package and PROCERION_OPENECRAFT_PROJECT"]
    fn a_real_openecraft_project_comes_onto_the_plc() {
        let file =
            std::env::var_os("PROCERION_OPENECRAFT_PROJECT").expect("PROCERION_OPENECRAFT_PROJECT");
        let original = std::fs::read(&file).unwrap();
        let (mut studio, mut device) = studio();
        // Into a project of the user's own, which is only read: PROCERION_PROJECT.
        if let Some(project) = std::env::var_os("PROCERION_PROJECT") {
            assert!(
                studio.load_project(Path::new(&project)),
                "{}",
                studio.project_message
            );
            device = std::env::var("PROCERION_DEVICE").map_or(studio.instances[0].id, |name| {
                studio
                    .instances
                    .iter()
                    .find(|d| d.name == name)
                    .expect("the PLC")
                    .id
            });
            studio.select_device(Some(device));
        }
        studio.start_electrical_import(file.clone().into());
        let ctx = egui::Context::default();
        let until = Instant::now() + Duration::from_secs(60);
        while studio.electrical_import.reading.is_some() && Instant::now() < until {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                studio.electrical_import_window(ctx)
            });
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(studio.electrical_import.error, "");
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            studio.electrical_import_window(ctx)
        });
        let made = &studio.electrical_import.plan.as_ref().expect("a plan").1;
        for card in &made.cards {
            println!("{} {} -> {}", card.tag, card.order, card.model);
        }
        for signal in &made.signals {
            println!(
                "{} {} {} {:?}",
                signal.name, signal.address, signal.description, signal.state
            );
        }
        for follower in &made.followers {
            println!("{} {} -> {}", follower.name, follower.from, follower.to);
        }
        println!("{:?}\n{:?}", made.problems, made.warnings);
        for rack in &made.racks {
            println!(
                "{} {:?} {:?} {:?}",
                rack.title, rack.unknown, rack.gone, rack.rows
            );
        }
        assert!(!made.cards.is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), original);
        let _ = device;
    }

    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_electrical_import() {
        use crate::theme::Theme;
        let folder = crate::ui_preview::folder().expect("PROCERION_UI_PREVIEW");
        for language in crate::ui_preview::languages() {
            assert!(procerion_i18n::set_code(&language));
            for (theme, name) in [(Theme::Dark, "dark"), (Theme::Green, "light")] {
                let (mut studio, device) = studio();
                let ctx = egui::Context::default();
                crate::theme::set_for_test(&ctx, theme);
                let size = egui::vec2(1200.0, 800.0);
                let save = |studio: &mut Studio, view: &str| {
                    let svg = crate::ui_preview::render(&ctx, size, |ctx| {
                        egui::CentralPanel::default().show(ctx, |_| {});
                        studio.electrical_import_window(ctx);
                    });
                    std::fs::write(
                        folder.join(format!("electrical-{view}-{language}-{name}.svg")),
                        svg,
                    )
                    .unwrap();
                };
                studio.electrical_import = Dialog {
                    target: GVL.into(),
                    ..Dialog::with_design(device, sample::design())
                };
                save(&mut studio, "first");
                let mut dialog = std::mem::take(&mut studio.electrical_import);
                studio.electrical_apply(&mut dialog);
                studio.electrical_import = dialog;
                save(&mut studio, "done");
                let mut design = sample::design();
                design.stations[0].cards.insert(
                    0,
                    sample::card(
                        "-A0",
                        "750-466",
                        vec![sample::channel("1", true, true, 0, "Tank level")],
                    ),
                );
                design.stations[0].cards.push(sample::card(
                    "-A9",
                    "GEN.PLC-DI16",
                    vec![sample::channel("9", true, false, 0, "Door open")],
                ));
                design.stations[0].cards[2].channels[0].description = "Pump 1 run".into();
                studio.electrical_import = Dialog {
                    target: GVL.into(),
                    all: true,
                    ..Dialog::with_design(device, design)
                };
                save(&mut studio, "again");
                studio.electrical_import = Dialog {
                    open: true,
                    device,
                    found: vec![
                        "C:/Plants/Pumps/electrical/Cabinet 1.oecproj".into(),
                        "C:/Plants/Pumps/electrical/Cabinet 2.oec".into(),
                    ],
                    ..Default::default()
                };
                save(&mut studio, "found");
                studio.electrical_import = Dialog::default();
                let link = studio.instances[0].design.as_mut().expect("imported");
                link.located = "C:/Plants/Pumps/electrical/Cabinet 1.oecproj".into();
                studio
                    .electrical_watch
                    .show_for_test(link.located.clone(), "another");
                let svg = crate::ui_preview::render(&ctx, egui::vec2(420.0, 60.0), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.design_tree_row(ui, 0));
                });
                std::fs::write(
                    folder.join(format!("electrical-row-{language}-{name}.svg")),
                    svg,
                )
                .unwrap();
                if let Some(file) = std::env::var_os("PROCERION_DESIGN") {
                    let (fresh, device) = self::studio();
                    studio = fresh;
                    studio.electrical_import = Dialog {
                        target: GVL.into(),
                        ..Dialog::with_design(device, read_design(Path::new(&file)).unwrap())
                    };
                    save(&mut studio, "file");
                }
            }
        }
    }
}
