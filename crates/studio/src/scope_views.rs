//! Views of one's own in the scope (Studio 0.999.357): tabs beside the plots, each with panels
//! that can be dragged, split, stacked and closed. A panel is one of the scope's own (the plots,
//! the channels, the events), or one that an analysis of an installed package gives
//! (`scope_analysis`), such as a phasor diagram. A view keeps which channels the analysis reads
//! and its settings; the views belong to the PLC in the project.
use crate::i18n::{format, tr};
use crate::scope::{Scope, ViewMode};
use crate::scope_analysis::{installed, Analyser, Installed, Key};
use crate::scope_icons::{Glyph, IconButton};
use crate::theme;
use eframe::egui;
use egui_dock::{DockState, NodeIndex};
use plc_runtime_client::analysis::{Analyse, Description, Layout, Samples, MAX_SAMPLES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

pub const MAX_VIEWS: usize = 32;
const MAX_NAME_CHARS: usize = 40;
/// How long the list of installed analyses is kept.
const LIST: Duration = Duration::from_secs(5);
/// The scope's own panels.
const OWN: [(&str, &str); 9] = [
    ("scope.time", "Channels over time"),
    ("scope.xy", "XY"),
    ("scope.fft", "FFT"),
    ("scope.spectrogram", "Spectrogram"),
    ("scope.channels", "Channels and cursors"),
    ("scope.events", "Events"),
    ("scope.compare", "Compared records"),
    ("scope.records", "Records"),
    ("scope.sequence", "Sequence of events"),
];

/// A view as the project keeps it. Plain values come before the tables (TOML).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub name: String,
    /// The seconds in view, when the view has its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// The panels: `scope.time` and the like, or `<package>/<tool>:<panel>`.
    pub layout: Layout,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analyses: Vec<Use>,
}

/// An analysis in a view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Use {
    /// `<package>/<tool>`.
    pub tool: String,
    /// The channel (by path) of each input.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// The settings changed from their standard.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, String>,
}

/// A panel's tool and its id there; none for the scope's own.
fn split(panel: &str) -> Option<(&str, &str)> {
    panel.rsplit_once(':')
}

/// What a menu asks for.
enum Ask {
    Open(Option<usize>),
    New,
    /// The scope's own view for comparing records.
    Compare,
    /// The view `id` of the analysis `tool`.
    From { tool: String, id: String },
    Panel(String),
    Rename,
    Duplicate,
    Remove,
}

#[derive(Default)]
pub struct Boards {
    pub views: Vec<View>,
    pub active: Option<usize>,
    /// The panels as they stand on the screen, and the layout that was made from.
    dock: Option<(Layout, DockState<String>)>,
    /// The channels and settings beside the panels.
    setup: bool,
    rename: Option<String>,
    removing: bool,
    analysers: BTreeMap<String, Analyser>,
    /// Those that could not start, and why.
    failed: BTreeMap<String, String>,
    list: Option<(Instant, &'static str, Vec<Installed>)>,
    /// The channels the inputs were last proposed for.
    proposed: Option<(usize, Vec<String>)>,
}

impl Boards {
    pub fn active_name(&self) -> Option<String> {
        self.view().map(|v| v.name.clone())
    }

    fn view(&self) -> Option<&View> {
        self.views.get(self.active?)
    }

    fn view_mut(&mut self) -> Option<&mut View> {
        self.views.get_mut(self.active?)
    }

    /// A name no other view has.
    fn free_name(&self, base: &str) -> String {
        let taken = |name: &str| self.views.iter().any(|v| v.name.eq_ignore_ascii_case(name));
        if !taken(base) {
            return base.to_owned();
        }
        (2..).map(|n| format!("{base} {n}")).find(|name| !taken(name)).unwrap_or_default()
    }

    /// Whether the open view may be called `name`.
    fn name_error(&self, name: &str) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS || name.chars().any(char::is_control) {
            return Some(tr("A view has a name of 1 to 40 characters."));
        }
        let taken = self.views.iter().enumerate().any(|(n, v)| Some(n) != self.active && v.name.eq_ignore_ascii_case(name));
        taken.then(|| tr("Another view has this name."))
    }

    fn installed(&mut self) -> Vec<Installed> {
        let language = crate::i18n::code();
        if self.list.as_ref().is_none_or(|(at, l, _)| at.elapsed() > LIST || *l != language) {
            self.list = Some((Instant::now(), language, installed()));
        }
        self.list.as_ref().map(|(_, _, list)| list.clone()).unwrap_or_default()
    }

    /// The analysis `tool`, started when it is not running.
    fn analyser(&mut self, tool: &str, ctx: &egui::Context) -> Option<&mut Analyser> {
        if !self.analysers.contains_key(tool) && !self.failed.contains_key(tool) {
            let started = match self.installed().into_iter().find(|t| t.key == tool) {
                Some(found) => Analyser::start(&found, ctx),
                None => Err(format("The package of {} is not installed (Extensions).", &[tool])),
            };
            match started {
                Ok(analyser) => {
                    self.analysers.insert(tool.to_owned(), analyser);
                }
                Err(why) => {
                    self.failed.insert(tool.to_owned(), why);
                }
            }
        }
        let analyser = self.analysers.get_mut(tool)?;
        analyser.tick(ctx);
        Some(analyser)
    }

    /// Why `tool` gives nothing at all, when it does not run.
    fn trouble(&self, tool: &str) -> Option<&str> {
        self.failed.get(tool).or_else(|| self.analysers.get(tool)?.ended.as_ref()).map(String::as_str)
    }

    fn description(&self, tool: &str) -> Option<&Description> {
        self.analysers.get(tool)?.description.as_ref()
    }

    fn panel_name(&self, panel: &str) -> String {
        if let Some((_, name)) = OWN.iter().find(|(id, _)| *id == panel) {
            return tr(name).into();
        }
        split(panel)
            .and_then(|(tool, id)| self.description(tool)?.panels.iter().find(|p| p.id == id))
            .map_or_else(|| split(panel).map_or(panel, |(_, id)| id).to_owned(), |p| p.name.clone())
    }

    /// Puts `panel` in the open view, beside what is there.
    fn place(&mut self, panel: &str) {
        let Some(view) = self.view_mut() else { return };
        if view.layout.all().contains(&panel) {
            return;
        }
        if let Some((tool, _)) = split(panel) {
            if !view.analyses.iter().any(|u| u.tool == tool) {
                view.analyses.push(Use { tool: tool.into(), ..Default::default() });
            }
        }
        view.layout = if view.layout.all().is_empty() {
            Layout::tabs([panel])
        } else {
            Layout::beside(0.6, std::mem::take(&mut view.layout), Layout::tabs([panel]))
        };
        self.proposed = None;
    }
}

/// The dock for `layout`.
fn dock(layout: &Layout) -> DockState<String> {
    fn first(layout: &Layout) -> &Layout {
        layout.parts.first().map_or(layout, first)
    }
    fn build(tree: &mut egui_dock::Tree<String>, at: NodeIndex, layout: &Layout) {
        if let [a, b] = layout.parts.as_slice() {
            let split = if layout.stacked { egui_dock::Split::Below } else { egui_dock::Split::Right };
            let share = layout.share.unwrap_or(0.5).clamp(0.05, 0.95) as f32;
            let [left, right] = tree.split_tabs(at, split, share, first(b).panels.clone());
            build(tree, left, a);
            build(tree, right, b);
        } else if !layout.panels.is_empty() {
            tree.set_active_tab(at, egui_dock::TabIndex((layout.front as usize).min(layout.panels.len() - 1)));
        }
    }
    let mut state = DockState::new(first(layout).panels.clone());
    build(state.main_surface_mut(), NodeIndex::root(), layout);
    state
}

/// The layout as the dock has it now.
fn capture(tree: &egui_dock::Tree<String>, at: NodeIndex) -> Option<Layout> {
    if at.0 >= tree.len() {
        return None;
    }
    let part = |stacked: bool, fraction: f32| {
        // Thousandths, so a layout that nobody touched stays the same in the project.
        let share = ((f64::from(fraction) * 1000.).round() / 1000.).clamp(0.05, 0.95);
        match (capture(tree, at.left()), capture(tree, at.right())) {
            (Some(a), Some(b)) => Some(Layout { stacked, ..Layout::beside(share, a, b) }),
            (one, other) => one.or(other),
        }
    };
    match &tree[at] {
        egui_dock::Node::Empty => None,
        egui_dock::Node::Leaf { tabs, active, .. } => {
            (!tabs.is_empty()).then(|| Layout { front: active.0.min(tabs.len() - 1) as u32, ..Layout::tabs(tabs.iter().cloned()) })
        }
        egui_dock::Node::Horizontal { fraction, .. } => part(false, *fraction),
        egui_dock::Node::Vertical { fraction, .. } => part(true, *fraction),
    }
}

/// The channel whose name, or its end after a `_` or `.`, is one of `usual`.
fn usual_channel<'a>(usual: &[String], channels: &[&'a str]) -> Option<&'a str> {
    channels.iter().copied().find(|path| {
        let last = path.rsplit('.').next().unwrap_or(path);
        let starts = std::iter::once(0).chain(last.match_indices('_').map(|(n, _)| n + 1));
        starts.map(|n| last[n..].chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_ascii_lowercase()).any(|end| usual.contains(&end))
    })
}

/// Channels for the inputs that have none, each used once.
fn propose(description: &Description, inputs: &mut BTreeMap<String, String>, channels: &[&str]) {
    for input in &description.inputs {
        if inputs.contains_key(&input.id) {
            continue;
        }
        let free: Vec<&str> = channels.iter().copied().filter(|c| !inputs.values().any(|v| v == c)).collect();
        if let Some(path) = usual_channel(&input.usual_names, &free) {
            inputs.insert(input.id.clone(), path.to_owned());
        }
    }
}

struct Viewer<'a> {
    scope: &'a mut Scope,
    boards: &'a mut Boards,
    clicked: Option<f64>,
}

impl egui_dock::TabViewer for Viewer<'_> {
    type Tab = String;

    fn title(&mut self, tab: &mut String) -> egui::WidgetText {
        self.boards.panel_name(tab).into()
    }
    fn id(&mut self, tab: &mut String) -> egui::Id {
        egui::Id::new(("scope-panel", self.scope.id(), &*tab))
    }
    fn allowed_in_windows(&self, _: &mut String) -> bool {
        false
    }
    fn scroll_bars(&self, _: &String) -> [bool; 2] {
        [false, false]
    }
    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut String) {
        let id = egui::Id::new(("scope-panel-ui", self.scope.id(), &*tab));
        ui.push_id(id, |ui| match split(tab) {
            Some((tool, panel)) => self.analysed(ui, id, tool, panel),
            None => self.own(ui, tab),
        });
    }
}

impl Viewer<'_> {
    fn own(&mut self, ui: &mut egui::Ui, panel: &str) {
        let mode = match panel {
            "scope.time" => ViewMode::Time,
            "scope.xy" => ViewMode::Xy,
            "scope.fft" => ViewMode::Fft,
            "scope.spectrogram" => ViewMode::Spectrogram,
            "scope.compare" => {
                egui::Frame::new().inner_margin(4.).show(ui, |ui| self.scope.compare_ui(ui));
                return;
            }
            "scope.sequence" => {
                egui::Frame::new().inner_margin(6.).show(ui, |ui| self.scope.sequence_ui(ui));
                return;
            }
            _ => {
                egui::Frame::new().inner_margin(8.).show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        if panel == "scope.channels" {
                            self.scope.legend(ui);
                        } else if panel == "scope.records" {
                            self.scope.records_ui(ui);
                        } else if self.scope.has_events() {
                            self.scope.events_ui(ui, true);
                        } else {
                            theme::note(ui, tr("No events in the recording."));
                        }
                    });
                });
                return;
            }
        };
        egui::Frame::new().inner_margin(4.).show(ui, |ui| {
            self.scope.mode_row(ui, mode);
            let size = ui.available_size().max(egui::vec2(60., 60.));
            self.scope.plot_as(ui, size, mode);
        });
    }

    fn analysed(&mut self, ui: &mut egui::Ui, id: egui::Id, tool: &str, panel: &str) {
        if let Some(why) = self.boards.trouble(tool).map(str::to_owned) {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.3).min(60.));
                ui.colored_label(theme::error(), why);
                if ui.button(tr("Try again")).clicked() {
                    self.boards.analysers.remove(tool);
                    self.boards.failed.remove(tool);
                    self.boards.list = None;
                }
            });
            return;
        }
        let Some(analyser) = self.boards.analysers.get(tool) else { return };
        let missing = analyser.description.as_ref().is_some_and(|d| {
            let inputs = self.boards.view().and_then(|v| v.analyses.iter().find(|u| u.tool == tool)).map(|u| &u.inputs);
            d.inputs.iter().any(|i| i.required && !inputs.is_some_and(|m| m.get(&i.id).is_some_and(|p| self.scope.channels.iter().any(|c| c.path == *p))))
        });
        if missing {
            return crate::scope_panels::note(ui, tr("Choose the channels to analyse under «Channels and settings»."));
        }
        match analyser.report.as_ref().map(|r| r.panels.get(panel)) {
            Some(Some(content)) => {
                if let Some(t) = crate::scope_panels::show(ui, id, content, self.scope.cursor_a()) {
                    self.clicked = Some(t);
                }
            }
            Some(None) => crate::scope_panels::note(ui, tr("The analysis gives nothing here now.")),
            None if !analyser.problem.is_empty() => crate::scope_panels::note(ui, &analyser.problem),
            None if !self.scope.has_samples() => crate::scope_panels::note(ui, tr("Press Record, or open a recording under File.")),
            None => crate::scope_panels::note(ui, tr("Working it out…")),
        }
    }
}

impl Scope {
    /// Opens the view called `name`; none, or one that is gone: the plots.
    pub(crate) fn open_board(&mut self, name: Option<&str>) {
        let index = name.and_then(|name| self.boards.views.iter().position(|v| v.name == name));
        self.show_board(index);
    }

    fn show_board(&mut self, index: Option<usize>) {
        if index == self.boards.active {
            return;
        }
        self.boards.active = index;
        self.boards.dock = None;
        self.boards.proposed = None;
        self.boards.rename = None;
        if let Some(seconds) = self.boards.view().and_then(|v| v.seconds) {
            self.set_window(seconds);
        }
    }

    /// The tabs over the toolbar: the plots, the views, and a new one.
    pub(crate) fn view_tabs(&mut self, ui: &mut egui::Ui) {
        let mut ask = None;
        theme::tab_strip(ui, |ui| {
            if theme::panel_tab(ui, self.boards.active.is_none(), tr("Plots")).clicked() {
                ask = Some(Ask::Open(None));
            }
            for (n, view) in self.boards.views.iter().enumerate() {
                let tab = theme::panel_tab(ui, self.boards.active == Some(n), &view.name);
                if tab.clicked() {
                    ask = Some(Ask::Open(Some(n)));
                }
            }
            theme::flat(ui);
            let full = self.boards.views.len() >= MAX_VIEWS;
            ui.add_enabled_ui(!full, |ui| {
                ui.menu_button(tr("+ View"), |ui| self.new_view_menu(ui, &mut ask))
                    .response
                    .on_hover_text(tr("A view of your own: panels you place as you like, also from installed analyses"));
            });
        });
        self.carry_out(ask);
        if self.boards.active.is_some() {
            ui.push_id("board-bar", |ui| self.board_bar(ui));
        }
    }

    fn new_view_menu(&mut self, ui: &mut egui::Ui, ask: &mut Option<Ask>) {
        if ui.button(tr("Empty view")).clicked() {
            *ask = Some(Ask::New);
            ui.close_menu();
        }
        if ui.button(tr("Events and comparison")).on_hover_text(tr("Records of relays (COMTRADE), saved recordings and this one on one time axis, with one list of events")).clicked() {
            *ask = Some(Ask::Compare);
            ui.close_menu();
        }
        let tools = self.boards.installed();
        for tool in &tools {
            ui.separator();
            theme::note(ui, &tool.name).on_hover_text(&tool.description);
            self.boards.analyser(&tool.key, ui.ctx());
            if let Some(why) = self.boards.trouble(&tool.key) {
                ui.colored_label(theme::warning(), why);
            } else if let Some(description) = self.boards.description(&tool.key) {
                for view in &description.views {
                    if ui.button(&view.name).clicked() {
                        *ask = Some(Ask::From { tool: tool.key.clone(), id: view.id.clone() });
                        ui.close_menu();
                    }
                }
            } else {
                ui.spinner();
            }
        }
        if tools.is_empty() {
            ui.separator();
            theme::note(ui, tr("Packages can bring analyses with views of their own (Extensions)."));
        }
    }

    /// The open view's own row: its panels, channels and settings, and the view itself.
    fn board_bar(&mut self, ui: &mut egui::Ui) {
        let mut ask = None;
        ui.horizontal_wrapped(|ui| {
            ui.menu_button(tr("+ Panel"), |ui| self.panel_menu(ui, &mut ask));
            let analyses = self.boards.view().is_some_and(|v| !v.analyses.is_empty());
            if analyses && ui.add(IconButton::new(Glyph::Settings, tr("Channels and settings")).selected(self.boards.setup)).clicked() {
                self.boards.setup = !self.boards.setup;
            }
            ui.menu_button(tr("This view"), |ui| {
                for (label, what) in [(tr("Gi nytt navn …"), Ask::Rename), (tr("Dupliser"), Ask::Duplicate), (tr("Slett …"), Ask::Remove)] {
                    if ui.button(label).clicked() {
                        ask = Some(what);
                        ui.close_menu();
                    }
                }
            });
            let mut told: Vec<&str> = Vec::new();
            for used in self.boards.view().map(|v| v.analyses.as_slice()).unwrap_or_default() {
                if let Some(report) = self.boards.analysers.get(&used.tool).and_then(|a| a.report.as_ref()) {
                    told.push(&report.message);
                }
            }
            let told = told.join(" ");
            if !told.trim().is_empty() {
                theme::note(ui, told);
            }
        });
        self.carry_out(ask);
        self.board_dialogs(ui.ctx());
    }

    fn panel_menu(&mut self, ui: &mut egui::Ui, ask: &mut Option<Ask>) {
        let there: Vec<String> = self.boards.view().map(|v| v.layout.all().into_iter().map(str::to_owned).collect()).unwrap_or_default();
        let mut item = |ui: &mut egui::Ui, panel: String, name: &str| {
            let placed = there.contains(&panel);
            if ui.add_enabled(!placed, egui::Button::new(name)).on_disabled_hover_text(tr("The view has this panel.")).clicked() {
                *ask = Some(Ask::Panel(panel));
                ui.close_menu();
            }
        };
        theme::note(ui, tr("Skop"));
        for (id, name) in OWN {
            item(ui, id.into(), tr(name));
        }
        for tool in self.boards.installed() {
            ui.menu_button(&tool.name, |ui| {
                self.boards.analyser(&tool.key, ui.ctx());
                if let Some(why) = self.boards.trouble(&tool.key) {
                    ui.colored_label(theme::warning(), why);
                } else if let Some(description) = self.boards.description(&tool.key) {
                    for panel in &description.panels {
                        item(ui, format!("{}:{}", tool.key, panel.id), &panel.name);
                    }
                } else {
                    ui.spinner();
                }
            });
        }
    }

    fn carry_out(&mut self, ask: Option<Ask>) {
        let Some(ask) = ask else { return };
        match ask {
            Ask::Open(index) => self.show_board(index),
            Ask::New => {
                let name = self.boards.free_name(tr("My view"));
                self.add_board(View { name, layout: Layout::tabs(["scope.time"]), ..Default::default() });
            }
            Ask::Compare => {
                let name = self.boards.free_name(tr("Events and comparison"));
                let left = Layout::stacked(0.68, Layout::tabs(["scope.compare"]), Layout::tabs(["scope.sequence"]));
                self.add_board(View { name, layout: Layout::beside(0.74, left, Layout::tabs(["scope.records"])), ..Default::default() });
            }
            Ask::From { tool, id } => {
                let Some(view) = self.boards.description(&tool).and_then(|d| d.views.iter().find(|v| v.id == id)).cloned() else { return };
                let layout = view.layout.renamed(&|panel| if panel.starts_with("scope.") { panel.to_owned() } else { format!("{tool}:{panel}") });
                let name = self.boards.free_name(&view.name);
                self.add_board(View { name, seconds: view.seconds, layout, analyses: vec![Use { tool, ..Default::default() }] });
                self.boards.setup = true;
            }
            Ask::Panel(panel) => self.boards.place(&panel),
            Ask::Rename => self.boards.rename = self.boards.active_name(),
            Ask::Duplicate => {
                if let Some(view) = self.boards.view().cloned().filter(|_| self.boards.views.len() < MAX_VIEWS) {
                    let name = self.boards.free_name(&view.name);
                    self.add_board(View { name, ..view });
                }
            }
            Ask::Remove => self.boards.removing = true,
        }
    }

    fn add_board(&mut self, view: View) {
        self.boards.views.push(view);
        self.show_board(Some(self.boards.views.len() - 1));
    }

    /// The open view gets `name`, also in the traces that open it.
    fn rename_board(&mut self, name: &str) {
        let Some(view) = self.boards.view_mut() else { return };
        let old = std::mem::replace(&mut view.name, name.trim().to_owned());
        for view in self.traces.iter_mut().filter_map(|t| t.view.as_mut()) {
            if view.board.as_ref() == Some(&old) {
                view.board = Some(name.trim().to_owned());
            }
        }
    }

    fn board_dialogs(&mut self, ctx: &egui::Context) {
        let Some(name) = self.boards.active_name() else { return };
        if let Some(mut text) = self.boards.rename.take() {
            let (mut done, mut cancel) = (false, false);
            let error = self.boards.name_error(&text);
            let closed = procerion_ui::dialog(ctx, tr("Name of the view"), 360., |ui| {
                let field = ui.add(theme::field(&mut text).desired_width(f32::INFINITY));
                done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && error.is_none();
                if let Some(error) = error {
                    ui.colored_label(theme::warning(), error);
                }
                crate::page::dialog_buttons(ui, |ui| {
                    done |= crate::page::primary(ui, error.is_none(), tr("Lagre")).clicked();
                    cancel = ui.button(tr("Avbryt")).clicked();
                });
            });
            // The field may have changed in this frame: the name is judged again.
            if done && self.boards.name_error(&text).is_none() {
                self.rename_board(&text);
            } else if !closed && !cancel {
                self.boards.rename = Some(text);
            }
        }
        if self.boards.removing {
            let (mut remove, mut cancel) = (false, false);
            let closed = procerion_ui::dialog(ctx, tr("Delete the view?"), 380., |ui| {
                ui.label(format("The view {} with its panels and settings is deleted. The channels and the recording stay.", &[&name]));
                crate::page::dialog_buttons(ui, |ui| {
                    remove = crate::page::danger(ui, true, tr("Slett")).clicked();
                    cancel = ui.button(tr("Avbryt")).clicked();
                });
            });
            if remove {
                if let Some(index) = self.boards.active {
                    self.show_board(None);
                    self.boards.views.remove(index);
                }
            }
            self.boards.removing = !(remove || cancel || closed);
        }
    }

    /// The open view: its panels, and beside them the channels and settings.
    pub(crate) fn board_ui(&mut self, ui: &mut egui::Ui) {
        let mut boards = std::mem::take(&mut self.boards);
        self.feed(&mut boards, ui.ctx());
        let area = ui.available_rect_before_wrap();
        let analyses = boards.view().is_some_and(|v| !v.analyses.is_empty());
        ui.horizontal_top(|ui| {
            let height = ui.available_height().max(200.);
            let side = if boards.setup && analyses { 310_f32.min(ui.available_width() * 0.4) } else { 0. };
            let width = (ui.available_width() - side - if side > 0. { 14. } else { 0. }).max(160.);
            ui.allocate_ui_with_layout(egui::vec2(width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_size(egui::vec2(width, height));
                self.board_panels(&mut boards, ui);
            });
            if side > 0. {
                ui.separator();
                ui.allocate_ui_with_layout(egui::vec2(side, height), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::ScrollArea::vertical().id_salt(("scope-setup", self.id())).auto_shrink([false, false]).show(ui, |ui| {
                        self.board_setup(&mut boards, ui);
                    });
                });
            }
        });
        // A variable dropped on any panel becomes a channel; the plot over time took its own.
        if ui.rect_contains_pointer(area) && ui.input(|i| i.pointer.any_released()) {
            if let Some(signal) = egui::DragAndDrop::take_payload::<crate::watch_trend::Signal>(ui.ctx()) {
                self.take_signal(&signal);
            }
        }
        if let Some(seconds) = self.chosen_window() {
            if let Some(view) = boards.view_mut().filter(|v| v.seconds != Some(seconds)) {
                view.seconds = Some(seconds);
            }
        }
        self.boards = boards;
    }

    fn board_panels(&mut self, boards: &mut Boards, ui: &mut egui::Ui) {
        let Some(layout) = boards.view().map(|v| v.layout.clone()) else { return };
        if layout.all().is_empty() || layout.check().is_err() {
            boards.dock = None;
            crate::page::empty(ui, crate::icons::Icon::Trace, tr("The view is empty"), tr("Add panels with «+ Panel», and drag them by their names to where you want them."), None);
            return;
        }
        let mut state = match boards.dock.take() {
            Some((made, state)) if made == layout => state,
            _ => dock(&layout),
        };
        let mut viewer = Viewer { scope: self, boards, clicked: None };
        egui_dock::DockArea::new(&mut state)
            .id(egui::Id::new(("scope-board", viewer.scope.id())))
            .style(theme::dock_style(ui.ctx()))
            .show_leaf_collapse_buttons(false)
            .show_leaf_close_all_buttons(false)
            .show_inside(ui, &mut viewer);
        if let Some(t) = viewer.clicked {
            self.place_cursor_a(t);
        }
        let now = capture(state.main_surface(), NodeIndex::root()).unwrap_or_default();
        if let Some(view) = boards.view_mut().filter(|v| v.layout != now) {
            view.layout = now.clone();
        }
        boards.dock = Some((now, state));
    }

    /// Runs the open view's analyses and gives them the samples in view.
    fn feed(&mut self, boards: &mut Boards, ctx: &egui::Context) {
        let Some(active) = boards.active else { return };
        let used: Vec<String> = boards.view().map(|v| v.analyses.iter().map(|u| u.tool.clone()).collect()).unwrap_or_default();
        let paths: Vec<String> = self.channels.iter().filter(|c| c.kind != "BOOL").map(|c| c.path.clone()).collect();
        for tool in &used {
            boards.analyser(tool, ctx);
        }
        // Once per view and set of channels, so an input the user empties stays empty.
        let described = used.iter().all(|t| boards.description(t).is_some() || boards.trouble(t).is_some());
        let state = (active, paths);
        if described && boards.proposed.as_ref() != Some(&state) {
            let names: Vec<&str> = state.1.iter().map(String::as_str).collect();
            for (n, tool) in used.iter().enumerate() {
                let mut inputs = boards.views[active].analyses[n].inputs.clone();
                if let Some(description) = boards.description(tool) {
                    propose(description, &mut inputs, &names);
                }
                boards.views[active].analyses[n].inputs = inputs;
            }
            boards.proposed = Some(state);
        }
        for (n, tool) in used.iter().enumerate() {
            let shown = boards.views[active].layout.all().iter().any(|p| split(p).is_some_and(|(t, _)| t == tool));
            let Some(description) = boards.description(tool).filter(|_| shown) else { continue };
            let chosen = &boards.views[active].analyses[n];
            let channels: BTreeMap<String, usize> = chosen
                .inputs
                .iter()
                .filter(|(id, _)| description.inputs.iter().any(|i| i.id == **id))
                .filter_map(|(id, path)| Some((id.clone(), self.channels.iter().position(|c| c.path == *path)?)))
                .collect();
            if description.inputs.iter().any(|i| i.required && !channels.contains_key(&i.id)) || !self.has_samples() {
                continue;
            }
            let settings = description.settings.iter().map(|s| (s.id.clone(), chosen.settings.get(&s.id).unwrap_or(&s.standard).clone())).collect();
            let most = match description.max_samples {
                0 => MAX_SAMPLES,
                n => n.min(MAX_SAMPLES),
            };
            let (rows, at_s) = self.analysis_rows(most as usize);
            let key = Key { revision: self.revision(), rows, at_s, channels, settings, language: crate::i18n::code() };
            let Some(analyser) = boards.analysers.get_mut(tool).filter(|a| a.wants(&key, ctx)) else { continue };
            let inputs = key
                .channels
                .iter()
                .map(|(id, c)| (id.clone(), Samples { name: self.channels[*c].path.clone(), values: self.values_in(*c, key.rows.clone()) }))
                .collect();
            let request = Analyse {
                id: 0,
                language: key.language.into(),
                settings: key.settings.clone(),
                at_s,
                times_s: self.seconds_in(key.rows.clone()),
                inputs,
            };
            analyser.ask(key, request);
        }
    }

    /// The channel of each input and the settings, per analysis of the open view.
    fn board_setup(&mut self, boards: &mut Boards, ui: &mut egui::Ui) {
        let Some(active) = boards.active else { return };
        let paths: Vec<&str> = self.channels.iter().filter(|c| c.kind != "BOOL").map(|c| c.path.as_str()).collect();
        for n in 0..boards.views[active].analyses.len() {
            let mut used = boards.views[active].analyses[n].clone();
            let Some(description) = boards.description(&used.tool) else {
                if let Some(why) = boards.trouble(&used.tool) {
                    ui.colored_label(theme::warning(), why);
                }
                continue;
            };
            ui.push_id(n, |ui| {
                let room = (ui.available_width() - 175.).clamp(70., 130.);
                ui.label(egui::RichText::new(tr("Channels")).strong());
                if paths.is_empty() {
                    theme::note(ui, tr("The scope has no channels yet: drag variables here from Watch."));
                }
                egui::Grid::new("inputs").num_columns(2).spacing([8., 5.]).show(ui, |ui| {
                    for input in &description.inputs {
                        let chosen = used.inputs.get(&input.id).cloned();
                        let gone = chosen.as_deref().is_some_and(|p| !paths.contains(&p));
                        let name = egui::RichText::new(&input.name);
                        let alarm = gone || (input.required && chosen.is_none());
                        ui.label(if alarm { name.color(theme::warning()) } else { name }).on_hover_text(&input.hint);
                        let shown = chosen.as_deref().map_or(tr("(none)").to_owned(), short);
                        let list = egui::ComboBox::from_id_salt(&input.id).width(room).truncate().selected_text(shown).show_ui(ui, |ui| {
                            if ui.selectable_label(chosen.is_none(), tr("(none)")).clicked() {
                                used.inputs.remove(&input.id);
                            }
                            for path in &paths {
                                if ui.selectable_label(chosen.as_deref() == Some(*path), *path).clicked() {
                                    used.inputs.insert(input.id.clone(), (*path).to_owned());
                                }
                            }
                        });
                        if let Some(path) = &chosen {
                            list.response.on_hover_text(if gone { format("{} is not a channel of the scope now.", &[path]) } else { path.clone() });
                        }
                        ui.end_row();
                    }
                });
                if !description.settings.is_empty() {
                    ui.add_space(8.);
                    ui.label(egui::RichText::new(tr("Settings")).strong());
                }
                egui::Grid::new("settings").num_columns(2).spacing([8., 5.]).show(ui, |ui| {
                    for setting in &description.settings {
                        ui.label(&setting.name).on_hover_text(&setting.hint);
                        let mut value = used.settings.get(&setting.id).unwrap_or(&setting.standard).clone();
                        if setting.choices.is_empty() {
                            let mut number = value.parse::<f64>().unwrap_or(0.);
                            let (low, high) = setting.range.unwrap_or((f64::MIN, f64::MAX));
                            if ui.add(egui::DragValue::new(&mut number).range(low..=high)).changed() {
                                value = number.to_string();
                            }
                        } else {
                            let shown = setting.choices.iter().find(|c| c.value == value).map_or(value.clone(), |c| c.name.clone());
                            egui::ComboBox::from_id_salt(&setting.id).width(room).truncate().selected_text(shown).show_ui(ui, |ui| {
                                for choice in &setting.choices {
                                    ui.selectable_value(&mut value, choice.value.clone(), &choice.name);
                                }
                            });
                        }
                        if value == setting.standard {
                            used.settings.remove(&setting.id);
                        } else {
                            used.settings.insert(setting.id.clone(), value);
                        }
                        ui.end_row();
                    }
                });
            });
            if boards.views[active].analyses[n] != used {
                boards.views[active].analyses[n] = used;
            }
        }
    }
}

/// The end of a long path.
fn short(path: &str) -> String {
    let parts: Vec<&str> = path.split('.').collect();
    parts[parts.len().saturating_sub(2)..].join(".")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use plc_runtime_client::analysis::{Input, PanelInfo, Setting, FORMAT};

    fn description() -> Description {
        let input = |id: &str, required: bool| Input { id: id.into(), name: id.to_uppercase(), required, usual_names: vec![id.replace('u', "ul"), id.into()], ..Default::default() };
        Description {
            format: FORMAT,
            inputs: vec![input("u1", true), input("u2", false)],
            settings: vec![Setting { id: "periods".into(), name: "Periods".into(), standard: "10".into(), range: Some((2., 200.)), ..Default::default() }],
            panels: vec![PanelInfo { id: "phasors".into(), name: "Phasor diagram".into() }],
            views: vec![plc_runtime_client::analysis::View {
                id: "phasors".into(),
                name: "Phasors".into(),
                seconds: Some(0.2),
                layout: Layout::stacked(0.7, Layout::tabs(["phasors"]), Layout::tabs(["scope.time"])),
            }],
            ..Default::default()
        }
    }

    fn scope() -> Scope {
        let mut scope = Scope::default();
        scope.configure(Some(&crate::scope::tests_artifact()));
        for (path, kind) in [("MAIN.SPEED", "REAL"), ("MAIN.LEVEL", "INT"), ("MAIN.RUN", "BOOL")] {
            scope.add(path, kind);
        }
        scope.feed_for_test(crate::scope::tests_block(400));
        scope
    }

    fn frame(ctx: &egui::Context, scope: &mut Scope) {
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 800.))), ..Default::default() };
        let _ = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["Fast".into()], true, false));
        });
    }

    #[test]
    fn a_layout_goes_through_the_dock_and_the_project_unchanged() {
        let layout = Layout::stacked(
            0.7,
            Layout::beside(0.36, Layout::tabs(["a"]), Layout::beside(0.334, Layout::tabs(["b"]), Layout { front: 1, ..Layout::tabs(["c", "d"]) })),
            Layout::tabs(["scope.time"]),
        );
        let state = dock(&layout);
        assert_eq!(capture(state.main_surface(), NodeIndex::root()), Some(layout.clone()));
        let inputs = [("u1".to_owned(), "MAIN.UL1".to_owned())].into();
        let view = View { name: "Phasors".into(), seconds: Some(0.2), layout, analyses: vec![Use { tool: "org.example/x".into(), inputs, settings: [("periods".to_owned(), "5".to_owned())].into() }] };
        let text = toml::to_string(&view).unwrap();
        assert_eq!(toml::from_str::<View>(&text).unwrap(), view, "{text}");
    }

    #[test]
    fn inputs_are_proposed_from_the_names_of_the_channels() {
        let usual = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let channels = ["MAIN.R1_S9_AI1", "MAIN.GRID_U_L1", "MAIN.UL2", "MAIN.QU3"];
        assert_eq!(usual_channel(&usual(&["ul1"]), &channels), Some("MAIN.GRID_U_L1"));
        assert_eq!(usual_channel(&usual(&["ul2"]), &channels), Some("MAIN.UL2"));
        // «AI1» is an analog input, not I1, and «QU3» not U3.
        assert_eq!(usual_channel(&usual(&["i1", "u3"]), &channels), None);
    }

    #[test]
    fn a_view_of_an_analysis_is_added_changed_and_opened_by_its_trace() {
        let ctx = egui::Context::default();
        let mut scope = scope();
        let tool = "org.example.power/power";
        scope.boards.analysers.insert(tool.into(), Analyser::for_test(description()));
        scope.carry_out(Some(Ask::From { tool: tool.into(), id: "phasors".into() }));
        assert_eq!(scope.boards.active_name().as_deref(), Some("Phasors"));
        assert_eq!(scope.boards.views[0].layout.all(), ["org.example.power/power:phasors", "scope.time"]);
        assert_eq!(scope.boards.panel_name("org.example.power/power:phasors"), "Phasor diagram");
        frame(&ctx, &mut scope);
        frame(&ctx, &mut scope);
        let untouched = scope.boards.views[0].layout.clone();
        assert_eq!(untouched.share, Some(0.7), "drawing alone changes nothing");
        // A panel more, and one the view has already.
        scope.carry_out(Some(Ask::Panel("scope.events".into())));
        scope.carry_out(Some(Ask::Panel("scope.events".into())));
        frame(&ctx, &mut scope);
        assert_eq!(scope.boards.views[0].layout.all().len(), 3);
        // A trace keeps the view, also through a new name.
        scope.new_trace("Grid").unwrap();
        scope.rename_board("Vectors");
        assert!(!scope.trace_changed());
        scope.show_board(None);
        scope.stop_for_test();
        assert!(scope.open_trace(0, None));
        assert_eq!(scope.boards.active_name().as_deref(), Some("Vectors"));
        assert_eq!(scope.boards.free_name("vectors"), "vectors 2");
        assert!(scope.boards.name_error(" ").is_some() && scope.boards.name_error("Vectors").is_none());
    }

    #[test]
    fn a_tool_that_is_not_installed_is_told_in_its_panel() {
        let ctx = egui::Context::default();
        let mut scope = scope();
        scope.boards.views = vec![View { name: "Old".into(), layout: Layout::tabs(["org.example.gone/x:y"]), analyses: vec![Use { tool: "org.example.gone/x".into(), ..Default::default() }], ..Default::default() }];
        scope.open_board(Some("Old"));
        frame(&ctx, &mut scope);
        assert!(scope.boards.trouble("org.example.gone/x").unwrap().contains("org.example.gone/x"));
        scope.open_board(Some("no such view"));
        assert_eq!(scope.boards.active, None);
    }

    /// A 50 Hz network with a little unbalance and harmonics, a sample every millisecond.
    pub(crate) fn network() -> Scope {
        let mut scope = Scope::default();
        let names = ["GRID.UL1", "GRID.UL2", "GRID.UL3", "GRID.IL1", "GRID.IL2", "GRID.IL3"];
        let mut artifact = crate::scope::tests_artifact();
        artifact.variables = names.iter().map(|p| crate::build::Variable { array: 0, element: 0, path: (*p).into(), kind: "REAL".into(), size: 4, address: None }).collect();
        scope.configure(Some(&artifact));
        for name in names {
            scope.add(name, "REAL");
        }
        let times: Vec<u64> = (0..2000).map(|i| i * 1_000_000).collect();
        let wave = |rms: f64, degrees: f64, fifth: f64| {
            times
                .iter()
                .map(|&t| {
                    let x = std::f64::consts::TAU * 50. * (t as f64 / 1e9) + f64::to_radians(degrees);
                    rms * std::f64::consts::SQRT_2 * (x.cos() + fifth * (5. * x).cos())
                })
                .collect::<Vec<f64>>()
        };
        let values = vec![wave(230., 40., 0.03), wave(226., -81., 0.03), wave(232., 159., 0.03), wave(10., 10., 0.12), wave(10.4, -110., 0.12), wave(9.7, 130., 0.12)];
        scope.feed_for_test(plc_runtime_client::scope::ScopeData { recording: 1, values, next: 2000, times_ns: times, running: true, ..Default::default() });
        scope
    }

    /// Draws until the analysis has answered for what is in view.
    fn settle(ctx: &egui::Context, scope: &mut Scope) {
        for _ in 0..80 {
            frame(ctx, scope);
            std::thread::sleep(Duration::from_millis(50));
            if scope.boards.analysers.values().any(|a| a.report.is_some() && !a.report.as_ref().unwrap().panels.is_empty()) {
                break;
            }
        }
    }

    /// The power analysis as installed: `scripts/build-power-extension.ps1` first, and
    /// PROCERION_PACKAGES set to the repository's packages.
    #[test]
    #[ignore = "needs the built package org.procerion.power"]
    fn the_power_analysis_draws_its_views() {
        const TOOL: &str = "org.procerion.power/power";
        let languages = crate::ui_preview::languages();
        // Studio's own texts first: a package's texts alone would otherwise be the catalogue.
        tr("Lagre");
        for language in &languages {
            assert!(procerion_i18n::set_code(language));
            for (theme, colours) in [("dark", theme::Theme::Dark), ("light", theme::Theme::Green)] {
                let ctx = egui::Context::default();
                theme::set_for_test(&ctx, colours);
                for id in ["phasors", "quality"] {
                    let mut scope = network();
                    for _ in 0..80 {
                        if scope.boards.analyser(TOOL, &ctx).is_some_and(|a| a.description.is_some()) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                    assert_eq!(scope.boards.trouble(TOOL), None);
                    scope.carry_out(Some(Ask::From { tool: TOOL.into(), id: id.into() }));
                    scope.boards.setup = id == "quality";
                    settle(&ctx, &mut scope);
                    assert_eq!(scope.boards.views[0].analyses[0].inputs.len(), 6, "{:?}", scope.boards.views[0].analyses);
                    let analyser = &scope.boards.analysers[TOOL];
                    let report = analyser.report.as_ref().unwrap_or_else(|| panic!("{:?} {:?}", analyser.problem, analyser.ended));
                    assert!(report.panels.contains_key("phasors"));
                    if let Some(folder) = procerion_ui::preview::folder() {
                        let picture = crate::ui_preview::render(&ctx, egui::vec2(1500., 950.), |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                        });
                        std::fs::write(folder.join(format!("board-{id}-{theme}-{language}.svg")), picture).unwrap();
                        let picture = crate::ui_preview::render(&ctx, egui::vec2(900., 600.), |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                        });
                        std::fs::write(folder.join(format!("board-{id}-small-{theme}-{language}.svg")), picture).unwrap();
                    }
                }
            }
        }
    }

    /// The view for comparing records, as the menu makes it.
    pub(crate) fn comparison() -> Scope {
        let mut scope = Scope::default();
        scope.carry_out(Some(Ask::Compare));
        for record in crate::records::two_relays() {
            scope.records.add(record).unwrap();
        }
        scope
    }

    #[test]
    fn records_are_compared_in_a_view_of_their_own() {
        let ctx = egui::Context::default();
        let mut scope = Scope::default();
        scope.carry_out(Some(Ask::Compare));
        frame(&ctx, &mut scope);
        let mut scope = comparison();
        scope.boards.views[0].layout = Layout::tabs(["scope.compare"]);
        frame(&ctx, &mut scope);
        frame(&ctx, &mut scope);
        let before = scope.records.view;
        // A click in the plot places the marker, the wheel zooms around the pointer.
        let at = egui::pos2(700., 400.);
        let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        let wheel = egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0., 60.), modifiers: Default::default() };
        for events in [vec![egui::Event::PointerMoved(at)], vec![button(true)], vec![button(false)], vec![wheel], vec![], vec![]] {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200., 800.))), events, ..Default::default() };
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["Fast".into()], true, false));
            });
        }
        let marker = scope.records.marker.expect("a click places the marker");
        let (start, end) = scope.records.view;
        assert!(end - start < before.1 - before.0 && (start..end).contains(&marker), "{before:?} {start} {end} {marker}");
    }

    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_comparison() {
        let folder = procerion_ui::preview::folder().expect("PROCERION_UI_PREVIEW");
        tr("Lagre");
        for language in crate::ui_preview::languages() {
            assert!(procerion_i18n::set_code(&language));
            for (theme, colours) in [("dark", theme::Theme::Dark), ("light", theme::Theme::Green)] {
                let ctx = egui::Context::default();
                theme::set_for_test(&ctx, colours);
                let mut scope = comparison();
                scope.records.align(crate::records::Align::Waveform);
                scope.records.selected = Some(3);
                scope.records.marker = Some(scope.records.events[3].t);
                let picture = crate::ui_preview::render(&ctx, egui::vec2(1600., 1000.), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| scope.show(ui, &["MainTask".into()], true, false));
                });
                std::fs::write(folder.join(format!("compare-{theme}-{language}.svg")), picture).unwrap();
            }
        }
    }
}
