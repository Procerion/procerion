//! Dockable panels: the project tree, the documents, Symbols/Properties, the message panel,
//! Watch, and (Studio 0.999.131) the I/O configuration and the device view are panes of an
//! `egui_dock` layout. They can be dragged, split, stacked as tabs
//! and floated as windows. The user can go back to a ready-made workspace at any time
//! ("Reset layout"), and save layouts of their own by name.
//!
//! The layout is kept per user in `.studio/layouts.json`, as the rest of Studio's local settings.
//! A file that cannot be read, or a layout without the documents pane, falls back to the default.
use egui_dock::{DockState, NodeIndex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

fn file() -> std::path::PathBuf {
    plc_studio::state::path("layouts.json")
}
pub const MAX_SAVED: usize = 20;
pub const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Pane {
    /// The project tree.
    Project,
    /// The open documents with their own tab strip; always there, never in a floating window.
    Documents,
    /// Symbols, Properties and the Ladder toolbox.
    Inspector,
    /// Messages, Output, Diagnostics and Task analysis.
    Messages,
    /// Watch: live values, force and the graph.
    Watch,
    /// A document opened beside the others ("Open beside"). It belongs to the open project, so
    /// it is never saved with a layout, except I/O and the device view (`Io`, `DeviceView`).
    #[serde(skip)]
    Document(crate::Tab),
    /// The I/O configuration in a pane of its own, as a layout saves it (Studio 0.999.131). In
    /// the dock it is `Document(Tab::Io)`; see `resolve`.
    Io,
    /// The device view in a pane of its own, as a layout saves it.
    DeviceView,
}

impl Pane {
    pub fn title(self) -> &'static str {
        match self {
            Pane::Project => crate::i18n::tr("Project"),
            Pane::Documents => crate::i18n::tr("Documents"),
            Pane::Inspector => crate::i18n::tr("Symbols and properties"),
            Pane::Messages => crate::i18n::tr("Meldinger"),
            Pane::Watch => crate::i18n::tr("Watch"),
            Pane::Document(_) => crate::i18n::tr("Documents"),
            Pane::Io => crate::i18n::tr("I/O-konfigurasjon"),
            Pane::DeviceView => crate::i18n::tr("Enhetsvisning"),
        }
    }

    /// The pane as a layout saves it: I/O and the device view by name, other documents not.
    fn saved(self) -> Option<Pane> {
        match self {
            Pane::Document(tab) => kept(tab),
            pane => Some(pane),
        }
    }
}

/// The documents a layout keeps in panes of their own.
fn kept(tab: crate::Tab) -> Option<Pane> {
    match tab {
        crate::Tab::Io => Some(Pane::Io),
        crate::Tab::DeviceView => Some(Pane::DeviceView),
        _ => None,
    }
}

/// Whether a layout keeps `tab` in its pane: it is opened again rather than its pane removed.
pub fn kept_in_layout(tab: crate::Tab) -> bool {
    kept(tab).is_some()
}

/// The saved I/O and device view panes as the documents they show.
fn resolve(state: &mut DockState<Pane>) {
    for (_, pane) in state.iter_all_tabs_mut() {
        match *pane {
            Pane::Io => *pane = Pane::Document(crate::Tab::Io),
            Pane::DeviceView => *pane = Pane::Document(crate::Tab::DeviceView),
            _ => {}
        }
    }
}

/// The ready-made layouts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Workspace {
    /// Tree left, documents in the middle, Symbols/Properties right, messages and Watch as tabs
    /// below: the default.
    Programming,
    /// Tree left, documents above a tall Watch with the messages beside it, no Symbols/Properties.
    Commissioning,
    /// Tree left, documents above Watch and the messages, the device view beside them: live
    /// values and the modules at once (Studio 0.999.131).
    Diagnostics,
    /// Tree left, documents and the I/O configuration beside the device view, the messages
    /// under it: setting up the hardware.
    Devices,
}

impl Workspace {
    pub const ALL: [Workspace; 4] = [Workspace::Programming, Workspace::Commissioning, Workspace::Diagnostics, Workspace::Devices];

    pub fn label(self) -> &'static str {
        match self {
            Workspace::Programming => crate::i18n::tr("Programming"),
            Workspace::Commissioning => crate::i18n::tr("Commissioning"),
            Workspace::Diagnostics => crate::i18n::tr("Diagnostics"),
            Workspace::Devices => crate::i18n::tr("Devices"),
        }
    }

    pub fn hint(self) -> &'static str {
        crate::i18n::tr(match self {
            Workspace::Programming => "Project tree, documents, Symbols and properties, messages and Watch.",
            Workspace::Commissioning => "Documents above a tall Watch, with the messages beside it.",
            Workspace::Diagnostics => "Watch and the messages beside the device view: live values and the modules at once.",
            Workspace::Devices => "The device view beside the documents and the I/O configuration: setting up the hardware.",
        })
    }

    /// The workspace for a window of the usual width.
    pub fn state(self) -> DockState<Pane> {
        self.state_for(1440.)
    }

    /// The workspace for a window `width` pixels wide: the tree and the inspector get about the
    /// widths the fixed panels had, so a small window keeps readable names.
    pub fn state_for(self, width: f32) -> DockState<Pane> {
        let (tree, documents_share) = shares(width);
        let mut state = DockState::new(vec![Pane::Documents]);
        let surface = state.main_surface_mut();
        match self {
            Workspace::Programming => {
                let [documents, _] = surface.split_left(NodeIndex::root(), tree, vec![Pane::Project]);
                let [documents, _] = surface.split_right(documents, documents_share, vec![Pane::Inspector]);
                surface.split_below(documents, 0.75, vec![Pane::Messages, Pane::Watch]);
            }
            Workspace::Commissioning => {
                let [documents, _] = surface.split_left(NodeIndex::root(), tree, vec![Pane::Project]);
                let [_, watch] = surface.split_below(documents, 0.5, vec![Pane::Watch]);
                surface.split_right(watch, 0.62, vec![Pane::Messages]);
            }
            Workspace::Diagnostics => {
                let [documents, _] = surface.split_left(NodeIndex::root(), tree, vec![Pane::Project]);
                let [_, watch] = surface.split_below(documents, 0.45, vec![Pane::Watch, Pane::Messages]);
                surface.split_right(watch, 0.5, vec![Pane::DeviceView]);
            }
            Workspace::Devices => {
                let [documents, _] = surface.split_left(NodeIndex::root(), tree, vec![Pane::Project]);
                let [documents, view] = surface.split_right(documents, 0.5, vec![Pane::DeviceView]);
                surface.split_below(documents, 0.45, vec![Pane::Io]);
                surface.split_below(view, 0.7, vec![Pane::Messages]);
            }
        }
        resolve(&mut state);
        state
    }
}

/// The default widths: the tree's share of the window (a split's fraction is the share of its
/// left part), and the documents' share of what is left beside the inspector.
fn shares(width: f32) -> (f32, f32) {
    let width = width.max(200.);
    // In a narrow window the tree and the inspector give up some width, so the documents keep
    // well over a third (Studio 0.999.275: at 960 px the documents had 337 px).
    let tree = (TREE_WIDTH / width).clamp(0.12, 0.26);
    let rest = width * (1. - tree);
    let documents = (1. - INSPECTOR_WIDTH / rest).clamp(0.6, 0.85);
    (tree, documents)
}

/// The widths of the tree and the inspector before the panels could be docked.
const TREE_WIDTH: f32 = 285.;
const INSPECTOR_WIDTH: f32 = 340.;

/// True when the layout can be used: exactly one documents pane, on the main surface, and no
/// pane twice.
pub fn valid(state: &DockState<Pane>) -> bool {
    let panes: Vec<Pane> = state.iter_all_tabs().map(|(_, pane)| *pane).collect();
    let unique = panes.iter().enumerate().all(|(i, p)| !panes[..i].contains(p));
    unique && state.find_main_surface_tab(&Pane::Documents).is_some()
}

pub fn contains(state: &DockState<Pane>, pane: Pane) -> bool {
    state.find_tab(&pane).is_some()
}

/// Puts `pane` back where the default layout has it, next to the documents (Watch and the
/// messages as tabs of one group when the other is there).
pub fn show(state: &mut DockState<Pane>, pane: Pane, width: f32) {
    if contains(state, pane) || pane == Pane::Documents {
        return;
    }
    let partner = match pane {
        Pane::Watch => Some(Pane::Messages),
        Pane::Messages => Some(Pane::Watch),
        _ => None,
    };
    if let Some((surface, node, _)) = partner.and_then(|p| state.find_tab(&p)) {
        state.set_focused_node_and_surface((surface, node));
        state.push_to_focused_leaf(pane);
        return;
    }
    let Some((documents, _)) = state.find_main_surface_tab(&Pane::Documents) else {
        state.push_to_first_leaf(pane);
        return;
    };
    let (tree, documents_share) = shares(width);
    let surface = state.main_surface_mut();
    match pane {
        Pane::Project => {
            surface.split_left(documents, tree, vec![pane]);
        }
        Pane::Inspector => {
            surface.split_right(documents, documents_share, vec![pane]);
        }
        Pane::Messages | Pane::Watch => {
            surface.split_below(documents, 0.75, vec![pane]);
        }
        Pane::Documents | Pane::Document(_) | Pane::Io | Pane::DeviceView => {}
    }
}

pub fn hide(state: &mut DockState<Pane>, pane: Pane) {
    if pane == Pane::Documents {
        return;
    }
    if let Some(location) = state.find_tab(&pane) {
        state.remove_tab(location);
    }
}

/// Brings `pane` to the front of its tab group.
pub fn focus(state: &mut DockState<Pane>, pane: Pane) {
    if let Some((surface, node, tab)) = state.find_tab(&pane) {
        state.set_active_tab((surface, node, tab));
    }
}

/// Brings `pane` to the front and makes its group the focused one.
pub fn focus_leaf(state: &mut DockState<Pane>, pane: Pane) {
    if let Some((surface, node, tab)) = state.find_tab(&pane) {
        state.set_active_tab((surface, node, tab));
        state.set_focused_node_and_surface((surface, node));
    }
}

/// Whether `pane` is the only tab of its group.
pub fn alone(state: &DockState<Pane>, pane: Pane) -> bool {
    state
        .find_tab(&pane)
        .is_some_and(|(surface, node, _)| state[surface][node].tabs_count() == 1)
}

/// Opens document `tab` in a pane of its own to the right of (or below) the documents.
pub fn open_beside(state: &mut DockState<Pane>, tab: crate::Tab, below: bool) {
    let pane = Pane::Document(tab);
    if !contains(state, pane) {
        if let Some((documents, _)) = state.find_main_surface_tab(&Pane::Documents) {
            let surface = state.main_surface_mut();
            if below {
                surface.split_below(documents, 0.5, vec![pane]);
            } else {
                surface.split_right(documents, 0.5, vec![pane]);
            }
        }
    }
    focus_leaf(state, pane);
}

/// The documents that have a pane of their own.
pub fn documents_beside(state: &DockState<Pane>) -> Vec<crate::Tab> {
    state
        .iter_all_tabs()
        .filter_map(|(_, pane)| match pane {
            Pane::Document(tab) => Some(*tab),
            _ => None,
        })
        .collect()
}

/// The pane in front of the focused group.
pub fn focused(state: &DockState<Pane>) -> Option<Pane> {
    let (surface, node) = state.focused_leaf()?;
    match &state[surface][node] {
        egui_dock::Node::Leaf { tabs, active, .. } => tabs.get(active.0).copied(),
        _ => None,
    }
}

/// Takes the sizes and the tabs in front from `now`, which is `real` without the `hidden`
/// panes. False when the panes stand in other places than they did.
fn carry(
    real: &mut egui_dock::Tree<Pane>,
    at: NodeIndex,
    now: &egui_dock::Tree<Pane>,
    here: NodeIndex,
    hidden: &[Pane],
) -> bool {
    fn visible(tree: &egui_dock::Tree<Pane>, at: NodeIndex, hidden: &[Pane]) -> bool {
        at.0 < tree.len()
            && match &tree[at] {
                egui_dock::Node::Empty => false,
                egui_dock::Node::Leaf { tabs, .. } => tabs.iter().any(|p| !hidden.contains(p)),
                _ => visible(tree, at.left(), hidden) || visible(tree, at.right(), hidden),
            }
    }
    if here.0 >= now.len() || at.0 >= real.len() {
        return false;
    }
    if !real[at].is_leaf() {
        match (visible(real, at.left(), hidden), visible(real, at.right(), hidden)) {
            (true, false) => return carry(real, at.left(), now, here, hidden),
            (false, true) => return carry(real, at.right(), now, here, hidden),
            _ => {}
        }
    }
    use egui_dock::Node::{Horizontal, Leaf, Vertical};
    match (&mut real[at], &now[here]) {
        (Leaf { tabs, active, .. }, Leaf { tabs: shown, active: front, .. }) => {
            if !tabs.iter().filter(|p| !hidden.contains(p)).eq(shown.iter()) {
                return false;
            }
            // A hidden pane that was in front comes back in front.
            let was = tabs.get(active.0).copied();
            if was.is_none_or(|p| !hidden.contains(&p)) {
                if let Some(index) = shown.get(front.0).and_then(|f| tabs.iter().position(|p| p == f)) {
                    active.0 = index;
                }
            }
            return true;
        }
        (Horizontal { fraction, .. }, Horizontal { fraction: new, .. })
        | (Vertical { fraction, .. }, Vertical { fraction: new, .. }) => *fraction = *new,
        _ => return false,
    }
    carry(real, at.left(), now, here.left(), hidden) && carry(real, at.right(), now, here.right(), hidden)
}

/// A name for a saved layout, or why it cannot be used.
pub fn name_error(name: &str) -> Option<&'static str> {
    let name = name.trim();
    if name.is_empty() {
        Some(crate::i18n::tr("Give the layout a name."))
    } else if name.chars().count() > MAX_NAME_CHARS {
        Some(crate::i18n::tr("The name is too long (at most 40 characters)."))
    } else if name.chars().any(char::is_control) {
        Some(crate::i18n::tr("The name cannot contain control characters."))
    } else {
        None
    }
}

/// A layout as it is saved: splits and tab groups, not egui_dock's internal state (which holds
/// screen rectangles, some infinite, and may change between versions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Shape {
    Tabs { panes: Vec<Pane>, active: usize },
    /// Side by side (`horizontal`) or one above the other; `fraction` is the first part's share.
    Split { horizontal: bool, fraction: f32, first: Box<Shape>, second: Box<Shape> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    main: Option<Shape>,
    /// Floating windows, each a group of panes; they open again at a default place.
    #[serde(default)]
    windows: Vec<Vec<Pane>>,
}

fn capture_tree(tree: &egui_dock::Tree<Pane>, index: NodeIndex) -> Option<Shape> {
    if index.0 >= tree.len() {
        return None;
    }
    let split = |horizontal: bool, fraction: f32| {
        match (capture_tree(tree, index.left()), capture_tree(tree, index.right())) {
            (Some(first), Some(second)) => Some(Shape::Split {
                horizontal,
                fraction: fraction.clamp(0.05, 0.95),
                first: Box::new(first),
                second: Box::new(second),
            }),
            (one, other) => one.or(other),
        }
    };
    match &tree[index] {
        egui_dock::Node::Empty => None,
        egui_dock::Node::Leaf { tabs, active, .. } => {
            // Documents opened beside the others are not saved, except I/O and the device view.
            let front = tabs.get(active.0).and_then(|p| p.saved());
            let panes: Vec<Pane> = tabs.iter().filter_map(|p| p.saved()).collect();
            if panes.is_empty() {
                return None;
            }
            let active = front.and_then(|f| panes.iter().position(|p| *p == f)).unwrap_or(0);
            Some(Shape::Tabs { panes, active })
        }
        egui_dock::Node::Horizontal { fraction, .. } => split(true, *fraction),
        egui_dock::Node::Vertical { fraction, .. } => split(false, *fraction),
    }
}

fn capture(state: &DockState<Pane>) -> Saved {
    let windows = state
        .iter_surfaces()
        .filter_map(|surface| match surface {
            egui_dock::Surface::Window(tree, _) => {
                let panes: Vec<Pane> = tree
                    .iter()
                    .filter_map(|node| node.tabs())
                    .flatten()
                    .filter_map(|p| p.saved())
                    .collect();
                (!panes.is_empty()).then_some(panes)
            }
            _ => None,
        })
        .collect();
    Saved { main: capture_tree(state.main_surface(), NodeIndex::root()), windows }
}

fn first_panes(shape: &Shape) -> &[Pane] {
    match shape {
        Shape::Tabs { panes, .. } => panes,
        Shape::Split { first, .. } => first_panes(first),
    }
}

/// Builds `shape` at `index`, which holds a tab group with the first panes of `shape`.
fn build(tree: &mut egui_dock::Tree<Pane>, index: NodeIndex, shape: &Shape) {
    match shape {
        Shape::Tabs { panes, active } => {
            if !panes.is_empty() {
                tree.set_active_tab(index, egui_dock::TabIndex((*active).min(panes.len() - 1)));
            }
        }
        Shape::Split { horizontal, fraction, first, second } => {
            let tabs = first_panes(second).to_vec();
            if tabs.is_empty() {
                return build(tree, index, first);
            }
            let split = if *horizontal { egui_dock::Split::Right } else { egui_dock::Split::Below };
            let [left, right] = tree.split_tabs(index, split, fraction.clamp(0.05, 0.95), tabs);
            build(tree, left, first);
            build(tree, right, second);
        }
    }
}

fn restore(saved: &Saved) -> Option<DockState<Pane>> {
    let main = saved.main.as_ref()?;
    let panes = first_panes(main).to_vec();
    if panes.is_empty() {
        return None;
    }
    let mut state = DockState::new(panes);
    build(state.main_surface_mut(), NodeIndex::root(), main);
    for window in &saved.windows {
        if !window.is_empty() {
            state.add_window(window.clone());
        }
    }
    resolve(&mut state);
    valid(&state).then_some(state)
}

#[derive(Serialize, Deserialize)]
struct Stored {
    current: Saved,
    #[serde(default)]
    saved: BTreeMap<String, Saved>,
}

/// The current layout and the user's saved layouts.
pub struct Layouts {
    pub current: DockState<Pane>,
    pub saved: BTreeMap<String, DockState<Pane>>,
    /// Written to disk when it changes; off in tests and screenshot runs.
    persist: bool,
    written: String,
    checked: f64,
    /// The name being typed in "Save layout as".
    pub draft: String,
    /// The user's layout while some panes are hidden for a document that needs the room (Visu,
    /// CNC, libraries); it comes back when that document is left.
    stash: Option<DockState<Pane>>,
    pub hidden: Vec<Pane>,
    /// The width of the dock area, for the default widths of panes.
    pub width: f32,
    /// The layout is the built-in default (no saved one): it is fitted to the window once.
    fresh: bool,
}

impl Default for Layouts {
    fn default() -> Self {
        Self {
            current: Workspace::Programming.state(),
            saved: BTreeMap::new(),
            persist: false,
            written: String::new(),
            checked: 0.,
            draft: String::new(),
            stash: None,
            hidden: Vec::new(),
            width: 1440.,
            fresh: true,
        }
    }
}

impl Layouts {
    /// Reads the user's layouts and keeps them saved from now on.
    pub fn load_and_persist() -> Self {
        let mut layouts = Self::from_text(&std::fs::read_to_string(file()).unwrap_or_default());
        layouts.persist = true;
        layouts.written = layouts.text();
        layouts
    }

    fn from_text(text: &str) -> Self {
        let mut layouts = Self::default();
        if let Ok(stored) = serde_json::from_str::<Stored>(text) {
            if let Some(current) = restore(&stored.current) {
                layouts.current = current;
                layouts.fresh = false;
            }
            layouts.saved = stored
                .saved
                .into_iter()
                .filter(|(name, _)| name_error(name).is_none())
                .filter_map(|(name, saved)| restore(&saved).map(|state| (name, state)))
                .take(MAX_SAVED)
                .collect();
        }
        layouts
    }

    /// Notes the width of the dock area; the built-in default is fitted to it the first time.
    pub fn set_width(&mut self, width: f32) {
        // The first frames can report a huge default screen before the window has its size.
        if width.is_finite() && width > 0. && width < 5000. {
            self.width = width;
            if std::mem::take(&mut self.fresh) {
                // Same panes, new widths; the tab in front of each group stays in front.
                let fronts: Vec<Pane> = self
                    .current
                    .iter_surfaces()
                    .flat_map(|surface| surface.iter_nodes())
                    .filter_map(|node| match node {
                        egui_dock::Node::Leaf { tabs, active, .. } => tabs.get(active.0).copied(),
                        _ => None,
                    })
                    .collect();
                let panes: Vec<Pane> = self.current.iter_all_tabs().map(|(_, pane)| *pane).collect();
                let mut fitted = Workspace::Programming.state_for(width);
                for pane in [Pane::Project, Pane::Inspector, Pane::Messages, Pane::Watch] {
                    if !panes.contains(&pane) {
                        hide(&mut fitted, pane);
                    }
                }
                for pane in fronts {
                    focus(&mut fitted, pane);
                }
                self.current = fitted;
            }
        }
    }

    /// The user's layout with the panes hidden for the current document, and with what the user
    /// changed while they were hidden: sizes, the tab in front, panes closed or moved.
    pub fn real(&self) -> DockState<Pane> {
        let Some(stash) = &self.stash else {
            return self.current.clone();
        };
        let mut real = stash.clone();
        let gone: Vec<Pane> = real
            .iter_all_tabs()
            .map(|(_, pane)| *pane)
            .filter(|pane| !self.hidden.contains(pane) && !contains(&self.current, *pane))
            .collect();
        for pane in gone {
            hide(&mut real, pane);
        }
        let windows = |state: &DockState<Pane>| {
            let mut panes: Vec<Pane> = state
                .iter_all_tabs()
                .filter(|((surface, _), pane)| !surface.is_main() && !self.hidden.contains(pane))
                .map(|(_, pane)| *pane)
                .collect();
            panes.sort_by_key(|pane| format!("{pane:?}"));
            panes
        };
        let root = NodeIndex::root();
        if windows(&real) != windows(&self.current)
            || !carry(real.main_surface_mut(), root, self.current.main_surface(), root, &self.hidden)
        {
            // Moved to other places: what is on the screen is the layout, and the hidden panes
            // come back where they stand by default.
            return self.current.clone();
        }
        if let Some(pane) = focused(&self.current) {
            focus_leaf(&mut real, pane);
        }
        real
    }

    /// Hides `hidden` for now, and brings back the user's layout when the set changes.
    pub fn set_hidden(&mut self, hidden: Vec<Pane>) {
        if hidden == self.hidden {
            return;
        }
        self.current = self.real();
        self.stash = None;
        if !hidden.is_empty() {
            self.stash = Some(self.current.clone());
            for pane in &hidden {
                hide(&mut self.current, *pane);
            }
        }
        self.hidden = hidden;
    }

    /// Replaces the layout; panes hidden for the document are hidden again on the next frame.
    fn replace(&mut self, state: DockState<Pane>) {
        // A layout chosen is never fitted over by the first sized frame.
        self.fresh = false;
        self.stash = None;
        self.hidden.clear();
        self.current = state;
    }

    fn text(&self) -> String {
        let stored = Stored {
            current: capture(&self.real()),
            saved: self.saved.iter().map(|(name, state)| (name.clone(), capture(state))).collect(),
        };
        serde_json::to_string_pretty(&stored).unwrap_or_default()
    }

    pub fn use_workspace(&mut self, workspace: Workspace) {
        self.replace(workspace.state_for(self.width));
    }

    pub fn save_as(&mut self, name: &str) -> Result<(), String> {
        if let Some(error) = name_error(name) {
            return Err(error.into());
        }
        let name = name.trim().to_string();
        if !self.saved.contains_key(&name) && self.saved.len() >= MAX_SAVED {
            return Err(crate::i18n::tr("At most 20 saved layouts; delete one first.").into());
        }
        self.saved.insert(name, self.real());
        Ok(())
    }

    pub fn load(&mut self, name: &str) {
        if let Some(state) = self.saved.get(name).cloned() {
            self.replace(state);
        }
    }

    pub fn delete(&mut self, name: &str) {
        self.saved.remove(name);
    }

    /// Writes the layouts when they changed, at most once a second.
    pub fn persist(&mut self, now: f64) {
        if !self.persist || now - self.checked < 1.0 {
            return;
        }
        self.checked = now;
        let text = self.text();
        if text != self.written
            && plc_studio::state::create().is_ok()
            && std::fs::write(file(), &text).is_ok()
        {
            self.written = text;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_are_valid_and_differ() {
        for workspace in Workspace::ALL {
            let state = workspace.state();
            assert!(valid(&state), "{workspace:?}");
            assert!(contains(&state, Pane::Project) && contains(&state, Pane::Messages));
            assert_eq!(contains(&state, Pane::Watch), workspace != Workspace::Devices, "{workspace:?}");
        }
        assert!(contains(&Workspace::Programming.state(), Pane::Inspector));
        assert!(!contains(&Workspace::Commissioning.state(), Pane::Inspector));
        // The device view and I/O are documents in their own panes, saved by name.
        let device_view = Pane::Document(crate::Tab::DeviceView);
        let io = Pane::Document(crate::Tab::Io);
        assert!(contains(&Workspace::Diagnostics.state(), device_view) && !contains(&Workspace::Diagnostics.state(), io));
        assert!(contains(&Workspace::Devices.state(), device_view) && contains(&Workspace::Devices.state(), io));
        assert_eq!(documents_beside(&Workspace::Devices.state()).len(), 2);
        let text = serde_json::to_string(&capture(&Workspace::Devices.state())).unwrap();
        assert!(text.contains("\"Io\"") && text.contains("\"DeviceView\""), "{text}");
        // Another document beside the others is not saved.
        let mut state = Workspace::Programming.state();
        open_beside(&mut state, crate::Tab::Tasks, false);
        open_beside(&mut state, crate::Tab::DeviceView, true);
        let back = restore(&capture(&state)).unwrap();
        assert_eq!(documents_beside(&back), [crate::Tab::DeviceView]);
        assert!(kept_in_layout(crate::Tab::Io) && !kept_in_layout(crate::Tab::Tasks));
    }

    #[test]
    fn panes_come_back_where_the_default_has_them() {
        let mut state = Workspace::Programming.state();
        for pane in [Pane::Project, Pane::Inspector, Pane::Messages, Pane::Watch] {
            hide(&mut state, pane);
            assert!(!contains(&state, pane));
            show(&mut state, pane, 1440.);
            show(&mut state, pane, 1440.);
            assert!(contains(&state, pane));
            assert!(valid(&state), "{pane:?} only once");
        }
        // Watch comes back as a tab beside the messages.
        hide(&mut state, Pane::Watch);
        show(&mut state, Pane::Watch, 1440.);
        assert_eq!(state.find_tab(&Pane::Watch).map(|(s, n, _)| (s, n)), state.find_tab(&Pane::Messages).map(|(s, n, _)| (s, n)));
        hide(&mut state, Pane::Documents);
        assert!(contains(&state, Pane::Documents), "the documents always stay");
        focus(&mut state, Pane::Messages);
    }

    #[test]
    fn layouts_are_saved_loaded_and_reset() {
        let mut layouts = Layouts::default();
        hide(&mut layouts.current, Pane::Inspector);
        assert!(layouts.save_as("  Watch only ").is_ok());
        assert!(layouts.saved.contains_key("Watch only"));
        assert!(layouts.save_as(" ").is_err());
        assert!(layouts.save_as(&"x".repeat(41)).is_err());
        layouts.use_workspace(Workspace::Programming);
        assert!(contains(&layouts.current, Pane::Inspector), "reset");
        layouts.load("Watch only");
        assert!(!contains(&layouts.current, Pane::Inspector));
        // Through the file and back.
        let back = Layouts::from_text(&layouts.text());
        assert_eq!(back.saved.len(), 1);
        assert!(!contains(&back.current, Pane::Inspector));
        layouts.delete("Watch only");
        assert!(layouts.saved.is_empty());
        for index in 0..MAX_SAVED {
            layouts.save_as(&format!("Layout {index}")).unwrap();
        }
        assert!(layouts.save_as("One more").is_err());
        assert!(layouts.save_as("Layout 3").is_ok(), "replacing is fine");
    }

    #[test]
    fn panes_hidden_for_a_document_come_back_with_the_users_layout() {
        let mut layouts = Layouts::default();
        hide(&mut layouts.current, Pane::Project);
        let mine = capture(&layouts.current);
        layouts.set_hidden(vec![Pane::Messages, Pane::Inspector]);
        assert!(!contains(&layouts.current, Pane::Messages) && !contains(&layouts.current, Pane::Inspector));
        assert_eq!(capture(&layouts.real()), mine, "saved as the user has it");
        layouts.save_as("Mine").unwrap();
        assert_eq!(capture(&layouts.saved["Mine"]), mine);
        layouts.set_hidden(vec![Pane::Inspector]);
        assert!(contains(&layouts.current, Pane::Messages) && !contains(&layouts.current, Pane::Inspector));
        layouts.set_hidden(Vec::new());
        assert_eq!(capture(&layouts.current), mine);
        // A reset while hidden is kept when the document is left.
        layouts.set_hidden(vec![Pane::Messages]);
        layouts.use_workspace(Workspace::Commissioning);
        layouts.set_hidden(Vec::new());
        assert_eq!(capture(&layouts.current), capture(&Workspace::Commissioning.state()));
    }

    #[test]
    fn what_is_changed_while_a_pane_is_hidden_stays_when_it_comes_back() {
        let mut layouts = Layouts::default();
        let before = capture(&layouts.current);
        layouts.set_hidden(vec![Pane::Inspector]);
        focus(&mut layouts.current, Pane::Watch);
        for node in layouts.current.main_surface_mut().iter_mut() {
            if let egui_dock::Node::Vertical { fraction, .. } = node {
                *fraction = 0.4;
            }
        }
        layouts.set_hidden(Vec::new());
        assert!(contains(&layouts.current, Pane::Inspector));
        let text = serde_json::to_string(&capture(&layouts.current)).unwrap();
        assert!(text.contains("0.4") && !serde_json::to_string(&before).unwrap().contains("0.4"), "{text}");
        let (surface, node, tab) = layouts.current.find_tab(&Pane::Watch).unwrap();
        assert!(matches!(&layouts.current[surface][node], egui_dock::Node::Leaf { active, .. } if *active == tab));
        // A pane closed while another is hidden stays closed, and the other comes back where it was.
        layouts.set_hidden(vec![Pane::Inspector]);
        hide(&mut layouts.current, Pane::Project);
        layouts.set_hidden(Vec::new());
        assert!(!contains(&layouts.current, Pane::Project) && contains(&layouts.current, Pane::Inspector));
        // A document opened beside meanwhile is kept.
        layouts.set_hidden(vec![Pane::Inspector]);
        open_beside(&mut layouts.current, crate::Tab::Tasks, false);
        layouts.set_hidden(Vec::new());
        assert_eq!(documents_beside(&layouts.current), vec![crate::Tab::Tasks]);
    }

    #[test]
    fn documents_open_beside_and_are_not_saved() {
        let mut state = Workspace::Programming.state();
        open_beside(&mut state, crate::Tab::Tasks, false);
        open_beside(&mut state, crate::Tab::Main, true);
        open_beside(&mut state, crate::Tab::Main, true);
        assert_eq!(documents_beside(&state), vec![crate::Tab::Tasks, crate::Tab::Main]);
        assert_eq!(focused(&state), Some(Pane::Document(crate::Tab::Main)));
        assert!(valid(&state));
        // Floated as a window too; neither is saved.
        state.add_window(vec![Pane::Document(crate::Tab::Libraries)]);
        let saved = capture(&state);
        assert_eq!(saved, capture(&Workspace::Programming.state()));
        let text = serde_json::to_string(&saved).unwrap();
        assert!(!text.contains("Document\"") && !text.contains("Tasks"), "{text}");
        hide(&mut state, Pane::Document(crate::Tab::Tasks));
        assert_eq!(documents_beside(&state).len(), 2);
    }

    #[test]
    fn a_small_window_keeps_the_tree_and_inspector_readable() {
        let (tree, documents) = shares(1280.);
        assert!((tree * 1280. - 285.).abs() < 1.);
        // From about 1250 px the inspector gets its 340 px.
        assert!(((1. - documents) * 1280. * (1. - tree) - 340.).abs() < 5.);
        // At 960 px the tree and the inspector give way, and the documents keep over 420 px.
        let (tree, documents) = shares(960.);
        assert!((tree * 960. - 250.).abs() < 1.);
        assert!(documents * 960. * (1. - tree) > 420.);
        assert!((1. - documents) * 960. * (1. - tree) > 270.);
        let (tree, _) = shares(3000.);
        assert!((tree - 0.12).abs() < 1e-6, "a wide window gives the documents the room");
        let mut layouts = Layouts::default();
        layouts.set_width(9999.);
        assert!(layouts.fresh, "a huge first-frame width is not used");
        // A Watch request before the window had its size keeps Watch in front.
        focus(&mut layouts.current, Pane::Watch);
        layouts.set_width(960.);
        let mut expected = Workspace::Programming.state_for(960.);
        focus(&mut expected, Pane::Watch);
        assert_eq!(capture(&layouts.current), capture(&expected));
        // Only the built-in default is fitted, and only once.
        hide(&mut layouts.current, Pane::Project);
        layouts.set_width(1200.);
        assert!(!contains(&layouts.current, Pane::Project));
    }

    #[test]
    fn a_broken_or_invalid_file_falls_back_to_the_default() {
        for text in ["", "{", "{\"current\": 5}"] {
            assert!(valid(&Layouts::from_text(text).current), "{text}");
        }
        // A layout without the documents pane is not used.
        let mut empty = DockState::new(vec![Pane::Project]);
        empty.main_surface_mut().split_below(NodeIndex::root(), 0.5, vec![Pane::Messages]);
        let text = serde_json::to_string(&Stored {
            current: capture(&empty),
            saved: BTreeMap::from([("Bad".to_string(), capture(&empty))]),
        })
        .unwrap();
        let layouts = Layouts::from_text(&text);
        assert!(contains(&layouts.current, Pane::Documents) && layouts.saved.is_empty());
    }

    #[test]
    fn the_shape_survives_the_file_with_splits_tabs_and_windows() {
        for workspace in Workspace::ALL {
            let state = workspace.state();
            let saved = capture(&state);
            let back = restore(&saved).expect("restores");
            assert_eq!(capture(&back), saved, "{workspace:?}");
        }
        // Messages stacked with the inspector as tabs, Messages in front, the tree floating.
        let mut state = Workspace::Programming.state();
        hide(&mut state, Pane::Messages);
        hide(&mut state, Pane::Watch);
        hide(&mut state, Pane::Project);
        let (surface, node, _) = state.find_tab(&Pane::Inspector).unwrap();
        state[surface].set_focused_node(node);
        state.push_to_focused_leaf(Pane::Messages);
        focus(&mut state, Pane::Messages);
        state.add_window(vec![Pane::Project]);
        let saved = capture(&state);
        assert_eq!(saved.windows, vec![vec![Pane::Project]]);
        let text = serde_json::to_string(&saved).unwrap();
        let back = restore(&serde_json::from_str(&text).unwrap()).unwrap();
        assert_eq!(capture(&back), saved, "{text}");
        let (surface, node, tab) = back.find_tab(&Pane::Messages).unwrap();
        assert_eq!(surface, egui_dock::SurfaceIndex::main());
        assert!(matches!(&back[surface][node], egui_dock::Node::Leaf { active, tabs, .. } if *active == tab && tabs.len() == 2));
    }
}
