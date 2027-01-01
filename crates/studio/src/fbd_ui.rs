use crate::{
    diagram_tools::{Tool, Tools},
    fbd::{Block, BlockKind, Wire},
    networks::{Document, Network},
    theme,
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use std::collections::BTreeMap;

/// Under this width the pane has the toolbox folded (Studio 0.999.354).
const NARROW_PANE: f32 = 560.;

#[derive(Clone)]
struct NetworkDrag {
    scope: egui::Id,
    id: u64,
}
#[derive(Clone)]
struct PaletteDrag {
    definition: Option<crate::user_fb::Definition>,
    scope: egui::Id,
    kind: BlockKind,
}
struct Marquee {
    network: u64,
    start: Vec2,
    additive: bool,
}
#[derive(Default)]
struct CanvasState {
    project_tool: Option<crate::user_fb::Definition>,
    open_project_source: Option<String>,
    duplicate_request: Option<(u64, u64)>,
    clipboard_request: Option<(u64, u64, bool)>,
    show_missing: bool,
    collapsed: std::collections::BTreeSet<u64>,
    snap: bool,
    canvas_zoom: Option<f32>,
    fit_request: bool,
    feedback: bool,
    active: u64,
    selected: Option<(u64, u64)>,
    group: std::collections::BTreeSet<u64>,
    marquee: Option<Marquee>,
    pending: Option<(u64, u64)>,
    pending_pin: usize,
    wire_drag: bool,
    reveal: Option<(u64, u64)>,
    reveal_network: Option<u64>,
    tool: Option<BlockKind>,
    preview: bool,
    message: String,
    focus_name: bool,
    /// Pin whose value field gets focus: (output, pin).
    focus_pin: Option<(bool, usize)>,
    focus_network_name: bool,
    focus_canvas: bool,
    inspector: bool,
    /// The selected wire: (network, target block, target pin). Delete removes it.
    selected_wire: Option<(u64, u64, usize)>,
    /// A wire that would give a bound IN/OUT block another type, waiting for the user.
    retype: Option<Retype>,
}
/// Connecting a bound IN/OUT block to a pin of another type resets its variable: asked first.
struct Retype {
    network: u64,
    wire: Wire,
    block: u64,
    name: String,
    kind: crate::fbd_types::SignalType,
    binding: String,
}
impl CanvasState {
    fn zoom(&self) -> f32 {
        self.canvas_zoom.filter(|value| value.is_finite() && (0.25..=2.).contains(value)).unwrap_or(1.)
    }

    fn select_one(&mut self, selected: Option<(u64, u64)>) {
        self.selected = selected;
        self.selected_wire = None;
        self.group.clear();
        self.marquee = None;
    }
    fn select_region(&mut self, network: u64, rects: &BTreeMap<u64, Rect>, bounds: Rect, additive: bool) {
        self.selected_wire = None;
        let primary = self.selected.filter(|(owner, _)| *owner == network);
        let mut selected: std::collections::BTreeSet<_> = rects.iter()
            .filter(|(_, rect)| bounds.contains_rect(**rect)).map(|(id, _)| *id).collect();
        if additive {
            if let Some((_, id)) = primary {
                selected.insert(id);
                selected.extend(self.group.iter().copied().filter(|id| rects.contains_key(id)));
            }
        }
        self.selected = primary.filter(|(_, id)| selected.contains(id))
            .or_else(|| selected.iter().next().map(|id| (network, *id)));
        self.group = selected;
        self.active = network;
        self.inspector = self.selected.is_some();
    }
    fn contains(&self, network: u64, block: u64) -> bool {
        self.selected.is_some_and(|(n, b)| n == network && (b == block || self.group.contains(&block)))
    }
    fn click_block(&mut self, network: u64, block: u64, toggle: bool) {
        self.selected_wire = None;
        if !toggle || self.selected.is_none_or(|(n, _)| n != network) {
            self.select_one(Some((network, block)));
            return;
        }
        if let Some((_, primary)) = self.selected { self.group.insert(primary); }
        if self.group.remove(&block) {
            if self.selected == Some((network, block)) {
                self.selected = self.group.iter().next_back().map(|id| (network, *id));
            }
        } else {
            self.group.insert(block);
            self.selected = Some((network, block));
        }
    }
}
fn network_bounds(network: &Network) -> Option<Rect> {
    network.graph.blocks.iter().map(|block| Rect::from_min_size(
        Pos2::new(block.x, block.y), Vec2::new(180., block.height())))
        .reduce(|bounds, rect| bounds.union(rect))
}
fn fit_zoom(network: &Network, viewport: Vec2) -> f32 {
    let Some(bounds) = network_bounds(network) else { return 1.; };
    if !viewport.is_finite() || viewport.x <= 0. || viewport.y <= 0. { return 1.; }
    let ratio = viewport / bounds.expand(24.).size();
    ratio.min_elem().clamp(0.25, 2.)
}
/// The zoom a diagram opens with: 100 %, or less so its first network is seen whole, but never
/// so small that the pins cannot be read.
fn first_zoom(networks: &[Network], width: f32) -> f32 {
    let right = networks.iter().find_map(network_bounds).map_or(1., |b| b.right());
    ((width / (right + 24.)).clamp(0.6, 1.) * 20.).floor() / 20.
}
/// One shared delta preserves spacing, including at canvas boundaries and during snap.
fn move_selection(network: &mut Network, state: &CanvasState, mut delta: Vec2, snap: bool) {
    let Some((owner, primary)) = state.selected else { return; };
    if owner != network.id { return; }
    if snap {
        if let Some(block) = network.graph.blocks.iter().find(|b| b.id == primary) {
            delta = Vec2::new(grid(block.x + delta.x, 4000.) - block.x,
                              grid(block.y + delta.y, 3000.) - block.y);
        }
    }
    for block in network.graph.blocks.iter().filter(|b| state.contains(network.id, b.id)) {
        delta.x = delta.x.clamp(-block.x, 4000. - block.x);
        delta.y = delta.y.clamp(-block.y, 3000. - block.y);
    }
    for block in network.graph.blocks.iter_mut().filter(|b| state.contains(owner, b.id)) {
        block.x += delta.x;
        block.y += delta.y;
    }
}
/// The keyboard shortcuts of the FBD editor, for the ribbon's menu.
pub(crate) fn shortcuts(ui: &mut egui::Ui) {
    ui.strong(crate::i18n::tr("FBD-hurtigtaster"));
    crate::theme::note(ui, crate::i18n::tr("Gjelder når diagrammet har fokus"));
    ui.separator();
    let command = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    egui::Grid::new("fbd-shortcuts").spacing([18., 5.]).show(ui, |ui| {
        for (key, label) in [
            (format!("{command}+F"), "Finn blokk …"),
            (format!("{command}+A"), "Select all blocks in active network"),
            (format!("{command}/Shift+click"), "Toggle block selection"),
            ("Drag empty space".into(), "Select blocks inside rectangle"),
            ("Shift+drag empty space".into(), "Add blocks inside rectangle"),
            ("F2".into(), "Endre navn …"),
            ("Home".into(), "Vis valgt blokk"),
            (format!("{command}+C"), "Kopier blokk"),
            (format!("{command}+X"), "Klipp ut blokk"),
            (format!("{command}+V"), "Lim inn blokk"),
            (format!("{command}+D"), "Duplicate selected blocks"),
            ("Delete".into(), "Slett blokk"),
            (format!("{command}+Z"), "Angre diagram"),
            (format!("{command}+Shift+Z / {command}+Y"), "Gjør om diagram"),
            ("F8 / Shift+F8".into(), "Neste/forrige ukoblede blokk"),
            (format!("{command}+Home / End"), "Første/siste network"),
            ("Alt+Page Up / Page Down".into(), "Forrige/neste network"),
            ("Esc".into(), "Avbryt verktøy / kobling"),
        ] {
            ui.monospace(key);
            ui.label(crate::i18n::tr(label));
            ui.end_row();
        }
    });
    ui.separator();
    crate::theme::note(ui, crate::i18n::tr("Piltaster flytter valgt blokk. Shift gir større trinn."));
    crate::theme::note(ui, crate::i18n::tr("24 px. Hold Alt når du slipper blokken for fri plassering."));
}
#[derive(Default)]
pub struct FbdEditor {
    /// What the ribbon calls this editor (`diagram_tools`).
    pub(crate) tools_id: Option<egui::Id>,
    interface_update: Option<crate::fb_interface::Plan>,
    interface_update_all: Option<crate::fb_interface::BulkPlan>,
    execute_expanded: Option<(u64, u64)>,
    execute_highlight: Option<(String, bool, egui::text::LayoutJob)>,
    execute_reveal: Option<(u64, u64, String, std::ops::Range<usize>)>,
    conversion: crate::conversion_dialog::ConversionDialog,
    pub project_blocks: Vec<crate::user_fb::Definition>,
    pub project_block_message: String,
    pub project_blocks_busy: bool,
    pub refresh_project_blocks: bool,
    references_open: bool,
    reference_variable: String,
    reference_access: u8,
    reference_enabled_only: bool,
    find_open: bool,
    find_focus: bool,
    find_query: String,
    find_unconnected: bool,
    find_network: Option<u64>,
    clipboard: Option<Block>,
    clipboard_group: Option<crate::fbd_fragment::Fragment>,
    clipboard_cut: bool,
    pub binding_variables: Vec<String>,
    pub binding_types: BTreeMap<String, String>,
    undo: Vec<Document>,
    redo: Vec<Document>,
    pending_history: Option<Document>,
    pub document: Document,
    state: CanvasState,
    search: String,
    // Widget rectangles also allow input-driven interaction tests without a runtime.
    targets: BTreeMap<String, Rect>,
}
impl FbdEditor {
    /// Project-wide source changes cannot be undone by restoring one old diagram.
    pub(crate) fn apply_project_rename(&mut self, document: Document) {
        self.document = document;
        self.undo.clear();
        self.redo.clear();
        self.pending_history = None;
        self.interface_update = None;
        self.interface_update_all = None;
        self.clipboard = None;
        self.clipboard_group = None;
        self.clipboard_cut = false;
        self.state.project_tool = None;
        if self.state.tool == Some(crate::fbd::BlockKind::UserFb) {
            self.state.tool = None;
        }
        self.project_blocks.clear();
        self.project_block_message.clear();
        self.project_blocks_busy = false;
        self.refresh_project_blocks = true;
    }
    #[cfg(test)]
    pub(crate) fn test_select(&mut self, network: u64, block: u64) {
        self.state.select_one(Some((network, block)));
        self.state.active = network;
        self.state.inspector = true;
    }
    #[cfg(test)]
    pub(crate) fn test_target(&self, name: &str) -> Option<Rect> {
        self.targets.get(name).copied()
    }
    pub fn take_project_source_request(&mut self) -> Option<String> {
        self.state.open_project_source.take()
    }
    pub fn reveal_execute(
        &mut self,
        network: u64,
        block: u64,
        range: std::ops::Range<usize>,
    ) -> bool {
        let Some(source) = self
            .document
            .networks
            .iter()
            .find(|item| item.id == network)
            .and_then(|network| {
                network
                    .graph
                    .blocks
                    .iter()
                    .find(|item| item.id == block && item.kind == BlockKind::Execute)
            })
            .map(|block| block.execute_code.clone())
        else {
            return false;
        };
        if range.start > range.end
            || range.end > source.chars().count()
            || !self.reveal_block(network, block)
        {
            return false;
        }
        self.execute_reveal = Some((network, block, source, range));
        true
    }
    #[cfg(test)]
    pub(crate) fn selected_block(&self) -> Option<(u64, u64)> {
        self.state.selected
    }
    pub fn reveal_block(&mut self, network: u64, block: u64) -> bool {
        if !self
            .document
            .networks
            .iter()
            .any(|n| n.id == network && n.graph.blocks.iter().any(|b| b.id == block))
        {
            return false;
        }
        self.state.active = network;
        self.state.select_one(Some((network, block)));
        self.state.reveal = Some((network, block));
        self.state.inspector = true;
        self.state.pending = None;
        self.state.tool = None;
        true
    }

    fn restore_view_after_history(&mut self) {
        self.state.group.clear();
        self.state.marquee = None;
        if !self
            .document
            .networks
            .iter()
            .any(|n| n.id == self.state.active)
        {
            self.state.active = self.document.networks.first().map(|n| n.id).unwrap_or(0);
        }
        if self.state.selected.is_some_and(|(network, block)| {
            !self
                .document
                .networks
                .iter()
                .any(|n| n.id == network && n.graph.blocks.iter().any(|b| b.id == block))
        }) {
            self.state.select_one(None);
        }
        self.state
            .collapsed
            .retain(|id| self.document.networks.iter().any(|n| n.id == *id));
        self.state.pending = None;
        self.state.wire_drag = false;
        self.state.reveal = None;
        self.state.reveal_network = None;
        self.state.focus_name = false;
        self.state.focus_network_name = false;
        self.state.clipboard_request = None;
        self.state.duplicate_request = None;
    }
    fn replace_diagram(&mut self, document: Document) {
        self.document = document;
        self.state = CanvasState::default();
        self.clipboard_cut = false;
        self.find_open = false;
        self.find_network = None;
        self.references_open = false;
        self.reference_variable.clear();
        self.state.message = crate::i18n::tr("Diagram åpnet").into();
    }
    fn clipboard_supported(&self, supported: &[String]) -> bool {
        if let Some(fragment) = &self.clipboard_group { return fragment.supported(supported); }
        self.clipboard.as_ref().is_some_and(|b| supported.iter().any(|kind| kind == b.kind.id()))
    }
    fn paste_clipboard(&mut self, network: u64) {
        if let Some(fragment) = &self.clipboard_group {
            match fragment.paste(&mut self.document, network, self.clipboard_cut) {
                Ok(ids) => {
                    self.clipboard_cut = false;
                    self.state.active = network;
                    self.state.select_one(ids.first().map(|id| (network, *id)));
                    self.state.group = ids.into_iter().collect();
                    self.state.reveal = self.state.selected;
                    self.state.inspector = true;
                    self.state.pending = None;
                    self.state.wire_drag = false;
                    self.state.message.clear();
                }
                Err(error) => self.state.message = error,
            }
            return;
        }
        let Some(block) = self.clipboard.as_ref() else {
            return;
        };
        let result = if self.clipboard_cut {
            self.document.paste_cut_block(network, block)
        } else {
            self.document.paste_block(network, block)
        };
        match result {
            Ok(id) => {
                self.clipboard_cut = false;
                self.state.active = network;
                self.state.select_one(Some((network, id)));
                self.state.reveal = self.state.selected;
                self.state.inspector = true;
                self.state.pending = None;
                self.state.wire_drag = false;
            }
            Err(error) => self.state.message = error,
        }
    }
    fn reveal_selection(&mut self) {
        if let Some(selected) = self.state.selected {
            self.state.reveal = Some(selected);
        } else {
            self.state.reveal_network = Some(self.state.active);
        }
    }
    fn undo_document(&mut self) {
        self.clipboard_cut = false;
        if let Some(document) = self.undo.pop() {
            self.redo
                .push(std::mem::replace(&mut self.document, document));
            self.restore_view_after_history();
        }
    }
    fn redo_document(&mut self) {
        self.clipboard_cut = false;
        if let Some(document) = self.redo.pop() {
            self.undo
                .push(std::mem::replace(&mut self.document, document));
            self.restore_view_after_history();
        }
    }
    /// Deletes the selected connection, else the selected blocks.
    fn delete_selection(&mut self) {
        if let Some((owner, to, pin)) = self.state.selected_wire.take() {
            if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == owner) {
                network.graph.wires.retain(|w| (w.to, w.pin) != (to, pin));
            }
        } else if let Some((owner, _)) = self.state.selected {
            if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == owner) {
                let ids: Vec<_> = network.graph.blocks.iter()
                    .filter(|b| self.state.contains(owner, b.id)).map(|b| b.id).collect();
                for id in ids { network.graph.remove(id); }
            }
            self.state.select_one(None);
            self.state.pending = None;
        }
    }
    fn network_chooser(&mut self, ui: &mut egui::Ui) {
        let current = self
            .document
            .networks
            .iter()
            .enumerate()
            .find(|(_, n)| n.id == self.state.active)
            .map(|(i, n)| format!("{} · {}", i + 1, n.name))
            .unwrap_or_default();
        const NAVIGATION_WIDTH: f32 = 180.0;
        egui::ComboBox::from_id_salt("network-navigation")
            .width(NAVIGATION_WIDTH)
            .truncate()
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (index, network) in self.document.networks.iter().enumerate() {
                    let label = format!(
                        "{} · {} · {} {}{}",
                        index + 1,
                        network.name,
                        network.graph.blocks.len(),
                        crate::i18n::tr("blokker"),
                        if network.enabled {
                            String::new()
                        } else {
                            format!(" · {}", crate::i18n::tr("Utelatt fra bygg"))
                        }
                    );
                    let response = ui.selectable_label(self.state.active == network.id, label);
                    self.targets
                        .insert(format!("network-nav-{}", network.id), response.rect);
                    if response.clicked() {
                        self.state.active = network.id;
                        self.state.select_one(None);
                        self.state.pending = None;
                        self.state.wire_drag = false;
                        self.state.reveal_network = Some(network.id);
                        self.state.inspector = true;
                        procerion_ui::menu::close(ui);
                    }
                }
            });
    }
    pub fn show(&mut self, ui: &mut egui::Ui, editable: bool, supported: &[String], dynamic_timer_pt: &[String]) {
        let mut capabilities=supported.to_vec();
        // Jumps and returns become plain ST (IF guards), so every FBD target takes them.
        if supported.iter().any(|k| k == "output") {capabilities.extend(["jump".to_string(), "return".to_string()]);}
        for kind in dynamic_timer_pt {if ["ton","tof","tp"].contains(&kind.as_str()) && supported.iter().any(|k|k==kind) {capabilities.push(format!("{kind}_dynamic_pt"));}}
        let supported=capabilities.as_slice();
        let scope = ui.scope_id().with("fbd-editor");
        let keyboard = scope.with("keyboard");
        ui.interact(
            Rect::from_min_size(ui.min_rect().min, Vec2::splat(1.)),
            keyboard,
            Sense::focusable_noninteractive(),
        );
        if std::mem::take(&mut self.state.focus_canvas) {
            ui.memory_mut(|memory| memory.request_focus(keyboard));
        }
        let (mut copy, mut paste, mut delete) = (false, false, false);
        let mut cut = false;
        let (mut undo, mut redo) = (false, false);
        let mut movement = Vec2::ZERO;
        if ui.memory(|m| m.has_focus(keyboard)) {
            ui.input_mut(|i| {
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::A) {
                    if let Some(network) = self.document.networks.iter().find(|n| n.id == self.state.active) {
                        self.state.group = network.graph.blocks.iter().map(|b| b.id).collect();
                        self.state.selected = self.state.group.iter().next().map(|id| (network.id, *id));
                    }
                }
                let previous_missing = i.consume_key(egui::Modifiers::SHIFT, egui::Key::F8);
                let next_missing = i.consume_key(egui::Modifiers::NONE, egui::Key::F8);
                if i.consume_key(egui::Modifiers::NONE, egui::Key::Home) {
                    self.reveal_selection();
                }
                if previous_missing || next_missing {
                    let missing: Vec<_> = self
                        .document
                        .networks
                        .iter()
                        .filter(|n| n.enabled)
                        .flat_map(|n| {
                            n.graph
                                .blocks
                                .iter()
                                .filter(|b| {
                                    (0..b.inputs()).any(|pin| {
                                        !n.graph.wires.iter().any(|w| w.to == b.id && w.pin == pin)
                                    })
                                })
                                .map(|b| (n.id, b.id))
                        })
                        .collect();
                    if !missing.is_empty() {
                        let current = self
                            .state
                            .selected
                            .and_then(|selected| missing.iter().position(|item| *item == selected));
                        let index = match current {
                            Some(index) if previous_missing => {
                                (index + missing.len() - 1) % missing.len()
                            }
                            Some(index) => (index + 1) % missing.len(),
                            None if previous_missing => missing.len() - 1,
                            None => 0,
                        };
                        let selected = missing[index];
                        self.state.active = selected.0;
                        self.state.select_one(Some(selected));
                        self.state.reveal = Some(selected);
                        self.state.inspector = true;
                        self.state.pending = None;
                        self.state.wire_drag = false;
                    } else {
                        self.state.message =
                            crate::i18n::tr("Ingen ukoblede innganger i aktive networks").into();
                    }
                }
                let first = i.consume_key(egui::Modifiers::COMMAND, egui::Key::Home);
                let last = i.consume_key(egui::Modifiers::COMMAND, egui::Key::End);
                let previous = i.consume_key(egui::Modifiers::ALT, egui::Key::PageUp);
                let next = i.consume_key(egui::Modifiers::ALT, egui::Key::PageDown);
                if first || last || previous || next {
                    let count = self.document.networks.len();
                    if count > 0 {
                        let current = self
                            .document
                            .networks
                            .iter()
                            .position(|n| n.id == self.state.active)
                            .unwrap_or(0);
                        let index = if first {
                            0
                        } else if last {
                            count - 1
                        } else if previous {
                            current.saturating_sub(1)
                        } else {
                            (current + 1).min(count - 1)
                        };
                        let id = self.document.networks[index].id;
                        self.state.active = id;
                        self.state.select_one(None);
                        self.state.reveal_network = Some(id);
                        self.state.pending = None;
                        self.state.wire_drag = false;
                        self.state.inspector = true;
                    }
                }
                if i.consume_key(egui::Modifiers::NONE, egui::Key::F2) && editable {
                    let can_rename = self.state.selected.is_some_and(|(network, block)| {
                        self.document
                            .networks
                            .iter()
                            .find(|n| n.id == network)
                            .and_then(|n| n.graph.blocks.iter().find(|b| b.id == block))
                            .is_some_and(|b| supported.iter().any(|kind| kind == b.kind.id()))
                    });
                    if can_rename {
                        self.state.inspector = true;
                        self.state.focus_name = true;
                        self.state.pending = None;
                        self.state.wire_drag = false;
                    } else if self.state.selected.is_none() {
                        self.state.inspector = true;
                        self.state.focus_network_name = true;
                        self.state.pending = None;
                        self.state.wire_drag = false;
                    }
                }
                if i.consume_key(egui::Modifiers::COMMAND, egui::Key::F) {
                    self.find_open = true;
                    self.find_focus = true;
                }
                let step = if self.state.snap { 24. } else { 1. };
                for (key, direction) in [
                    (egui::Key::ArrowLeft, Vec2::new(-1., 0.)),
                    (egui::Key::ArrowRight, Vec2::new(1., 0.)),
                    (egui::Key::ArrowUp, Vec2::new(0., -1.)),
                    (egui::Key::ArrowDown, Vec2::new(0., 1.)),
                ] {
                    if i.consume_key(egui::Modifiers::SHIFT, key) {
                        movement += direction * step * 10.;
                    } else if i.consume_key(egui::Modifiers::NONE, key) {
                        movement += direction * step;
                    }
                }
                let shift_command = egui::Modifiers {
                    shift: true,
                    ..egui::Modifiers::COMMAND
                };
                redo = i.consume_key(shift_command, egui::Key::Z)
                    || i.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
                undo = !redo && i.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
                let duplicate = i.consume_key(egui::Modifiers::COMMAND, egui::Key::D);
                if duplicate && editable {
                    if let Some(selected) = self.state.selected {
                        let supported_block = self
                            .document
                            .networks
                            .iter()
                            .find(|n| n.id == selected.0)
                            .and_then(|n| n.graph.blocks.iter().find(|b| b.id == selected.1))
                            .is_some_and(|b| supported.iter().any(|kind| kind == b.kind.id()));
                        if supported_block {
                            self.state.duplicate_request = Some(selected);
                        }
                    }
                }
                cut = editable && i.consume_key(egui::Modifiers::COMMAND, egui::Key::X);
                copy = cut || i.consume_key(egui::Modifiers::COMMAND, egui::Key::C);
                paste = i.consume_key(egui::Modifiers::COMMAND, egui::Key::V);
                delete = i.consume_key(egui::Modifiers::NONE, egui::Key::Delete);
                i.events.retain(|event| match event {
                    egui::Event::Cut if editable => {
                        cut = true;
                        copy = true;
                        false
                    }
                    egui::Event::Copy => {
                        copy = true;
                        false
                    }
                    egui::Event::Paste(_) => {
                        paste = true;
                        false
                    }
                    _ => true,
                });
            });
        }
        if editable && !ui.input(|i| i.pointer.any_down()) {
            if undo {
                self.undo_document();
            } else if redo {
                self.redo_document();
            }
        }
        let mut before = self.document.clone();
        if editable && movement != Vec2::ZERO && !ui.input(|i| i.pointer.any_down()) {
            if let Some((network, _)) = self.state.selected {
                if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == network) {
                    move_selection(network, &self.state, movement, self.state.snap);
                }
            }
        }
        if editable && delete {
            self.delete_selection();
        }
        self.targets.clear();
        // After a library upgrade (or an edited project FB) the blocks keep their old interface
        // until updated; all of them can be updated at once.
        let outdated = crate::fb_interface::outdated(&self.document, &self.project_blocks);
        if outdated > 0 && !self.project_blocks_busy {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(theme::accent(), crate::i18n::format("{} project FB blocks use an older interface of their FB (for example after a library upgrade).", &[&outdated.to_string()]));
                let response = ui.add_enabled(editable && supported.iter().any(|id| id == "user_fb"), egui::Button::new(crate::i18n::tr("Update all blocks…")));
                self.targets.insert("update-all-project-interfaces".into(), response.rect);
                if response.clicked() {
                    match crate::fb_interface::plan_all(&self.document, &self.project_blocks) {
                        Ok(plan) => self.interface_update_all = Some(plan),
                        Err(error) => self.state.message = error,
                    }
                }
            });
        }
        // The other tools are in the ribbon's FBD tab, which asks for them by this name.
        let tools_id = self.tools_id.unwrap_or(scope);
        let mut tools = Tools::begin(ui.ctx(), tools_id);
        let selected = self.state.selected.is_some();
        ui.horizontal(|ui| {
            theme::flat(ui);
            let undo = ui.add_enabled(
                editable && !self.undo.is_empty(),
                crate::icons::ToolButton::new("undo", crate::i18n::tr("Angre diagram")),
            );
            if undo.clicked() | tools.offer(Tool::Undo, editable && !self.undo.is_empty()) {
                self.undo_document();
                before = self.document.clone();
            }
            let redo = ui.add_enabled(
                editable && !self.redo.is_empty(),
                crate::icons::ToolButton::new("redo", crate::i18n::tr("Gjør om diagram")),
            );
            if redo.clicked() | tools.offer(Tool::Redo, editable && !self.redo.is_empty()) {
                self.redo_document();
                before = self.document.clone();
            }
            let find = ui.add(crate::icons::ToolButton::new("find", crate::i18n::tr("Finn blokk …")));
            if find.clicked() | tools.offer(Tool::Find, true) {
                self.find_open = true;
                self.find_focus = true;
            }
            ui.separator();
            self.network_chooser(ui);
            let zoom = self.state.zoom();
            let picker = egui::ComboBox::from_id_salt(scope.with("canvas-zoom"))
                .width(72.)
                .selected_text(format!("{:.0}%", zoom * 100.))
                .show_ui(ui, |ui| {
                    for percent in [25, 50, 75, 100, 125, 150, 200] {
                        let response = ui.selectable_label((zoom * 100. - percent as f32).abs() < 0.1, format!("{percent}%"));
                        self.targets.insert(format!("canvas-zoom-{percent}"), response.rect);
                        if response.clicked() {
                            self.state.canvas_zoom = Some(percent as f32 / 100.);
                            self.state.marquee = None;
                            procerion_ui::menu::close(ui);
                        }
                    }
                });
            self.targets.insert("canvas-zoom-picker".into(), picker.response.rect);
            picker.response.on_hover_text(crate::i18n::tr("Diagram zoom only. Toolbar, network headers and properties keep their size. 100% resets the view."));
            let fit = crate::icons::tool(ui, true, "focus", "Fit network");
            self.targets.insert("fit-network".into(), fit.rect);
            if fit.clicked() | tools.offer(Tool::Fit, true) {
                self.state.fit_request = true;
            }
            // What the diagram waits for, beside the tools, so it takes no row of its own.
            let hint = if self.state.tool.is_some() {
                Some(crate::i18n::tr("Klikk i et network for å plassere blokken. Esc avbryter.").to_owned())
            } else {
                self.state.pending.map(|(network, _)| {
                    crate::i18n::format("Velg en inngangsport i network-ID {}. Esc avbryter.", &[&network.to_string()])
                })
            };
            if let Some(hint) = hint {
                ui.add(egui::Label::new(egui::RichText::new(hint).color(theme::accent())).truncate());
            }
        });
        tools.toggle(Tool::Snap, true, &mut self.state.snap);
        if tools.offer(Tool::SnapSelected, editable && selected) {
            if let Some((network, _)) = self.state.selected {
                if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == network) {
                    move_selection(network, &self.state, Vec2::ZERO, true);
                }
            }
        }
        cut |= tools.offer(Tool::Cut, editable && selected);
        copy |= tools.offer(Tool::Copy, selected);
        if copy || cut {
            if let Some((network, block)) = self.state.selected {
                let ids: std::collections::BTreeSet<_> = self.document.networks.iter()
                    .find(|n| n.id == network).into_iter().flat_map(|n| n.graph.blocks.iter())
                    .filter(|b| self.state.contains(network, b.id)).map(|b| b.id).collect();
                if let Some(source) = self.document.networks.iter().find(|n| n.id == network) {
                    self.clipboard = source.graph.blocks.iter().find(|b| b.id == block).cloned();
                    self.clipboard_group = crate::fbd_fragment::Fragment::capture(source, &ids);
                }
                self.clipboard_cut = cut && editable;
                if self.clipboard.is_some() {
                    ui.ctx().copy_text(format!("Procerion FBD selection · {} blocks", ids.len()));
                }
                if self.clipboard_cut {
                    if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == network) {
                        for id in ids { network.graph.remove(id); }
                    }
                    self.state.select_one(None);
                    self.state.pending = None;
                    self.state.wire_drag = false;
                }
            }
        }
        let can_paste = editable && self.clipboard_supported(supported);
        if tools.offer(Tool::Paste, can_paste) || (paste && can_paste) {
            self.paste_clipboard(self.state.active);
        }
        let duplicable = editable && self.state.selected.is_some_and(|(network, id)| {
            self.document.networks.iter().find(|n| n.id == network)
                .and_then(|n| n.graph.blocks.iter().find(|b| b.id == id))
                .is_some_and(|b| supported.iter().any(|kind| kind == b.kind.id()))
        });
        if tools.offer(Tool::Duplicate, duplicable) {
            self.state.duplicate_request = self.state.selected;
        }
        if tools.offer(Tool::Delete, editable && (selected || self.state.selected_wire.is_some())) {
            self.delete_selection();
        }
        let room = editable && self.document.networks.len() < 128;
        let added = if tools.offer(Tool::AddNetwork, room) {
            Some(self.document.add_network())
        } else if tools.offer(Tool::DuplicateNetwork, room) {
            Some(self.document.duplicate_network(self.state.active))
        } else {
            None
        };
        match added {
            Some(Ok(id)) => {
                self.state.active = id;
                self.state.select_one(None);
                self.state.pending = None;
                self.state.reveal_network = Some(id);
            }
            Some(Err(error)) => self.state.message = error,
            None => {}
        }
        for (tool, kind) in [
            (Tool::Input, BlockKind::Input),
            (Tool::Output, BlockKind::Output),
            (Tool::And, BlockKind::And),
            (Tool::Or, BlockKind::Or),
            (Tool::Not, BlockKind::Not),
            (Tool::Ton, BlockKind::Ton),
        ] {
            let on = self.state.tool == Some(kind);
            if tools.offer_state(tool, editable && supported.iter().any(|id| id == kind.id()), on) {
                self.state.tool = (!on).then_some(kind);
                self.state.project_tool = None;
                self.state.pending = None;
            }
        }
        if tools.offer(Tool::Reveal, selected) {
            self.reveal_selection();
        }
        if tools.offer(Tool::References, true) {
            self.references_open = true;
        }
        tools.toggle(Tool::MissingInputs, true, &mut self.state.show_missing);
        for (tool, collapse) in [(Tool::CollapseAll, true), (Tool::ExpandAll, false)] {
            if tools.offer(tool, true) {
                if collapse {
                    self.state.collapsed = self.document.networks.iter().map(|n| n.id).collect();
                } else {
                    self.state.collapsed.clear();
                }
                self.state.pending = None;
                self.state.wire_drag = false;
                self.state.reveal = None;
                self.state.reveal_network = None;
            }
        }
        tools.toggle(Tool::Feedback, true, &mut self.state.feedback);
        let stateful = self.document.networks.iter().filter(|n| n.enabled).any(|n| {
            n.graph.wires.iter().any(|w| w.feedback)
                || n.graph.blocks.iter().any(|b| {
                    matches!(b.kind, BlockKind::Sr | BlockKind::Rs | BlockKind::Rising | BlockKind::Falling | BlockKind::Ton | BlockKind::Tof | BlockKind::Tp | BlockKind::Ctu | BlockKind::Ctd | BlockKind::Ctud)
                        || b.numeric_ports()
                        || !b.binding.is_empty()
                })
        });
        if stateful {
            self.state.preview = false;
        }
        tools.toggle(Tool::Preview, !stateful, &mut self.state.preview);
        if tools.offer(Tool::SaveDiagram, editable) {
            self.save();
        }
        if tools.offer(Tool::OpenDiagram, editable) {
            self.load();
        }
        tools.offer(Tool::Shortcuts, true);
        tools.end(ui.ctx(), tools_id);

        self.find_blocks(ui.ctx(), scope);
        self.references(ui.ctx(), scope);
        if !self
            .document
            .networks
            .iter()
            .any(|n| n.id == self.state.active)
        {
            self.state.active = self.document.networks.first().map(|n| n.id).unwrap_or(0);
            self.state.select_one(None);
            self.state.pending = None;
        }
        // In its own scope, so the toolbox below keeps its widget ids (and a field there its
        // focus) when a message comes or goes.
        ui.scope(|ui| {
            if !self.state.message.is_empty() {
                ui.label(&self.state.message);
            }
        });
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.state.selected_wire = None;
            self.state.pending = None;
            self.state.tool = None;
            self.state.marquee = None;
        }
        ui.separator();
        let diagram_clip = ui.clip_rect();
        // In a narrow pane the toolbox would leave no room for the diagram: it is folded to a
        // button until it is asked for, or one of its fields is to be filled in.
        let narrow = ui.available_width() < NARROW_PANE;
        let shown_id = scope.with("toolbox-shown");
        if self.state.focus_name || self.state.focus_network_name || self.state.focus_pin.is_some() {
            ui.data_mut(|d| d.insert_temp(shown_id, true));
        }
        if narrow && !ui.data(|d| d.get_temp(shown_id)).unwrap_or(false) {
            egui::Panel::right(scope.with("toolbox-folded"))
                .exact_size(34.)
                .resizable(false)
                .frame(egui::Frame::new().fill(theme::header()).inner_margin(4))
                .show(ui, |ui| {
                    if crate::icons::tool(ui, true, "pane-right", "Show the toolbox").clicked() {
                        ui.data_mut(|d| d.insert_temp(shown_id, true));
                    }
                });
        } else {
            egui::Panel::right(scope.with("toolbox"))
                .default_size(230.)
                .size_range(200. ..=600.)
                .resizable(true)
                .frame(egui::Frame::new().fill(theme::header()).inner_margin(10))
                .show(ui, |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(diagram_clip));
                    if narrow && crate::icons::tool(ui, true, "disclosure-right", "Hide the toolbox").clicked() {
                        ui.data_mut(|d| d.insert_temp(shown_id, false));
                    }
                    self.toolbox(ui, scope, editable, supported);
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                ui.set_clip_rect(ui.clip_rect().intersect(diagram_clip));
                self.networks(ui, scope, editable, supported);
            });
        if self.state.wire_drag
            && ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary))
        {
            self.state.wire_drag = false;
            self.state.pending = None;
        }
        if let Some((network_id, block_id, cut)) = self.state.clipboard_request.take() {
            if let Some(network) = self
                .document
                .networks
                .iter_mut()
                .find(|n| n.id == network_id)
            {
                if let Some(block) = network.graph.blocks.iter().find(|b| b.id == block_id) {
                    self.clipboard = Some(block.clone());
                    self.clipboard_group = None;
                    self.clipboard_cut = cut && editable;
                    ui.ctx()
                        .copy_text(format!("Procerion FBD block · {}", block.name));
                    if self.clipboard_cut {
                        network.graph.remove(block_id);
                        self.state.select_one(None);
                        self.state.pending = None;
                        self.state.wire_drag = false;
                    }
                }
            }
        }
        if let Some((network, block)) = self.state.duplicate_request.take() {
            if editable {
                let source = self.document.networks.iter().find(|n| n.id == network);
                let ids = source.into_iter().flat_map(|n| n.graph.blocks.iter())
                    .filter(|b| self.state.contains(network, b.id)).map(|b| b.id).collect();
                let fragment = source.and_then(|n| crate::fbd_fragment::Fragment::capture(n, &ids));
                let result = if let Some(fragment) = fragment {
                    if fragment.supported(supported) {
                        fragment.paste(&mut self.document, network, false)
                    } else {
                        Err(crate::i18n::tr("The target profile does not support every selected block").into())
                    }
                } else {
                    let block = source.and_then(|n| n.graph.blocks.iter().find(|b| b.id == block)).cloned();
                    match block {
                        Some(block) => self.document.paste_block(network, &block).map(|id| vec![id]),
                        None => Err(crate::i18n::tr("Select a block first").into()),
                    }
                };
                match result {
                    Ok(ids) => {
                        self.state.active = network;
                        self.state.select_one(ids.first().map(|id| (network, *id)));
                        if ids.len() > 1 { self.state.group = ids.into_iter().collect(); }
                        self.state.reveal = self.state.selected;
                        self.state.inspector = true;
                        self.state.pending = None;
                        self.state.wire_drag = false;
                        self.state.message.clear();
                    }
                    Err(error) => self.state.message = error,
                }
            }
        }
        self.interface_update_ui(ui.ctx(), scope, editable, supported);
        self.interface_update_all_ui(ui.ctx(), scope, editable, supported);
        self.retype_ui(ui.ctx(), scope, editable);
        self.expanded_execute(ui.ctx(), scope, editable, supported);
        if editable && before != self.document {
            if self.pending_history.is_none() {
                self.pending_history = Some(before);
            }
            self.redo.clear();
        }
        if !ui.input(|i| i.pointer.any_down()) {
            if let Some(document) = self.pending_history.take() {
                self.undo.push(document);
                if self.undo.len() > 32 {
                    self.undo.remove(0);
                }
            }
        }
        if let Some(kind) =
            self.conversion
                .show(ui.ctx(), scope, editable, supported, &mut self.targets)
        {
            self.state.tool = Some(kind);
            self.state.project_tool = None;
            self.state.pending = None;
        }
        if !self.conversion.open && self.execute_expanded.is_none() {
            self.placement_preview(ui, scope, editable, supported);
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                keyboard,
                egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    ..Default::default()
                },
            )
        });
    }
    fn expanded_execute(
        &mut self,
        ctx: &egui::Context,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        let Some((network, id)) = self.execute_expanded else {
            return;
        };
        let Some(block) = self
            .document
            .networks
            .iter_mut()
            .find(|item| item.id == network)
            .and_then(|network| {
                network
                    .graph
                    .blocks
                    .iter_mut()
                    .find(|block| block.id == id && block.kind == BlockKind::Execute)
            })
        else {
            self.execute_expanded = None;
            return;
        };
        let editable = editable && supported.iter().any(|kind| kind == "execute");
        let mut close = false;
        let response = egui::Modal::new(scope.with("expanded-execute")).show(ctx, |ui| {
            ui.set_width(720_f32.min((ctx.content_rect().width() - 60.).max(200.)));
            ui.heading(crate::i18n::format("Execute · {}", &[&block.name.to_string()]));
            ui.weak(crate::i18n::tr(
                "Endringer brukes direkte i diagrammet. Bruk Angre for å reversere.",
            ));
            ui.separator();
            egui::ScrollArea::both()
                .id_salt("expanded-execute-scroll")
                .max_height((ctx.content_rect().height() * 0.6).max(120.))
                .show(ui, |ui| {
                    execute_code_field(
                        ui,
                        scope.with(("execute-code", network, id)),
                        network,
                        id,
                        block,
                        editable,
                        20,
                        &mut self.execute_reveal,
                        &mut self.execute_highlight,
                        &mut self.targets,
                    );
                });
            let button = ui.button(crate::i18n::tr("Lukk"));
            self.targets.insert("execute-close".into(), button.rect);
            close = button.clicked();
        });
        if close || response.should_close() {
            self.execute_expanded = None;
        }
    }

    fn placement_preview(
        &mut self,
        ui: &egui::Ui,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        let Some(kind) = self.state.tool else {
            return;
        };
        if !editable
            || !supported.iter().any(|id| id == kind.id())
            || self.document.block_count() >= 512
        {
            return;
        }
        let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
            return;
        };
        let canvas = self.targets.iter().find_map(|(key, rect)| {
            let id = key.strip_prefix("canvas-")?.parse::<u64>().ok()?;
            let visible = self.targets.get(&format!("canvas-visible-{id}"))?;
            (visible.contains(pointer) && rect.contains(pointer)).then_some(*rect)
        });
        let zoom = if canvas.is_some() { self.state.zoom() } else { 1. };
        let position = if let Some(canvas) = canvas {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
            let mut location = (pointer - canvas.min) / zoom;
            if self.state.snap && !ui.input(|input| input.modifiers.alt) {
                location = Vec2::new(grid(location.x, 4000.), grid(location.y, 3000.));
            }
            canvas.min + Vec2::new(location.x.clamp(0., 4000.), location.y.clamp(0., 3000.)) * zoom
        } else {
            pointer + Vec2::new(18., 18.)
        };
        let mut block = placement_block(kind, 0, Vec2::ZERO);
        block.user_fb = self.state.project_tool.clone();
        let rect = Rect::from_min_size(position, Vec2::new(180., block.height()));
        self.targets.insert("placement-preview".into(), Rect::from_min_size(position, rect.size() * zoom));
        // A paint-only overlay cannot intercept the placement click or modify history.
        let painter = ui.ctx().layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            scope.with("placement-preview"),
        ));
        let transform = egui::emath::TSTransform::from_translation(position.to_vec2() * (1. - zoom))
            * egui::emath::TSTransform::from_scaling(zoom);
        ui.ctx().set_transform_layer(painter.layer_id(), transform);

        painter.rect_filled(rect, 4., Color32::from_rgba_unmultiplied(60, 72, 83, 130));
        painter.rect_stroke(
            rect,
            4.,
            Stroke::new(1.5_f32, theme::accent().gamma_multiply(0.65)),
            egui::StrokeKind::Inside,
        );
        let text = Color32::from_white_alpha(180);
        painter.text(
            rect.center_top() + Vec2::new(0., 13.),
            egui::Align2::CENTER_CENTER,
            block.label(),
            egui::FontId::proportional(12.),
            text,
        );
        crate::block_symbols::paint(
            &painter,
            Rect::from_center_size(rect.center(), Vec2::new(48., 28.)),
            kind,
            Color32::from_rgba_unmultiplied(160, 207, 220, 155),
        );
        for pin in 0..block.inputs() {
            let point = port(rect, true, pin);
            painter.circle_filled(
                point,
                4.,
                Color32::from_rgba_unmultiplied(116, 174, 182, 170),
            );
            painter.text(
                point + Vec2::new(8., 0.),
                egui::Align2::LEFT_CENTER,
                block.input_name(pin),
                egui::FontId::monospace(9.),
                text,
            );
        }
        for output_pin in 0..block.outputs() {
            let point = output_port(rect, &block, output_pin);
            painter.circle_filled(
                point,
                4.,
                Color32::from_rgba_unmultiplied(245, 150, 40, 170),
            );
            painter.text(
                point - Vec2::new(8., 0.),
                egui::Align2::RIGHT_CENTER,
                block.output_name_at(output_pin),
                egui::FontId::monospace(9.),
                text,
            );
        }
    }

    fn references(&mut self, ctx: &egui::Context, scope: egui::Id) {
        if !self.references_open {
            return;
        }
        let mut variables = BTreeMap::new();
        for name in self.binding_variables.iter().chain(
            self.document
                .networks
                .iter()
                .flat_map(|n| n.graph.blocks.iter().map(|b| &b.binding)),
        ) {
            if !name.is_empty() {
                variables
                    .entry(name.to_lowercase())
                    .or_insert_with(|| name.clone());
            }
        }
        if !variables.contains_key(&self.reference_variable.to_lowercase()) {
            self.reference_variable = variables.values().next().cloned().unwrap_or_default();
        }
        let mut open = self.references_open;
        let mut chosen = None;
        egui::Window::new(crate::i18n::tr("Variabelbruk i FBD"))
            .id(scope.with("fbd-references"))
            .open(&mut open)
            .default_width(440.)
            .show(ctx, |ui| {
                crate::theme::note(ui, crate::i18n::tr(
                    "Gjelder variabelbindinger i dette FBD-dokumentet",
                ));
                egui::ComboBox::from_id_salt("reference-variable")
                    .selected_text(&self.reference_variable)
                    .show_ui(ui, |ui| {
                        for name in variables.values() {
                            ui.selectable_value(&mut self.reference_variable, name.clone(), name);
                        }
                    });
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("reference-access")
                        .selected_text(crate::i18n::tr(match self.reference_access {
                            1 => "Leser",
                            2 => "Skriver",
                            _ => "Alle referanser",
                        }))
                        .show_ui(ui, |ui| {
                            for (value, label) in
                                [(0, "Alle referanser"), (1, "Leser"), (2, "Skriver")]
                            {
                                ui.selectable_value(
                                    &mut self.reference_access,
                                    value,
                                    crate::i18n::tr(label),
                                );
                            }
                        });
                    ui.checkbox(
                        &mut self.reference_enabled_only,
                        crate::i18n::tr("Bare aktive networks"),
                    );
                });
                if !self.reference_variable.is_empty() {
                    let declared = self
                        .binding_variables
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(&self.reference_variable));
                    if !declared {
                        let warning = ui.colored_label(
                            crate::theme::warning(),
                            crate::i18n::tr("BOOL-deklarasjon ikke funnet i dette dokumentet"),
                        );
                        self.targets
                            .insert("reference-undeclared".into(), warning.rect);
                    }
                    let writers = self
                        .document
                        .networks
                        .iter()
                        .filter(|n| n.enabled)
                        .flat_map(|n| &n.graph.blocks)
                        .filter(|b| {
                            b.kind == BlockKind::Output
                                && b.binding.eq_ignore_ascii_case(&self.reference_variable)
                        })
                        .count();
                    if writers > 1 {
                        let warning = ui.colored_label(
                            crate::theme::error(),
                            format!(
                                "{}: {writers}",
                                crate::i18n::tr("Flere skrivere i aktive networks")
                            ),
                        );
                        self.targets
                            .insert("reference-multiple-writers".into(), warning.rect);
                    }
                }
                let mut csv = String::from("variable,access,network_order,network_name,network_enabled,block_id,block_name,block_type\r\n");
                let mut count = 0;
                egui::ScrollArea::vertical()
                    .max_height(300.)
                    .show(ui, |ui| {
                        for (index, network) in self.document.networks.iter().enumerate() {
                            if self.reference_enabled_only && !network.enabled {
                                continue;
                            }
                            for block in network.graph.blocks.iter().filter(|b| {
                                !b.binding.is_empty()
                                    && b.binding.eq_ignore_ascii_case(&self.reference_variable)
                                    && match self.reference_access {
                                        1 => b.kind == BlockKind::Input,
                                        2 => b.kind == BlockKind::Output,
                                        _ => true,
                                    }
                            }) {
                                let access = match block.kind {
                                    BlockKind::Input => "Leser",
                                    BlockKind::Output => "Skriver",
                                    _ => "Variabelbinding",
                                };
                                let row = [block.binding.clone(),
                                    match block.kind { BlockKind::Input => "read", BlockKind::Output => "write", _ => "binding" }.into(),
                                    (index + 1).to_string(), network.name.clone(), network.enabled.to_string(),
                                    block.id.to_string(), block.name.clone(), block.kind.id().into()];
                                csv.push_str(&row.iter().map(|value| crate::watch_export::field(value)).collect::<Vec<_>>().join(","));
                                csv.push_str("\r\n");
                                let label = format!(
                                    "{} · {} · Network {} ({}){}",
                                    crate::i18n::tr(access),
                                    block.name,
                                    index + 1,
                                    network.name,
                                    if network.enabled {
                                        String::new()
                                    } else {
                                        format!(" · {}", crate::i18n::tr("Utelatt fra bygg"))
                                    }
                                );
                                let response = ui.selectable_label(
                                    self.state.selected == Some((network.id, block.id)),
                                    label,
                                );
                                self.targets.insert(
                                    format!("reference-{}-{}", network.id, block.id),
                                    response.rect,
                                );
                                if response.clicked() {
                                    chosen = Some((network.id, block.id));
                                }
                                count += 1;
                            }
                        }
                    });
                if count == 0 {
                    ui.weak(crate::i18n::tr("Ingen variabelbindinger funnet"));
                }
                if ui.add_enabled(count > 0, egui::Button::new(crate::i18n::tr("Kopier referanser som CSV"))).clicked() {
                    ui.ctx().copy_text(csv);
                }
            });
        if let Some(selected) = chosen {
            self.state.active = selected.0;
            self.state.select_one(Some(selected));
            self.state.reveal = Some(selected);
            self.state.inspector = true;
            self.state.pending = None;
            self.state.wire_drag = false;
            ctx.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            open = false;
        }
        self.references_open = open;
    }
    fn find_blocks(&mut self, ctx: &egui::Context, scope: egui::Id) {
        if !self.find_open {
            return;
        }
        if self
            .find_network
            .is_some_and(|id| !self.document.networks.iter().any(|n| n.id == id))
        {
            self.find_network = None;
        }
        let mut open = self.find_open;
        let mut chosen = None;
        egui::Window::new(crate::i18n::tr("Finn blokk …"))
            .id(scope.with("find-blocks"))
            .open(&mut open)
            .default_width(420.)
            .resizable(false)
            .show(ctx, |ui| {
                let input = ui.add(
                    crate::theme::field(&mut self.find_query)
                        .id(scope.with("block-query"))
                        .char_limit(256)
                        .hint_text(crate::theme::hint(crate::i18n::tr(
                            "Søk på navn, type, kommentar, binding eller network …",
                        ))),
                );
                if std::mem::take(&mut self.find_focus) {
                    input.request_focus();
                }
                let network_label = self
                    .document
                    .networks
                    .iter()
                    .enumerate()
                    .find(|(_, n)| Some(n.id) == self.find_network)
                    .map(|(index, n)| format!("{} · {}", index + 1, n.name))
                    .unwrap_or_else(|| crate::i18n::tr("Alle networks").into());
                egui::ComboBox::from_id_salt("find-network-filter")
                    .selected_text(network_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.find_network,
                            None,
                            crate::i18n::tr("Alle networks"),
                        );
                        for (index, network) in self.document.networks.iter().enumerate() {
                            ui.selectable_value(
                                &mut self.find_network,
                                Some(network.id),
                                format!("{} · {}", index + 1, network.name),
                            );
                        }
                    });
                let missing_filter = ui.checkbox(
                    &mut self.find_unconnected,
                    crate::i18n::tr("Bare blokker med ukoblede innganger"),
                );
                self.targets
                    .insert("find-unconnected".into(), missing_filter.rect);
                let filter = self.find_query.trim().to_lowercase();
                let mut count = 0;
                egui::ScrollArea::vertical()
                    .max_height(300.)
                    .show(ui, |ui| {
                        for (index, network) in self.document.networks.iter().enumerate() {
                            if self.find_network.is_some_and(|id| id != network.id) {
                                continue;
                            }
                            for block in &network.graph.blocks {
                                if self.find_unconnected
                                    && !(0..block.inputs()).any(|pin| {
                                        !network
                                            .graph
                                            .wires
                                            .iter()
                                            .any(|w| w.to == block.id && w.pin == pin)
                                    })
                                {
                                    continue;
                                }
                                let haystack = format!(
                                    "{} {} {} {} {}",
                                    block.comment,
                                    block.name,
                                    block.label(),
                                    block.binding,
                                    network.name
                                )
                                .to_lowercase();
                                if !filter.is_empty() && !haystack.contains(&filter) {
                                    continue;
                                }
                                count += 1;
                                let response = ui.selectable_label(
                                    self.state.selected == Some((network.id, block.id)),
                                    crate::i18n::format("{} · {} · Network {} ({})", &[&block.name.to_string(), &(block.label()).to_string(), &(index + 1).to_string(), &network.name.to_string()]),
                                );
                                self.targets.insert(
                                    format!("find-block-{}-{}", network.id, block.id),
                                    response.rect,
                                );
                                if response.clicked() {
                                    chosen = Some((network.id, block.id));
                                }
                            }
                        }
                    });
                if count == 0 {
                    ui.label(crate::i18n::tr("Ingen blokker samsvarer med søket."));
                }
            });
        if let Some((network, block)) = chosen {
            self.state.active = network;
            self.state.select_one(Some((network, block)));
            self.state.reveal = Some((network, block));
            self.state.inspector = true;
            self.state.pending = None;
            self.state.tool = None;
            ctx.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            open = false;
        }
        self.find_open = open;
    }
    fn save(&mut self) {
        let serialized = self
            .document
            .validate()
            .and_then(|_| toml::to_string_pretty(&self.document).map_err(|e| e.to_string()));
        self.state.message = match serialized {
            Err(error) => error,
            Ok(text) => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("Procerion FBD", &["toml"])
                    .set_file_name("diagram.fbd.toml")
                    .save_file()
                {
                    std::fs::write(path, text)
                        .map(|_| crate::i18n::tr("Diagram og network-rekkefølge lagret").into())
                        .unwrap_or_else(|e| e.to_string())
                } else {
                    crate::i18n::tr("Lagring avbrutt").into()
                }
            }
        };
    }
    fn load(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Procerion FBD", &["toml"])
            .pick_file()
        {
            let parsed = (|| {
                use std::io::Read;
                let mut text = String::new();
                std::fs::File::open(path)
                    .map_err(|e| e.to_string())?
                    .take(2 * 1024 * 1024 + 1)
                    .read_to_string(&mut text)
                    .map_err(|e| e.to_string())?;
                if text.len() > 2 * 1024 * 1024 {
                    return Err(crate::i18n::tr("Diagrammet overskrider 2 MiB").into());
                }
                Document::from_toml(&text)
            })();
            match parsed {
                Ok(document) => {
                    self.replace_diagram(document);
                }
                Err(error) => self.state.message = error,
            }
        }
    }
    fn toolbox(
        &mut self,
        ui: &mut egui::Ui,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        ui.strong(crate::i18n::tr("Verktøykasse"));
        theme::tab_strip(ui, |ui| {
            for (properties, label) in [(false, "Palett"), (true, "Egenskaper")] {
                if theme::panel_tab(ui, self.state.inspector == properties, crate::i18n::tr(label)).clicked() {
                    self.state.inspector = properties;
                }
            }
        });
        if !self.state.inspector {
            ui.add(
                crate::theme::field(&mut self.search)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Søk etter blokk …")))
                    .desired_width(ui.available_width()),
            );
            crate::theme::note(ui, crate::i18n::tr(
                "Dra en blokk inn i et nettverk, eller velg og klikk for å plassere.",
            ));
        }
        ui.separator();
        egui::ScrollArea::vertical().id_salt("toolbox-scroll").show(ui, |ui| {
            if !self.state.inspector {
            egui::CollapsingHeader::new(crate::i18n::tr("Generelt")).default_open(true).show(ui, |ui| {
                if ui.add_enabled(editable && self.document.networks.len() < 128, egui::Button::new(crate::i18n::tr("+ Network"))).clicked() {
                    if let Ok(id) = self.document.add_network() { self.state.active = id; self.state.inspector = true; self.state.select_one(None); self.state.pending = None; }
                }
                for kind in [BlockKind::Input, BlockKind::Output, BlockKind::Execute] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Boolske operatorer")).default_open(true).show(ui, |ui| {
                for kind in [BlockKind::And, BlockKind::Or, BlockKind::Not, BlockKind::Xor, BlockKind::Nand, BlockKind::Nor] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Regneoperasjoner")).default_open(true).show(ui, |ui| {
                for kind in [BlockKind::Add, BlockKind::Sub, BlockKind::Mul, BlockKind::Div, BlockKind::Mod, BlockKind::Abs, BlockKind::Sqrt, BlockKind::Min, BlockKind::Max, BlockKind::Limit, BlockKind::Sel, BlockKind::Mux] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Sammenligninger")).default_open(true).show(ui, |ui| {
                for kind in [BlockKind::Eq, BlockKind::Ne, BlockKind::Lt, BlockKind::Le, BlockKind::Gt, BlockKind::Ge] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Konverteringer")).default_open(true).show(ui, |ui| {
                let response = ui.button(crate::i18n::tr("Konvertering …"));
                self.targets.insert("conversion-menu".into(), response.rect);
                if response.clicked() { self.conversion.open = true; }
            });
            egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(),ui.make_persistent_id("project-blocks-section"),true)
            .show_header(ui,|ui| {
                let title=ui.add_sized([0.,26.],egui::Label::new(crate::i18n::tr("Prosjektblokker")).wrap_mode(egui::TextWrapMode::Extend));
                self.targets.insert("project-blocks-header".into(),title.rect);
                let response=crate::icons::tool(ui,!self.project_blocks_busy,"refresh","Oppdater prosjektblokker");
                self.targets.insert("refresh-project-blocks".into(),response.rect);
                if response.clicked() {self.refresh_project_blocks=true;}
                if self.project_blocks_busy {ui.spinner();}
            }).body(|ui| {
                if !self.project_block_message.is_empty() { crate::theme::note(ui, &self.project_block_message); }
                for definition in self.project_blocks.clone().into_iter().filter(|definition| definition.type_name.to_lowercase().contains(&self.search.to_lowercase())) {
                    let enabled = editable && supported.iter().any(|id| id == "user_fb") && self.document.block_count() < 512;
                    let response = ui.add_enabled(enabled, egui::Button::new(&definition.type_name).sense(Sense::click_and_drag()));
                    self.targets.insert(format!("project-fb-{}", definition.object_name), response.rect);
                    if enabled {
                        response.dnd_set_drag_payload(PaletteDrag { scope, kind: BlockKind::UserFb, definition: Some(definition.clone()) });
                        if response.clicked() { self.state.tool = Some(BlockKind::UserFb); self.state.project_tool = Some(definition); }
                    }
                }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Funksjonsblokker")).default_open(true).show(ui, |ui| {
                for kind in [BlockKind::Sr, BlockKind::Rs, BlockKind::Rising, BlockKind::Falling] { self.palette_entry(ui, scope, editable, supported, kind); }
                for kind in [BlockKind::Ton, BlockKind::Tof, BlockKind::Tp, BlockKind::Ctu, BlockKind::Ctd, BlockKind::Ctud] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            egui::CollapsingHeader::new(crate::i18n::tr("Program flow")).default_open(true).show(ui, |ui| {
                for kind in [BlockKind::Jump, BlockKind::Return] { self.palette_entry(ui, scope, editable, supported, kind); }
            });
            return;
            }
            ui.separator();
            ui.strong(crate::i18n::tr("Nettverksegenskaper"));
            let mut delete_network = false;
            let can_delete = self.document.networks.len() > 1;
            if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == self.state.active) {
                crate::theme::note(ui, crate::i18n::format("Stabil ID: {}", &[&network.id.to_string()]));
                ui.add_enabled_ui(editable, |ui| {
                    ui.label(crate::i18n::tr("Navn"));
                    let name = ui.add(crate::theme::field(&mut network.name).desired_width(ui.available_width()));
                    self.targets.insert("network-name".into(), name.rect);
                    if self.state.focus_network_name { name.request_focus(); name.scroll_to_me(Some(egui::Align::Center)); self.state.focus_network_name = false; }
                    ui.label(crate::i18n::tr("Kommentar"));
                    ui.add(egui::TextEdit::multiline(&mut network.comment).desired_rows(2).desired_width(ui.available_width()));
                    ui.label(crate::i18n::tr("Label (where a jump goes)"));
                    let label = ui.add(crate::theme::field(&mut network.label).char_limit(64).desired_width(ui.available_width()));
                    self.targets.insert("network-label".into(), label.rect);
                    delete_network = ui.add_enabled(can_delete, egui::Button::new(crate::i18n::tr("Slett network"))).on_hover_text(crate::i18n::tr("Sletter network med alle blokker og koblinger. Minst ett network beholdes.")).clicked();
                });
            }
            if delete_network { self.remove_network(self.state.active); }
            ui.separator();
            ui.strong(crate::i18n::tr("Blokkegenskaper"));
            if let Some((network_id, block_id)) = self.state.selected {
                let mut remove = false;
                // Project FB blocks a port can take (a device block's Master): key, label, type.
                let labels: Vec<String> = self.document.networks.iter().map(|n| n.label.trim().to_owned()).filter(|l| !l.is_empty()).collect();
                let fb_blocks: Vec<(String, String, String, u64)> = self.document.networks.iter().filter(|n| n.enabled).flat_map(|n| n.graph.blocks.iter().filter_map(move |b| b.user_fb.as_ref().map(|d| (format!("@{}.{}", n.id, b.id), format!("{} · {} · {}", b.name, d.type_name, n.name), crate::user_fb::type_key(&d.type_name), b.id)))).collect();
                if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == network_id) {
                    let connected = network.graph.wires.iter().any(|wire| wire.from == block_id || wire.to == block_id);
                    let wired_inputs: Vec<usize> = network.graph.wires.iter().filter(|wire| wire.to == block_id).map(|wire| wire.pin).collect();
                    let pv_pin=network.graph.blocks.iter().find(|b|b.id==block_id).and_then(|b|b.counter_pv_pin());
                    let dynamic_pv = network.graph.wires.iter().any(|wire|wire.to==block_id&&Some(wire.pin)==pv_pin);
                    if let Some(block) = network.graph.blocks.iter_mut().find(|b| b.id == block_id) {
                        let dynamic_pt=block.timer_pt_pin().is_some_and(|pin|network.graph.wires.iter().any(|w|w.to==block_id&&w.pin==pin));
                        let enabled = editable && supported.iter().any(|s| s == block.kind.id());
                        ui.add_enabled_ui(enabled, |ui| {
                            ui.label(crate::i18n::tr("Navn"));
                            let response = ui.add(crate::theme::field(&mut block.name).id(scope.with("block-name")).desired_width(ui.available_width()));
                            self.targets.insert("block-name".into(), response.rect);
                            ui.label(crate::i18n::tr("Kommentar"));
                            let comment = ui.add(egui::TextEdit::multiline(&mut block.comment).desired_rows(2).char_limit(4096).desired_width(ui.available_width()));
                            self.targets.insert("block-comment".into(), comment.rect);
                            if self.state.focus_name { response.request_focus(); response.scroll_to_me(Some(egui::Align::Center)); self.state.focus_name = false; }
                            ui.horizontal(|ui| {
                                ui.label(crate::i18n::tr("X")); ui.add(egui::DragValue::new(&mut block.x).range(0. ..=4000.));
                                ui.label(crate::i18n::tr("Y")); ui.add(egui::DragValue::new(&mut block.y).range(0. ..=3000.));
                            });
                            if block.kind.takes_en_eno() {
                                let (en, eno) = (block.inputs(), block.outputs());
                                let response = ui.checkbox(&mut block.en_eno, "EN / ENO").on_hover_text(crate::i18n::tr("EN: the block runs only while EN is TRUE (an unwired EN is TRUE). ENO is TRUE when the block ran."));
                                self.targets.insert("en-eno".into(), response.rect);
                                if response.changed() && !block.en_eno {
                                    network.graph.wires.retain(|w| !(w.to == block_id && w.pin == en) && !(w.from == block_id && w.from_pin == eno));
                                }
                            }
                            if block.kind == BlockKind::Jump {
                                ui.label(crate::i18n::tr("Jump to the network labelled"));
                                ui.horizontal(|ui| {
                                    let field = ui.add(crate::theme::field(&mut block.target).char_limit(64).desired_width((ui.available_width() - 30.).max(60.)));
                                    self.targets.insert("jump-target".into(), field.rect);
                                    procerion_ui::menu::button(ui, "…", |ui| {
                                        for label in &labels { if ui.button(label).clicked() { block.target = label.clone(); procerion_ui::menu::close(ui); } }
                                        if labels.is_empty() { ui.label(crate::i18n::tr("No network has a label yet.")); }
                                    });
                                });
                            }
                            if block.kind == BlockKind::Return {
                                crate::theme::note(ui, crate::i18n::tr("Skips the rest of the program in this scan when the network conducts."));
                            }
                            if matches!(block.kind, BlockKind::Input | BlockKind::Output) {
                                ui.label(crate::i18n::tr("Signaltype"));
                                ui.add_enabled_ui(!connected, |ui| {
                                    let picker = egui::ComboBox::from_id_salt((scope, block.id, "signal-type")).selected_text(block.signal_type.name()).show_ui(ui, |ui| {
                                        for kind in [crate::fbd_types::SignalType::Bool, crate::fbd_types::SignalType::Int, crate::fbd_types::SignalType::Dint, crate::fbd_types::SignalType::Real, crate::fbd_types::SignalType::Time] {
                                            let choice = ui.selectable_value(&mut block.signal_type, kind, kind.name());
                                            self.targets.insert(format!("signal-type-{}", kind.name()), choice.rect);
                                            if choice.changed() { block.binding.clear(); }
                                        }
                                    });
                                    self.targets.insert("signal-type-picker".into(), picker.response.rect);
                                }).response.on_disabled_hover_text(crate::i18n::tr("Koble fra blokken før du endrer signaltype."));
                                ui.label(crate::i18n::tr("Variabel"));
                                egui::ComboBox::from_id_salt((scope, block.id, "binding")).selected_text(if block.binding.is_empty() { crate::i18n::tr("Internal signal") } else { &block.binding }).show_ui(ui, |ui| {
                                    ui.selectable_value(&mut block.binding, String::new(), crate::i18n::tr("Internal signal"));
                                    for name in &self.binding_variables {
                                        let kind = self.binding_types.get(name).map(String::as_str).unwrap_or("BOOL");
                                        if crate::fbd_types::SignalType::parse(kind) == block.binding_type() { ui.selectable_value(&mut block.binding, name.clone(), name); }
                                    }
                                });
                            }
                            // A project FB's ports without an FBD wire type (arrays) and its
                            // VAR_IN_OUT are bound to declared variables of the same type.
                            // An FB that drives an I/O module through Inputs/Outputs takes the
                            // module itself; the build declares its areas.
                            if let Some((definition, bytes)) = block.user_fb.clone().and_then(|definition| definition.module_bytes().map(|bytes| (definition, bytes))) {
                                ui.separator();
                                ui.label(crate::i18n::tr("Module"));
                                crate::theme::note(ui, crate::i18n::tr("The I/O module this block drives through Inputs/Outputs: S<slot> on the local K-bus, R<coupler>_S<slot> on a coupler. Studio takes the addresses from the device view."));
                                let ports = crate::module_ports::active();
                                let current = block.module.trim().to_owned();
                                let mut chosen = current.clone();
                                let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                                ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    procerion_ui::menu::button(ui, "…", |ui| {
                                        let suitable: Vec<_> = ports.iter().filter(|port| crate::module_ports::suits(port, &definition.type_name, bytes)).collect();
                                        if suitable.is_empty() {
                                            ui.weak(crate::i18n::tr("The selected device has no suitable module. Add it in the device view."));
                                        }
                                        for port in suitable {
                                            if ui.button(port.label()).clicked() { chosen = port.name.clone(); procerion_ui::menu::close(ui); }
                                        }
                                        if !current.is_empty() && ui.button(crate::i18n::tr("None")).clicked() { chosen.clear(); procerion_ui::menu::close(ui); }
                                    }).response.on_hover_text(crate::i18n::tr("Choose a module of the selected device."));
                                    let edit = ui.add(crate::theme::field(&mut chosen).hint_text(crate::theme::hint(crate::i18n::tr("None"))).char_limit(32).desired_width(ui.available_width()));
                                    self.targets.insert("block-module".into(), edit.rect);
                                });
                                if chosen.trim() != current {
                                    block.module = chosen.trim().to_owned();
                                    // The module replaces variable bindings of Inputs/Outputs.
                                    if !block.module.is_empty() {
                                        block.port_bindings.retain(|port, _| !crate::user_fb::Definition::MODULE_PORTS.iter().any(|name| name.eq_ignore_ascii_case(port)));
                                    }
                                }
                                match crate::fbd_compile::module_port(block, &ports) {
                                    Err(error) => { ui.colored_label(crate::theme::warning(), error); }
                                    Ok(Some(port)) => {
                                        ui.weak(format!("{} · {} · {}/{}", port.model, crate::i18n::tr("In/Out"), port.input, port.output));
                                        if let Some(mapped) = &port.mapped {
                                            ui.colored_label(crate::theme::warning(), crate::i18n::format("{} is also mapped in Main as '{}'. Remove that mapping in the device view, or the module gets two masters.", &[&port.name, mapped]));
                                        }
                                    }
                                    Ok(None) => {}
                                }
                            }
                            if let Some(definition) = block.user_fb.clone().filter(|definition| !definition.bound.is_empty()) {
                                let module = !block.module.trim().is_empty();
                                ui.separator();
                                ui.label(crate::i18n::tr("Variable-bound ports"));
                                crate::theme::note(ui, crate::i18n::tr("Arrays and VAR_IN_OUT have no wire in FBD. Bind each to a declared variable of the same type, for example VAR_EXTERNAL Damper_In : ARRAY[0..7] OF BYTE; END_VAR."));
                                for port in definition.bound.iter().filter(|port| !(module && crate::user_fb::Definition::MODULE_PORTS.iter().any(|name| name.eq_ignore_ascii_case(&port.name)))) {
                                    let current = block.port_bindings.get(&port.name).cloned().unwrap_or_default();
                                    let mut chosen = current.clone();
                                    ui.label(format!("{} · {} · {}", port.name, port.direction.keyword(), crate::user_fb::type_text(&port.datatype)));
                                    let none = if port.direction == crate::user_fb::Direction::InOut { crate::i18n::tr("Not bound (required)") } else { crate::i18n::tr("Not bound") };
                                    let text = if chosen.is_empty() { none.to_owned() } else { fb_blocks.iter().find(|(key, ..)| *key == chosen).map_or_else(|| chosen.clone(), |(_, label, ..)| label.clone()) };
                                    let picker = egui::ComboBox::from_id_salt((scope, block.id, "port-binding", port.name.as_str())).selected_text(text).show_ui(ui, |ui| {
                                        ui.selectable_value(&mut chosen, String::new(), none);
                                        for (name, kind) in &self.binding_types {
                                            if crate::user_fb::type_key(kind) == port.datatype { ui.selectable_value(&mut chosen, name.clone(), name); }
                                        }
                                        for (key, label, kind, id) in &fb_blocks {
                                            if *kind == port.datatype && *id != block.id && port.direction != crate::user_fb::Direction::Output { ui.selectable_value(&mut chosen, key.clone(), label); }
                                        }
                                    });
                                    self.targets.insert(format!("port-binding-{}", port.name), picker.response.rect);
                                    if chosen != current {
                                        if chosen.is_empty() { block.port_bindings.remove(&port.name); } else { block.port_bindings.insert(port.name.clone(), chosen); }
                                    }
                                }
                            }
                            // Constants and variables written straight on the pins, as in CODESYS.
                            if block.has_pin_values() && block.inputs() + block.outputs() > 0 {
                                ui.separator();
                                ui.label(crate::i18n::tr("Values on pins"));
                                crate::theme::note(ui, crate::i18n::tr("An input without a wire takes a constant (TRUE, 5, 2.5, T#3s) or a declared variable. An output can be copied to a declared variable. Double-click a pin on the canvas to jump here."));
                                for (output, count) in [(false, block.inputs()), (true, block.outputs())] {
                                    for pin in 0..count {
                                        let (name, kind) = if output { (block.output_name_at(pin), block.output_type_at(pin)) } else { (block.input_name(pin), block.input_type(pin)) };
                                        let Some(kind) = kind else { continue };
                                        let wired = !output && wired_inputs.contains(&pin);
                                        let current = if output { block.output_value(pin) } else { block.input_value(pin) }.unwrap_or_default().to_owned();
                                        let mut text = current.clone();
                                        ui.label(format!("{} {name} · {}", if output { "→" } else { "←" }, kind.name()));
                                        let row = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
                                        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            let hint = if wired { crate::i18n::tr("Connected with a wire") } else if output { crate::i18n::tr("Variable") } else { crate::i18n::tr("Constant or variable") };
                                            ui.add_enabled_ui(!wired, |ui| {
                                                procerion_ui::menu::button(ui, "…", |ui| {
                                                    let mut any = false;
                                                    for (variable, declared) in &self.binding_types {
                                                        if crate::fbd_types::SignalType::parse(declared) == Some(kind) {
                                                            any = true;
                                                            if ui.button(variable).clicked() { text = variable.clone(); procerion_ui::menu::close(ui); }
                                                        }
                                                    }
                                                    if !any { ui.weak(crate::i18n::format("No declared {} variables.", &[kind.name()])); }
                                                }).response.on_hover_text(crate::i18n::tr("Choose a declared variable of the pin's type."));
                                            });
                                            let edit = ui.add_enabled(!wired, crate::theme::field(&mut text).id(scope.with(("pin-value", block.id, output, pin))).hint_text(crate::theme::hint(hint)).char_limit(crate::pin_values::MAX_LENGTH).desired_width(ui.available_width()));
                                            self.targets.insert(format!("pin-value-{}-{pin}", if output { "out" } else { "in" }), edit.rect);
                                            if self.state.focus_pin == Some((output, pin)) { edit.request_focus(); edit.scroll_to_me(Some(egui::Align::Center)); self.state.focus_pin = None; }
                                        });
                                        if text != current { block.set_pin_value(output, pin, &text); }
                                        if !text.trim().is_empty() && !wired {
                                            let checked = if output { crate::pin_values::output(kind, &text, &self.binding_types) } else { crate::pin_values::input(kind, &text, &self.binding_types) };
                                            if let Err(error) = checked { ui.colored_label(crate::theme::warning(), error); }
                                        }
                                    }
                                }
                                let stale = block.stale_pin_values();
                                if !stale.is_empty() {
                                    ui.colored_label(crate::theme::warning(), crate::i18n::format("Values on removed pins: {}", &[&stale.join(", ")]));
                                    if ui.button(crate::i18n::tr("Remove them")).clicked() {
                                        for port in stale { block.input_values.remove(&port); block.output_values.remove(&port); }
                                    }
                                }
                            }
                            if block.kind.numeric_operation() || matches!(block.kind,BlockKind::Sel | BlockKind::Mux) {
                                ui.label(crate::i18n::tr("Signaltype"));
                                ui.add_enabled_ui(!connected,|ui| {
                                    let picker=egui::ComboBox::from_id_salt((scope,block.id,"numeric-signal-type")).selected_text(block.signal_type.name()).show_ui(ui,|ui| {
                                        for &kind in block.kind.numeric_types() {
                                            let response=ui.selectable_value(&mut block.signal_type,kind,kind.name());self.targets.insert(format!("signal-type-{}",kind.name()),response.rect);
                                        }
                                    });self.targets.insert("signal-type-picker".into(),picker.response.rect);
                                }).response.on_disabled_hover_text(crate::i18n::tr("Koble fra blokken før du endrer signaltype."));
                                if block.kind==BlockKind::Div {
                                    ui.weak(match block.signal_type {
                                        crate::fbd_types::SignalType::Real => crate::i18n::tr("Division by zero returns 0.0."),
                                        crate::fbd_types::SignalType::Dint => "Integer division truncates toward zero. Zero divisor or -2147483648 / -1 returns 0.",
                                        _ => "Integer division truncates toward zero. Zero divisor or -32768 / -1 returns 0.",
                                    });
                                }
                            }
                            if block.signal_type == crate::fbd_types::SignalType::Dint && matches!(block.kind, BlockKind::Add | BlockKind::Sub) {
                                ui.weak(crate::i18n::tr("Calculated with a 64-bit intermediate. Results outside -2147483648 to 2147483647 return 0."));
                            }
                            if block.signal_type == crate::fbd_types::SignalType::Dint && block.kind == BlockKind::Mul {
                                ui.weak(crate::i18n::tr("Inputs are multiplied from IN1 onward using 64-bit intermediates. If any intermediate or final result exceeds DINT range, the output is 0."));
                            }
                            if matches!(block.kind, BlockKind::Min | BlockKind::Max) {
                                ui.weak(crate::i18n::tr("Selects the lowest / highest input. Inputs are compared from IN1 onward; equal values retain the earlier input."));
                                if block.signal_type == crate::fbd_types::SignalType::Real {
                                    ui.weak(crate::i18n::tr("REAL: NaN on IN1 is retained; NaN on later inputs is ignored. Infinity participates in comparisons."));
                                }
                            }
                            if block.kind == BlockKind::Limit {
                                ui.weak(crate::i18n::tr("MN: lower bound. IN: value. MX: upper bound. OUT is constrained to MN…MX; reversed bounds return 0."));
                                if block.signal_type == crate::fbd_types::SignalType::Real {
                                    ui.weak(crate::i18n::tr("REAL: NaN bounds return 0. NaN on IN is retained; infinities participate in comparisons."));
                                }
                            }
                            if block.kind == BlockKind::Sel {
                                ui.weak(crate::i18n::tr("G is BOOL. FALSE selects IN0; TRUE selects IN1. Both data inputs and OUT use the selected signal type."));
                            }
                            if block.kind == BlockKind::Mux {
                                ui.weak(crate::i18n::tr("K is INT and selects IN0…IN15 (zero-based). Negative or out-of-range K returns 0 / FALSE. Local numeric preview is unavailable."));
                            }
                            if block.kind == BlockKind::Mod {
                                ui.weak(crate::i18n::tr("Integer remainder IN1 MOD IN2. A zero divisor or signed minimum MOD -1 returns 0."));
                            }
                            if block.kind == BlockKind::Abs {
                                ui.weak(crate::i18n::tr("Absolute value of IN. INT -32768 and DINT -2147483648 return 0 because their positive magnitude does not fit the same type."));
                            }
                            if block.kind == BlockKind::Sqrt {
                                ui.weak(crate::i18n::tr("Square root of REAL IN. Negative values return 0.0 before SQRT is evaluated. Convert integer inputs explicitly."));
                            }
                            let help_word = block.kind.label();
                            if procerion_help::find(help_word, crate::i18n::code()).is_some() {
                                let button = ui.button(crate::i18n::format("Hjelp for {}", &[help_word]));
                                if crate::help_view::hover(button, help_word).clicked() {
                                    crate::help_view::request(ui.ctx(), help_word);
                                }
                            }
                            if !block.kind.replacement_options().is_empty() {
                                ui.label(crate::i18n::tr("Blokktype"));
                                let picker = egui::ComboBox::from_id_salt((scope,block.id,"kind"))
                                    .selected_text(block.label()).show_ui(ui, |ui| {
                                        for &kind in block.kind.replacement_options() {
                                            let choice = ui.add_enabled(supported.iter().any(|s| s == kind.id()) && (!dynamic_pt || supported.iter().any(|s|s==&format!("{}_dynamic_pt",kind.id()))) && (!kind.numeric_operation() || kind.numeric_types().contains(&block.signal_type)), egui::Button::new(kind.label()).selected(block.kind == kind));
                                            self.targets.insert(format!("block-kind-{}",kind.id()),choice.rect);
                                            if choice.clicked() { block.kind = kind; procerion_ui::menu::close(ui); }
                                        }
                                    });
                                self.targets.insert("block-kind-picker".into(),picker.response.rect);
                                crate::theme::note(ui, crate::i18n::tr("Porter som fjernes mister koblingen. Angre diagram gjenoppretter dem."));
                            }
                            if block.kind.variable_inputs() {
                                ui.label(if block.kind == BlockKind::Mux {crate::i18n::tr("Data inputs (excluding K)")}else{crate::i18n::tr("Antall innganger")});
                                ui.add(egui::DragValue::new(&mut block.input_count).range(2..=16));
                                crate::theme::note(ui, crate::i18n::tr("Færre innganger fjerner koblingene til portene som tas bort. Angre diagram gjenoppretter dem."));
                            }
                            if block.kind == BlockKind::Input && block.binding.is_empty() {
                                if block.signal_type.is_bool() { ui.checkbox(&mut block.value, crate::i18n::tr("BOOL-verdi")); }
                                else if block.signal_type==crate::fbd_types::SignalType::Int { ui.label("INT"); ui.add(egui::DragValue::new(&mut block.int_value).range(i16::MIN..=i16::MAX)); }
                                else {
                                    ui.label(crate::i18n::format("{} constant", &[(block.signal_type.name())]));
                                    let response=ui.add(crate::theme::field(&mut block.numeric_value).hint_text(crate::theme::hint("0")).char_limit(128).id(scope.with((block.id,"numeric-constant"))));
                                    self.targets.insert("numeric-constant".into(),response.rect);
                                    if let Err(error)=block.constant_literal() {response.on_hover_text(error);}
                                    ui.weak(if block.signal_type==crate::fbd_types::SignalType::Real {crate::i18n::tr("Decimal point: .  Example: 12.5 or 1e-3")}else if block.signal_type==crate::fbd_types::SignalType::Time {"Whole milliseconds: 0 to 86400000"}else{"Whole number: -2147483648 to 2147483647"});
                                }
                            }
                            if block.kind == BlockKind::Execute {
                                ui.label(crate::i18n::tr("ST-kode · kjøres når EN er TRUE"));
                                crate::theme::note(ui, crate::i18n::tr("Bruk variabler fra deklarasjonsfeltet. Tilordninger, kall og IF støttes."));
                                let expand = ui.button(crate::i18n::tr("Åpne større kodevisning …"));
                                self.targets.insert("execute-expand".into(), expand.rect);
                                if expand.clicked() { self.execute_expanded = Some((network_id, block_id)); }
                                if self.execute_expanded != Some((network_id, block_id)) {
                                    execute_code_field(ui, scope.with(("execute-code", network_id, block_id)), network_id, block_id, block, enabled, 8, &mut self.execute_reveal, &mut self.execute_highlight, &mut self.targets);
                                }

                            }
                            if matches!(block.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp) { ui.label(crate::i18n::tr("PT · millisekunder")); ui.add_enabled(!dynamic_pt,egui::DragValue::new(&mut block.delay_ms).range(0..=86_400_000)); if dynamic_pt {crate::theme::note(ui, crate::i18n::tr("Connected PT uses the runtime timer unchanged, including zero/negative PT and changes while running. Disconnect PT to restore the saved fixed value."));} }
                            if block.counter_pv_pin().is_some() { ui.label(crate::i18n::tr("PV · tellergrense")); ui.add_enabled(!dynamic_pv,egui::DragValue::new(&mut block.preset).range(0..=32767)); crate::theme::note(ui, crate::i18n::tr("Optional PV is INT; disconnect it to use the fixed preset.")); crate::theme::note(ui, crate::i18n::tr("CU/CD and R/LD are BOOL. PV is an optional INT input.")); }
                            let response = ui.button(crate::i18n::tr("Slett blokk"));
                            self.targets.insert("delete-block".into(), response.rect);
                            remove = response.clicked();
                        });
                        if !block.binding.is_empty() {
                            let references = ui.button(crate::i18n::tr("Finn referanser til variabel"));
                            self.targets.insert("block-find-references".into(), references.rect);
                            if references.clicked() {
                                self.reference_variable = block.binding.clone();
                                self.references_open = true;
                            }
                        }
                        let max_inputs = block.inputs();
                        network.graph.wires.retain(|w| w.to != block_id || w.pin < max_inputs);
                    }
                    if remove { network.graph.remove(block_id); self.state.select_one(None); if self.state.pending == Some((network_id, block_id)) { self.state.pending = None; } }
                }
                if let Some(network) = self.document.networks.iter().find(|network|network.id==network_id) {
                    if let Some(old) = network.graph.blocks.iter().find(|block|block.id==block_id&&block.kind==BlockKind::UserFb).and_then(|block|block.user_fb.as_ref()) {
                        ui.separator();
                        ui.strong(crate::i18n::tr("Project FB interface"));
                        if let Some(latest) = self.project_blocks.iter().find(|definition|definition.object_name.eq_ignore_ascii_case(&old.object_name)) {
                            if latest != old {
                                ui.colored_label(theme::accent(),crate::i18n::tr("The analyzed ST interface has changed."));
                                let response=ui.add_enabled(editable&&supported.iter().any(|id|id=="user_fb"),egui::Button::new(crate::i18n::tr("Update interface…")));
                                self.targets.insert("update-project-interface".into(),response.rect);
                                if response.clicked() {
                                    match crate::fb_interface::plan(network,block_id,latest) { Ok(plan)=>self.interface_update=Some(plan),Err(error)=>self.state.message=error }
                                }
                            } else { ui.weak(crate::i18n::tr("Interface is up to date.")); }
                        } else { ui.weak(crate::i18n::tr("Refresh project blocks to check this interface.")); }
                    }
                }
                self.connection_list(ui, network_id, block_id, editable, supported);
            } else { crate::theme::note(ui, crate::i18n::tr("Velg en blokk for å endre navn, posisjon eller slette den.")); }
            ui.separator();
            crate::theme::note(ui, crate::i18n::tr("Dra blokker i toppfeltet. Høyreklikk for navn/sletting. Dra ≡ i network-overskriften for å endre rekkefølgen."));
        });
    }
    fn interface_update_ui(
        &mut self,
        ctx: &egui::Context,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        let Some(plan) = self.interface_update.take() else {
            return;
        };
        let current = self
            .document
            .networks
            .iter()
            .any(|network| network == &plan.before)
            && self.project_blocks.contains(&plan.definition);
        let mut apply = false;
        let mut cancel = false;
        let response=egui::Modal::new(scope.with("project-interface-update")).show(ctx,|ui| {
            ui.set_width(520_f32.min((ctx.content_rect().width()-60.).max(200.)));
            ui.heading(crate::i18n::tr("Update project FB interface"));
            ui.label(crate::i18n::format("{} · {} inputs · {} outputs", &[&plan.definition.type_name.to_string(), &(plan.definition.inputs.len()).to_string(), &(plan.definition.outputs().count()).to_string()]));
            egui::CollapsingHeader::new(crate::i18n::tr("New interface ports")).show(ui,|ui| {
                egui::ScrollArea::vertical().max_height(160.).show(ui,|ui| {
                    for port in &plan.definition.inputs {ui.monospace(format!("IN   {} : {}",port.name,port.kind.name()));}
                    for port in plan.definition.outputs() {ui.monospace(format!("OUT  {} : {}",port.name,port.kind.name()));}
                });
            });
            ui.label(crate::i18n::format("{} connections retained by port name and exact type", &[&plan.kept.to_string()]));
            if plan.removed.is_empty() {ui.weak(crate::i18n::tr("No connections will be removed."));}
            else {
                ui.colored_label(theme::accent(),crate::i18n::format("{} connections will be removed:", &[&(plan.removed.len()).to_string()]));
                egui::ScrollArea::vertical().max_height(160.).show(ui,|ui| {for description in &plan.removed {ui.label(description);}});
            }
            if !plan.values.is_empty() {
                ui.label(crate::i18n::tr("Values on pins:"));
                egui::ScrollArea::vertical().id_salt("interface-update-values").max_height(120.).show(ui,|ui| {for note in &plan.values {ui.label(note);}});
            }
            ui.weak(crate::i18n::tr("Added or disconnected inputs must be wired before building. Undo restores the old interface and connections."));
            if !current {ui.colored_label(theme::accent(),crate::i18n::tr("The diagram or analyzed interface changed. Cancel and review a new preview."));}
            crate::page::dialog_buttons(ui, |ui| {
                let button=crate::page::primary(ui, current&&editable&&supported.iter().any(|id|id=="user_fb"), crate::i18n::tr("Apply interface update"));
                self.targets.insert("apply-project-interface".into(),button.rect);apply=button.clicked();
                let button=ui.button(crate::i18n::tr("Cancel"));self.targets.insert("cancel-project-interface".into(),button.rect);cancel=button.clicked();
            });
        });
        if apply {
            if let Some(network) = self
                .document
                .networks
                .iter_mut()
                .find(|network| network.id == plan.before.id)
            {
                *network = plan.after;
            }
            self.state.pending = None;
            self.state.wire_drag = false;
            self.state.select_one(Some((plan.before.id, plan.block)));
            self.state.reveal = self.state.selected;
            self.state.focus_canvas = true;
        } else if !cancel && !response.should_close() {
            self.interface_update = Some(plan);
        }
    }
    /// Asks before a wire gives a bound IN/OUT block another type and resets its variable.
    fn retype_ui(&mut self, ctx: &egui::Context, scope: egui::Id, editable: bool) {
        let Some(retype) = self.state.retype.take() else {
            return;
        };
        let (mut apply, mut cancel) = (false, false);
        let response = egui::Modal::new(scope.with("retype-block")).show(ctx, |ui| {
            ui.set_width(460_f32.min((ctx.content_rect().width() - 60.).max(200.)));
            ui.heading(crate::i18n::format("Make {} a {} block?", &[&retype.name, retype.kind.name()]));
            ui.label(crate::i18n::format(
                "The pin it is connected to is {}. The block takes that type, and its variable {} is removed.",
                &[retype.kind.name(), &retype.binding],
            ));
            crate::page::dialog_buttons(ui, |ui| {
                let button = crate::page::primary(ui, editable, crate::i18n::tr("Connect and remove the variable"));
                self.targets.insert("retype-apply".into(), button.rect);
                apply = button.clicked();
                let button = ui.button(crate::i18n::tr("Cancel"));
                self.targets.insert("retype-cancel".into(), button.rect);
                cancel = button.clicked();
            });
        });
        if apply {
            if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == retype.network) {
                let mut candidate = network.graph.clone();
                candidate.retype(retype.block, retype.kind);
                match candidate.connect(retype.wire) {
                    Ok(()) => {
                        network.graph = candidate;
                        self.state.pending = None;
                        self.state.message.clear();
                    }
                    Err(error) => self.state.message = error,
                }
            }
        } else if !cancel && !response.should_close() {
            self.state.retype = Some(retype);
        }
    }
    fn interface_update_all_ui(
        &mut self,
        ctx: &egui::Context,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        let Some(plan) = self.interface_update_all.take() else {
            return;
        };
        let current = self.document.networks == plan.before;
        let mut apply = false;
        let mut cancel = false;
        let response = egui::Modal::new(scope.with("project-interface-update-all")).show(ctx, |ui| {
            ui.set_width(560_f32.min((ctx.content_rect().width() - 60.).max(200.)));
            ui.heading(crate::i18n::tr("Update all project FB blocks"));
            ui.label(crate::i18n::format("{} blocks get the current interface of their FB:", &[&plan.blocks.len().to_string()]));
            egui::ScrollArea::vertical().id_salt("update-all-blocks").max_height(120.).show(ui, |ui| {
                for block in &plan.blocks { ui.label(block); }
            });
            ui.label(crate::i18n::format("{} connections retained by port name and exact type", &[&plan.kept.to_string()]));
            if plan.removed.is_empty() { ui.weak(crate::i18n::tr("No connections will be removed.")); } else {
                ui.colored_label(theme::accent(), crate::i18n::format("{} connections will be removed:", &[&plan.removed.len().to_string()]));
                egui::ScrollArea::vertical().id_salt("update-all-removed").max_height(140.).show(ui, |ui| { for description in &plan.removed { ui.label(description); } });
            }
            if !plan.values.is_empty() {
                ui.label(crate::i18n::tr("Values on pins:"));
                egui::ScrollArea::vertical().id_salt("update-all-values").max_height(140.).show(ui, |ui| { for note in &plan.values { ui.label(note); } });
            }
            ui.weak(crate::i18n::tr("Added or disconnected inputs must be wired before building. Undo restores the old interface and connections."));
            if !current { ui.colored_label(theme::accent(), crate::i18n::tr("The diagram or analyzed interface changed. Cancel and review a new preview.")); }
            crate::page::dialog_buttons(ui, |ui| {
                let button = crate::page::primary(ui, current && editable && supported.iter().any(|id| id == "user_fb"), crate::i18n::tr("Apply interface update"));
                self.targets.insert("apply-all-project-interfaces".into(), button.rect);
                apply = button.clicked();
                cancel = ui.button(crate::i18n::tr("Cancel")).clicked();
            });
        });
        if apply {
            self.document.networks = plan.after;
            self.state.pending = None;
            self.state.wire_drag = false;
            self.state.message = crate::i18n::format("{} project FB blocks updated.", &[&plan.blocks.len().to_string()]);
        } else if !cancel && !response.should_close() {
            self.interface_update_all = Some(plan);
        }
    }
    fn connection_list(
        &mut self,
        ui: &mut egui::Ui,
        network_id: u64,
        block_id: u64,
        editable: bool,
        supported: &[String],
    ) {
        let Some(network) = self.document.networks.iter().find(|n| n.id == network_id) else {
            return;
        };
        ui.separator();
        ui.strong(crate::i18n::tr("Blokkoblinger"));
        if let Some(block) = network.graph.blocks.iter().find(|b| b.id == block_id) {
            let missing: Vec<_> = (0..block.inputs())
                .filter(|pin| {
                    !network
                        .graph
                        .wires
                        .iter()
                        .any(|w| w.to == block_id && w.pin == *pin)
                })
                .collect();
            if !missing.is_empty() {
                ui.colored_label(crate::theme::warning(), crate::i18n::tr("Ukoblede innganger"));
                ui.horizontal_wrapped(|ui| {
                    for pin in missing {
                        let name = block.input_name(pin);
                        let response = ui.label(
                            egui::RichText::new(name)
                                .monospace()
                                .color(crate::theme::warning()),
                        );
                        self.targets.insert(
                            format!("missing-input-{network_id}-{block_id}-{pin}"),
                            response.rect,
                        );
                    }
                });
            } else if block.inputs() > 0 {
                ui.weak(crate::i18n::tr("Alle innganger er koblet"));
            }
        }
        let mut chosen = None;
        let mut remove = None;
        let mut invert = None;
        let mut count = 0;
        for wire in network
            .graph
            .wires
            .iter()
            .filter(|w| w.from == block_id || w.to == block_id)
        {
            let Some(from) = network.graph.blocks.iter().find(|b| b.id == wire.from) else {
                continue;
            };
            let Some(to) = network.graph.blocks.iter().find(|b| b.id == wire.to) else {
                continue;
            };
            let pin = to.input_name(wire.pin);
            let peer = if wire.to == block_id { from.id } else { to.id };
            let label = format!(
                "{}.{} -> {}.{}{}{}",
                from.name,
                from.output_name_at(wire.from_pin),
                to.name,
                pin,
                if wire.feedback { " [1 scan]" } else { "" },
                if wire.inverted { " [NOT]" } else { "" }
            );
            let response = ui
                .link(label)
                .on_hover_text(crate::i18n::tr("Vis tilkoblet blokk"));
            self.targets
                .insert(format!("connection-peer-{count}"), response.rect);
            if response.clicked() {
                chosen = Some(peer);
            }
            procerion_ui::menu::context(&response, |ui| {
                let allowed = editable
                    && supported.iter().any(|kind| kind == from.kind.id())
                    && supported.iter().any(|kind| kind == to.kind.id());
                let mut feedback = wire.feedback;
                let feedback_response = ui.add_enabled(
                    allowed,
                    egui::Checkbox::new(
                        &mut feedback,
                        crate::i18n::tr("Bruk verdi fra forrige syklus"),
                    ),
                );
                self.targets.insert(
                    format!("connection-feedback-{count}"),
                    feedback_response.rect,
                );
                if feedback_response.changed() {
                    let mut changed = wire.clone();
                    changed.feedback = feedback;
                    invert = Some(changed);
                    procerion_ui::menu::close(ui);
                }
                let mut inverted = wire.inverted;
                let response = ui.add_enabled(
                    allowed,
                    egui::Checkbox::new(&mut inverted, crate::i18n::tr("Inverter inngang")),
                );
                self.targets
                    .insert(format!("connection-invert-{count}"), response.rect);
                if response.changed() {
                    let mut changed = wire.clone();
                    changed.inverted = inverted;
                    invert = Some(changed);
                    procerion_ui::menu::close(ui);
                }
                let delete =
                    ui.add_enabled(allowed, egui::Button::new(crate::i18n::tr("Slett kobling")));
                self.targets
                    .insert(format!("connection-delete-{count}"), delete.rect);
                if delete.clicked() {
                    remove = Some((wire.to, wire.pin));
                    procerion_ui::menu::close(ui);
                }
            });
            count += 1;
        }
        if count == 0 {
            ui.weak(crate::i18n::tr("Ingen koblinger"));
        }
        if let Some(changed) = invert {
            if let Some(network) = self
                .document
                .networks
                .iter_mut()
                .find(|n| n.id == network_id)
            {
                let mut candidate = network.graph.clone();
                if let Some(wire) = candidate
                    .wires
                    .iter_mut()
                    .find(|w| w.to == changed.to && w.pin == changed.pin)
                {
                    *wire = changed;
                    match candidate.validate() {
                        Ok(()) => network.graph = candidate,
                        Err(error) => self.state.message = error,
                    }
                }
            }
        }
        if let Some((to, pin)) = remove {
            if let Some(network) = self
                .document
                .networks
                .iter_mut()
                .find(|n| n.id == network_id)
            {
                network
                    .graph
                    .wires
                    .retain(|wire| wire.to != to || wire.pin != pin);
            }
            self.state.pending = None;
            self.state.wire_drag = false;
        }
        if let Some(peer) = chosen {
            self.state.active = network_id;
            self.state.select_one(Some((network_id, peer)));
            self.state.reveal = Some((network_id, peer));
            self.state.pending = None;
            self.state.wire_drag = false;
        }
    }
    fn palette_entry(
        &mut self,
        ui: &mut egui::Ui,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
        kind: BlockKind,
    ) {
        let label = if kind == BlockKind::Output {
            crate::i18n::tr("Assignment / Output")
        } else if kind == BlockKind::Jump {
            crate::i18n::tr("Jump")
        } else if kind == BlockKind::Return {
            crate::i18n::tr("Return")
        } else if kind == BlockKind::BoolToInt {
            "TO_INT (BOOL)"
        } else if kind == BlockKind::IntToBool {
            "TO_BOOL (INT)"
        } else if kind == BlockKind::IntToReal {
            "TO_REAL (INT)"
        } else if kind == BlockKind::RealToInt {
            "TO_INT (REAL)"
        } else if kind == BlockKind::IntToDint {
            "TO_DINT (INT)"
        } else if kind == BlockKind::DintToReal {
            "TO_REAL (DINT)"
        } else if kind == BlockKind::RealToDint {
            "TO_DINT (REAL)"
        } else if kind == BlockKind::DintToInt {
            "TO_INT (DINT)"
        } else {
            kind.label()
        };
        if !label.to_lowercase().contains(&self.search.to_lowercase()) {
            return;
        }
        let enabled = editable
            && supported.iter().any(|s| s == kind.id())
            && self.document.block_count() < 512;
        let response = ui
            .add_enabled(
                enabled,
                egui::Button::new("")
                    .selected(self.state.tool == Some(kind))
                    .min_size(Vec2::new(ui.available_width().clamp(150., 260.), 25.))
                    .sense(Sense::click_and_drag()),
            )
            .on_hover_text(if enabled {
                crate::i18n::tr("Dra til network, eller klikk og plasser")
            } else {
                crate::i18n::tr("Ikke støttet av målprofilen, skrivebeskyttet eller blokkgrensen er nådd")
            });
        let response = crate::help_view::hover(response, kind.label());
        self.targets
            .insert(format!("palette-{}", kind.id()), response.rect);
        crate::block_symbols::paint(
            ui.painter(),
            Rect::from_center_size(
                egui::pos2(response.rect.left() + 21., response.rect.center().y),
                Vec2::new(28., 16.),
            ),
            kind,
            if enabled {
                crate::theme::wire()
            } else {
                Color32::GRAY
            },
        );
        ui.painter().text(
            egui::pos2(response.rect.left() + 44., response.rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(12.),
            if enabled {
                ui.visuals().text_color()
            } else {
                Color32::GRAY
            },
        );
        if enabled {
            response.dnd_set_drag_payload(PaletteDrag {
                scope,
                kind,
                definition: None,
            });
            if response.clicked() {
                self.state.tool = Some(kind);
                self.state.project_tool = None;
                self.state.pending = None;
                if matches!(
                    kind,
                    BlockKind::BoolToInt
                        | BlockKind::IntToBool
                        | BlockKind::IntToReal
                        | BlockKind::RealToInt
                        | BlockKind::IntToDint
                        | BlockKind::DintToInt
                        | BlockKind::DintToReal
                        | BlockKind::RealToDint
                ) {
                    procerion_ui::menu::close(ui);
                }
            }
        }
    }
    fn remove_network(&mut self, id: u64) {
        if self.document.remove_network(id) {
            self.state.active = self.document.networks[0].id;
            self.state.select_one(None);
            self.state.pending = None;
        }
    }
    fn networks(
        &mut self,
        ui: &mut egui::Ui,
        scope: egui::Id,
        editable: bool,
        supported: &[String],
    ) {
        if self.state.group.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                crate::theme::note(ui, crate::i18n::format("{} blocks selected · drag a header or use arrow keys. Properties apply to the active block.", &[&(self.state.group.len()).to_string()]));
                let supported_selection = self.document.networks.iter()
                    .filter(|n| Some(n.id) == self.state.selected.map(|(network, _)| network))
                    .flat_map(|n| n.graph.blocks.iter())
                    .filter(|b| self.state.contains(self.state.active, b.id))
                    .all(|b| supported.iter().any(|kind| kind == b.kind.id()));
                let response = ui.add_enabled(editable && supported_selection,
                    egui::Button::new(crate::i18n::tr("Duplicate selection")))
                    .on_hover_text(crate::i18n::tr("Ctrl/Cmd+D. Preserves internal wires and leaves the clipboard unchanged."));
                self.targets.insert("duplicate-selection".into(), response.rect);
                if response.clicked() { self.state.duplicate_request = self.state.selected; }
                ui.add_enabled_ui(editable, |ui| {
                    let menu = procerion_ui::menu::button(ui, crate::i18n::tr("Arrange"), |ui| {
                        for action in crate::fbd_arrange::Action::ALL {
                            let response = ui.add_enabled(self.state.group.len() >= action.minimum(), egui::Button::new(action.label()));
                            self.targets.insert(format!("arrange-{}", action.id()), response.rect);
                            if response.clicked() {
                                if let Some((owner, _)) = self.state.selected {
                                    if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == owner) {
                                        let ids = network.graph.blocks.iter().filter(|b| self.state.contains(owner, b.id)).map(|b| b.id).collect();
                                        self.state.message = crate::fbd_arrange::apply(network, &ids, action).err().unwrap_or_default();
                                    }
                                }
                                ui.memory_mut(|memory| memory.request_focus(scope.with("keyboard")));
                                procerion_ui::menu::close(ui);
                            }
                        }
                    });
                    self.targets.insert("arrange-selection".into(), menu.response.rect);
                    menu.response.on_hover_text(crate::i18n::tr("Align selected blocks or distribute gaps. Only positions change; each action can be undone."));
                });
            });
        }
        let mut reorder = None;
        let mut remove = None;
        let mut insert = None;
        let mut duplicate = None;
        let mut paste_target = None;
        let can_paste = editable
            && self.clipboard_supported(supported);
        let mut snap_network = None;
        let network_ids: Vec<_> = self.document.networks.iter().map(|n| n.id).collect();
        let block_count = self.document.block_count();
        // The first time the diagram is shown, a first network wider than the pane is made smaller.
        if self.state.canvas_zoom.is_none() && !self.state.fit_request && block_count > 0 && ui.available_width() > 200. {
            self.state.canvas_zoom = Some(first_zoom(&self.document.networks, ui.available_width() - 40.));
        }
        let fit_target = if std::mem::take(&mut self.state.fit_request) {
            self.document.networks.iter().find(|n| n.id == self.state.active).map(|network| {
                // Reserve space for the network header, comment, frame and scroll bars.
                let viewport = Vec2::new((ui.available_width() - 40.).max(1.), (ui.available_height() - 100.).max(1.));
                self.state.canvas_zoom = Some(fit_zoom(network, viewport));
                self.state.collapsed.remove(&network.id);
                self.state.marquee = None;
                self.state.reveal = None;
                self.state.reveal_network = None;
                network.id
            })
        } else { None };
        egui::ScrollArea::both()
            .id_salt("networks-scroll")
            .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() })
            .show(ui, |ui| {
                let width = self
                    .document
                    .networks
                    .iter()
                    .flat_map(|n| &n.graph.blocks)
                    .map(|b| b.x + 180.)
                    .fold(ui.available_width().max(720.), f32::max);
                let network_count = self.document.networks.len();
                for (index, network) in self.document.networks.iter_mut().enumerate() {
                    let id = network.id;
                    if self.state.reveal_network == Some(id)
                        || self.state.reveal.is_some_and(|(network, _)| network == id)
                    {
                        self.state.collapsed.remove(&id);
                    }
                    let enabled = editable
                        && network
                            .graph
                            .blocks
                            .iter()
                            .all(|b| supported.iter().any(|s| s == b.kind.id()));
                    let frame = egui::Frame::new()
                        .fill(crate::theme::editor())
                        .stroke(Stroke::new(
                            1.0_f32,
                            if self.state.active == id {
                                theme::accent()
                            } else {
                                crate::theme::toolbar()
                            },
                        ))
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_min_width(width);
                            ui.horizontal_top(|ui| {
                                ui.vertical(|ui| {
                                    let (grip, drag) = ui.allocate_exact_size(
                                        Vec2::new(22., 24.),
                                        if editable {
                                            Sense::drag()
                                        } else {
                                            Sense::hover()
                                        },
                                    );
                                    for x in [-3., 3.] {
                                        for y in [-6., 0., 6.] {
                                            ui.painter().circle_filled(
                                                grip.center() + Vec2::new(x, y),
                                                1.5,
                                                theme::muted(),
                                            );
                                        }
                                    }
                                    let drag = drag
                                        .on_hover_text(crate::i18n::tr("Dra network opp eller ned"))
                                        .on_hover_cursor(egui::CursorIcon::Grab);
                                    self.targets
                                        .insert(format!("network-handle-{id}"), drag.rect);
                                    if editable {
                                        drag.dnd_set_drag_payload(NetworkDrag { scope, id });
                                    }
                                    for (up, hint) in
                                        [(true, "Flytt network opp"), (false, "Flytt network ned")]
                                    {
                                        let neighbor = if up {
                                            index.checked_sub(1)
                                        } else {
                                            (index + 1 < network_count).then_some(index + 1)
                                        };
                                        let response = ui
                                            .add_enabled_ui(editable && neighbor.is_some(), |ui| {
                                                let response =
                                                    ui.add_sized([24., 24.], egui::Button::new(""));
                                                let center = response.rect.center();
                                                let direction = if up { -1. } else { 1. };
                                                let color =
                                                    ui.style().interact(&response).fg_stroke.color;
                                                ui.painter().line_segment(
                                                    [
                                                        center + Vec2::new(0., -6.),
                                                        center + Vec2::new(0., 6.),
                                                    ],
                                                    Stroke::new(1.8_f32, color),
                                                );
                                                for x in [-5., 5.] {
                                                    ui.painter().line_segment(
                                                        [
                                                            center + Vec2::new(x, -direction),
                                                            center + Vec2::new(0., direction * 6.),
                                                        ],
                                                        Stroke::new(1.8_f32, color),
                                                    );
                                                }
                                                response
                                            })
                                            .inner
                                            .on_hover_text(crate::i18n::tr(hint));
                                        self.targets.insert(
                                            format!(
                                                "network-move-{}-{id}",
                                                if up { "up" } else { "down" }
                                            ),
                                            response.rect,
                                        );
                                        if response.clicked() {
                                            if let Some(neighbor) = neighbor {
                                                reorder = Some((id, network_ids[neighbor], up));
                                            }
                                        }
                                    }
                                });
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        let enabled_response = ui.add_enabled(
                                            editable,
                                            egui::Checkbox::new(
                                                &mut network.enabled,
                                                crate::i18n::tr("Aktivt ved bygg"),
                                            ),
                                        );
                                        self.targets.insert(
                                            format!("network-enabled-{id}"),
                                            enabled_response.rect,
                                        );
                                        if !network.enabled {
                                            ui.weak(crate::i18n::tr("Utelatt fra bygg"));
                                        }
                                        let collapsed = self.state.collapsed.contains(&id);
                                        let fold = ui.add_sized([22., 22.], egui::Button::new(""));
                                        let c = fold.rect.center();
                                        let points = if collapsed {
                                            vec![
                                                c + Vec2::new(-3., -5.),
                                                c + Vec2::new(3., 0.),
                                                c + Vec2::new(-3., 5.),
                                            ]
                                        } else {
                                            vec![
                                                c + Vec2::new(-5., -3.),
                                                c + Vec2::new(0., 3.),
                                                c + Vec2::new(5., -3.),
                                            ]
                                        };
                                        ui.painter().add(egui::Shape::line(
                                            points,
                                            Stroke::new(1.5_f32, theme::muted()),
                                        ));
                                        self.targets
                                            .insert(format!("network-fold-{id}"), fold.rect);
                                        if fold
                                            .on_hover_text(crate::i18n::tr(
                                                "Vis/skjul network-diagram",
                                            ))
                                            .clicked()
                                        {
                                            if collapsed {
                                                self.state.collapsed.remove(&id);
                                            } else {
                                                self.state.collapsed.insert(id);
                                            }
                                            self.state.pending = None;
                                            self.state.wire_drag = false;
                                        }
                                        let title = ui.selectable_label(
                                            self.state.active == id,
                                            crate::i18n::format("Network {} · {}", &[&(index + 1).to_string(), &network.name.to_string()]),
                                        );
                                        self.targets
                                            .insert(format!("network-title-{id}"), title.rect);
                                        if title.clicked() {
                                            ui.memory_mut(|m| {
                                                m.request_focus(scope.with("keyboard"))
                                            });
                                            self.state.active = id;
                                            self.state.inspector = true;
                                            self.state.select_one(None);
                                        }
                                        procerion_ui::menu::context(&title, |ui| {
                                            let paste = ui.add_enabled(
                                                can_paste,
                                                egui::Button::new(crate::i18n::tr("Lim inn blokk")),
                                            );
                                            self.targets
                                                .insert(format!("network-paste-{id}"), paste.rect);
                                            if paste.clicked() {
                                                paste_target = Some(id);
                                                procerion_ui::menu::close(ui);
                                            }
                                            let snap = ui.add_enabled(
                                                enabled && !network.graph.blocks.is_empty(),
                                                egui::Button::new(crate::i18n::tr(
                                                    "Fest network til rutenett",
                                                )),
                                            );
                                            self.targets
                                                .insert(format!("network-snap-{id}"), snap.rect);
                                            if snap.clicked() {
                                                snap_network = Some(id);
                                                procerion_ui::menu::close(ui);
                                            }
                                            for (top, label) in [
                                                (true, "Flytt network til toppen"),
                                                (false, "Flytt network til bunnen"),
                                            ] {
                                                let target = if top {
                                                    network_ids[0]
                                                } else {
                                                    network_ids[network_count - 1]
                                                };
                                                let response = ui.add_enabled(
                                                    editable && target != id,
                                                    egui::Button::new(crate::i18n::tr(label)),
                                                );
                                                self.targets.insert(
                                                    format!(
                                                        "network-{}-{id}",
                                                        if top { "top" } else { "bottom" }
                                                    ),
                                                    response.rect,
                                                );
                                                if response.clicked() {
                                                    reorder = Some((id, target, top));
                                                    self.state.active = id;
                                                    self.state.reveal_network = Some(id);
                                                    self.state.pending = None;
                                                    self.state.wire_drag = false;
                                                    procerion_ui::menu::close(ui);
                                                }
                                            }
                                            ui.separator();
                                            let copy = ui.add_enabled(
                                                editable && network_count < 128,
                                                egui::Button::new(crate::i18n::tr(
                                                    "Dupliser nettverk",
                                                )),
                                            );
                                            self.targets.insert(
                                                format!("network-duplicate-{id}"),
                                                copy.rect,
                                            );
                                            if copy.clicked() {
                                                duplicate = Some(id);
                                                procerion_ui::menu::close(ui);
                                            }
                                            for (before, label) in [
                                                (true, "Sett inn network før"),
                                                (false, "Sett inn network etter"),
                                            ] {
                                                if ui
                                                    .add_enabled(
                                                        editable && network_count < 128,
                                                        egui::Button::new(crate::i18n::tr(label)),
                                                    )
                                                    .clicked()
                                                {
                                                    insert = Some((id, before));
                                                    procerion_ui::menu::close(ui);
                                                }
                                            }
                                            ui.separator();
                                            if ui
                                                .button(crate::i18n::tr("Egenskaper / endre navn"))
                                                .clicked()
                                            {
                                                self.state.active = id;
                                                self.state.inspector = true;
                                                self.state.select_one(None);
                                                procerion_ui::menu::close(ui);
                                            }
                                            if ui
                                                .add_enabled(
                                                    editable && network_count > 1,
                                                    egui::Button::new(crate::i18n::tr(
                                                        "Slett network",
                                                    )),
                                                )
                                                .clicked()
                                            {
                                                remove = Some(id);
                                                procerion_ui::menu::close(ui);
                                            }
                                        });
                                        if !enabled {
                                            ui.colored_label(
                                                crate::theme::warning(),
                                                crate::i18n::tr("Skrivebeskyttet"),
                                            );
                                        }
                                    });
                                    if !network.label.trim().is_empty() {
                                        ui.label(egui::RichText::new(format!("{}: {}", crate::i18n::tr("Label"), network.label.trim())).small().color(theme::accent()));
                                    }
                                    if !network.comment.is_empty() {
                                        ui.label(
                                            egui::RichText::new(&network.comment)
                                                .small()
                                                .color(theme::muted()),
                                        );
                                    }
                                    ui.separator();
                                    if !self.state.collapsed.contains(&id) {
                                        ui.push_id(id, |ui| {
                                            network_canvas(
                                                ui,
                                                network,
                                                &mut self.state,
                                                scope,
                                                enabled,
                                                supported,
                                                block_count,
                                                width,
                                                &mut self.targets,
                                            );
                                        });
                                    } else {
                                        ui.weak(format!(
                                            "{} {}",
                                            network.graph.blocks.len(),
                                            crate::i18n::tr("blokker")
                                        ));
                                    }
                                });
                            });
                        });
                    self.targets
                        .insert(format!("network-{id}"), frame.response.rect);
                    if fit_target == Some(id) {
                        let zoom = self.state.zoom();
                        let bounds = network.graph.blocks.iter().filter_map(|block| {
                            let header = self.targets.get(&format!("block-{id}-{}", block.id))?;
                            Some(Rect::from_min_size(header.min, Vec2::new(180., block.height()) * zoom))
                        }).reduce(|bounds, rect| bounds.union(rect)).unwrap_or(frame.response.rect);
                        ui.scroll_to_rect(bounds.expand(12.), Some(egui::Align::Center));
                    }
                    if self.state.reveal_network == Some(id) {
                        ui.scroll_to_rect(frame.response.rect, Some(egui::Align::Min));
                        self.state.reveal_network = None;
                    }
                    if editable {
                        if let Some(payload) = frame.response.dnd_hover_payload::<NetworkDrag>() {
                            if payload.scope == scope && payload.id != id {
                                let before = ui
                                    .input(|i| i.pointer.interact_pos())
                                    .is_some_and(|p| p.y < frame.response.rect.center().y);
                                let y = if before {
                                    frame.response.rect.top()
                                } else {
                                    frame.response.rect.bottom()
                                };
                                ui.painter().hline(
                                    frame.response.rect.x_range(),
                                    y,
                                    Stroke::new(3.0_f32, theme::accent()),
                                );
                            }
                        }
                        // Taking an egui payload clears it even on a type mismatch.
                        let dropped = if frame
                            .response
                            .dnd_hover_payload::<NetworkDrag>()
                            .is_some_and(|p| p.scope == scope)
                        {
                            frame.response.dnd_release_payload::<NetworkDrag>()
                        } else {
                            None
                        };
                        if let Some(payload) = dropped {
                            if payload.scope == scope {
                                let before = ui
                                    .input(|i| i.pointer.interact_pos())
                                    .is_some_and(|p| p.y < frame.response.rect.center().y);
                                reorder = Some((payload.id, id, before));
                            }
                        }
                    }
                    ui.add_space(10.);
                }
                let append = theme::add_network(ui, editable && self.document.networks.len() < 128);
                self.targets
                    .insert("add-network-footer".into(), append.rect);
                if append.clicked() {
                    match self.document.add_network() {
                        Ok(id) => {
                            self.state.active = id;
                            self.state.select_one(None);
                            self.state.pending = None;
                            self.state.reveal_network = Some(id);
                        }
                        Err(error) => self.state.message = error,
                    }
                }
            });
        if let Some((source, target, before)) = reorder {
            self.document.reorder(source, target, before);
        }
        if let Some(id) = remove {
            self.remove_network(id);
        }
        if let Some((target, before)) = insert {
            match self.document.insert_network(target, before) {
                Ok(id) => {
                    self.state.active = id;
                    self.state.select_one(None);
                    self.state.pending = None;
                    self.state.wire_drag = false;
                    self.state.inspector = true;
                    self.state.reveal_network = Some(id);
                }
                Err(error) => self.state.message = error,
            }
        }
        if let Some(source) = duplicate {
            match self.document.duplicate_network(source) {
                Ok(id) => {
                    self.state.active = id;
                    self.state.select_one(None);
                    self.state.pending = None;
                    self.state.wire_drag = false;
                    self.state.inspector = true;
                    self.state.reveal_network = Some(id);
                }
                Err(error) => self.state.message = error,
            }
        }
        if let Some(target) = paste_target {
            self.paste_clipboard(target);
        }
        if let Some(id) = snap_network {
            if let Some(network) = self.document.networks.iter_mut().find(|n| n.id == id) {
                for block in &mut network.graph.blocks {
                    block.x = grid(block.x, 4000.);
                    block.y = grid(block.y, 3000.);
                }
            }
        }
    }
}

/// What a block shows online: its outputs, and the variables written on its pins.
fn watched_names(network: u64, block: &crate::fbd::Block) -> Vec<String> {
    let signal = crate::fbd_compile::block_signal_name(network, block);
    let mut names = Vec::new();
    let mut add = |text: &str| {
        for name in crate::watch_requests::names_in(text) {
            if !names.iter().any(|n: &String| n.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
    };
    add(&block.binding);
    for pin in 0..block.outputs() {
        add(block.output_value(pin).unwrap_or_default());
        add(&crate::fbd_compile::output_signal(&signal, pin));
    }
    for pin in 0..block.inputs() {
        add(block.input_value(pin).unwrap_or_default());
    }
    names
}
fn block_clipboard_menu(
    ui: &mut egui::Ui,
    state: &mut CanvasState,
    network: u64,
    block: u64,
    editable: bool,
    targets: &mut BTreeMap<String, Rect>,
) {
    let duplicate = ui.add_enabled(
        editable,
        egui::Button::new(crate::i18n::tr("Dupliser blokk")),
    );
    targets.insert(format!("block-duplicate-{network}-{block}"), duplicate.rect);
    if duplicate.clicked() {
        state.duplicate_request = Some((network, block));
        procerion_ui::menu::close(ui);
    }
    for (cut, label) in [(false, "Kopier blokk"), (true, "Klipp ut blokk")] {
        let response = ui.add_enabled(!cut || editable, egui::Button::new(crate::i18n::tr(label)));
        targets.insert(
            format!(
                "block-{}-{network}-{block}",
                if cut { "cut" } else { "copy" }
            ),
            response.rect,
        );
        if response.clicked() {
            state.clipboard_request = Some((network, block, cut));
            procerion_ui::menu::close(ui);
        }
    }
    ui.separator();
}
pub(crate) fn output_port(rect: Rect, block: &Block, pin: usize) -> Pos2 {
    if block.kind==BlockKind::UserFb || block.pin_outputs()>1 {
        egui::pos2(rect.right(), rect.top() + 48. + pin as f32 * 24.)
    } else {
        port(rect, false, pin)
    }
}
pub(crate) fn port(rect: Rect, input: bool, pin: usize) -> Pos2 {
    egui::pos2(
        if input { rect.left() } else { rect.right() },
        if input {
            rect.top() + 48. + pin as f32 * 24.
        } else {
            rect.top() + 48. + (rect.height() - 120.) / 2.
        },
    )
}
fn insert_block(network: &mut Network, kind: BlockKind, position: Vec2) -> u64 {
    let id = (1..=513)
        .find(|id| network.graph.blocks.iter().all(|b| b.id != *id))
        .unwrap();
    network
        .graph
        .blocks
        .push(placement_block(kind, id, position));
    id
}

fn placement_block(kind: BlockKind, id: u64, position: Vec2) -> Block {
    Block {
        execute_code: String::new(),
        user_fb: None,
        port_bindings: Default::default(),
        input_values: Default::default(),
        output_values: Default::default(),
        module: String::new(),
        target: String::new(),
        en_eno: false,
        signal_type: kind.conversion_types().map(|(source, _)| source).unwrap_or(
            if kind.numeric_operation() {
                kind.numeric_types()[0]
            } else {
                Default::default()
            },
        ),
        int_value: 0,
        numeric_value: String::new(),
        id,
        kind,
        name: format!("Block_{id}"),
        x: position.x.clamp(0., 4000.),
        y: position.y.clamp(0., 3000.),
        value: false,
        delay_ms: crate::fbd::default_delay(),
        preset: crate::fbd::default_preset(),
        binding: String::new(),
        input_count: crate::fbd::default_inputs(),
        comment: String::new(),
    }
}

#[allow(clippy::too_many_arguments)]
fn execute_code_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    network_id: u64,
    block_id: u64,
    block: &mut Block,
    editable: bool,
    rows: usize,
    reveal_request: &mut Option<(u64, u64, String, std::ops::Range<usize>)>,
    highlight: &mut Option<(String, bool, egui::text::LayoutJob)>,
    targets: &mut BTreeMap<String, Rect>,
) {
    let reveal = reveal_request.take().filter(|(network, id, source, _)| {
        *network == network_id && *id == block_id && source == &block.execute_code
    });
    if let Some((_, _, _, range)) = &reveal {
        let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(range.start),
                egui::text::CCursor::new(range.end),
            )));
        state.store(ui.ctx(), id);
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    crate::execute_edit::handle(ui.ctx(), id, &mut block.execute_code, editable);
    let dark = ui.visuals().dark_mode;
    let cache = highlight;
    let mut layouter = |ui: &egui::Ui, source: &dyn egui::TextBuffer, _width: f32| {
        let source = source.as_str();
        if cache
            .as_ref()
            .is_none_or(|(old, theme, _)| old != source || *theme != dark)
        {
            *cache = Some((
                source.into(),
                dark,
                crate::editor::highlight(source, st_language::Dialect::Portable, dark),
            ));
        }
        ui.fonts_mut(|fonts| fonts.layout_job(cache.as_ref().unwrap().2.clone()))
    };
    let output = ui
        .add_enabled_ui(editable, |ui| {
            egui::TextEdit::multiline(&mut block.execute_code)
                .id(id)
                .code_editor()
                .font(egui::FontId::monospace(14.))
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;
    if reveal.is_some() {
        output.response.scroll_to_me(Some(egui::Align::Center));
    }
    targets.insert("execute-code".into(), output.response.rect);
    let (primary, secondary) = output.cursor_range.map_or((0, 0), |range| {
        (range.primary.index.0, range.secondary.index.0)
    });
    let (line, column, _) = crate::st_position::position(&block.execute_code, primary, secondary);
    crate::theme::note(ui, format!(
        "{} {} · {} {}",
        crate::i18n::tr("Linje"),
        line,
        crate::i18n::tr("Kolonne"),
        column
    ));
}

fn grid(value: f32, maximum: f32) -> f32 {
    ((value / 24.).round() * 24.).clamp(0., (maximum / 24.).floor() * 24.)
}
fn insert_not(network: &mut Network, original: &Wire) -> Result<u64, String> {
    if network.graph.blocks.len() >= 512 {
        return Err(crate::i18n::tr("Block limit reached").into());
    }
    if !network.graph.wires.contains(original) {
        return Err(crate::i18n::tr("Connection no longer exists").into());
    }
    let from = network
        .graph
        .blocks
        .iter()
        .find(|b| b.id == original.from)
        .ok_or(crate::i18n::tr("Missing source block"))?;
    let to = network
        .graph
        .blocks
        .iter()
        .find(|b| b.id == original.to)
        .ok_or(crate::i18n::tr("Missing target block"))?;
    let x = grid((from.x + to.x) / 2., 4000.);
    let mut y = grid(
        (from.y + from.height()).max(to.y + to.height()) + 48.,
        3000.,
    );
    while network.graph.blocks.iter().any(|b| {
        Rect::from_min_size(egui::pos2(b.x, b.y), Vec2::new(180., b.height()))
            .expand(12.)
            .intersects(Rect::from_min_size(egui::pos2(x, y), Vec2::new(180., 120.)))
    }) {
        y += 144.;
        if y > 3000. {
            return Err(crate::i18n::tr("No free position for inserted block").into());
        }
    }
    let mut candidate = network.clone();
    let id = insert_block(&mut candidate, BlockKind::Not, Vec2::new(x, y));
    candidate.graph.wires.retain(|w| w != original);
    candidate.graph.connect(Wire {
        from_pin: original.from_pin,
        from: original.from,
        to: id,
        pin: 0,
        feedback: original.feedback,
        inverted: original.inverted,
    })?;
    candidate.graph.connect(Wire {
        from_pin: 0,
        from: id,
        to: original.to,
        pin: original.pin,
        feedback: false,
        inverted: false,
    })?;
    *network = candidate;
    Ok(id)
}
fn canvas_delta(ui: &egui::Ui, delta: Vec2) -> Vec2 {
    ui.ctx().layer_transform_from_global(ui.layer_id()).map_or(delta, |transform| delta * transform.scaling)
}
#[allow(clippy::too_many_arguments)]
fn network_canvas(ui: &mut egui::Ui, network: &mut Network, state: &mut CanvasState,
    scope: egui::Id, editable: bool, supported: &[String], block_count: usize,
    width: f32, targets: &mut BTreeMap<String, Rect>) {
    let zoom = state.zoom();
    if zoom == 1. {
        network_canvas_inner(ui, network, state, scope, editable, supported, block_count, width, targets);
        return;
    }
    let height = network.graph.blocks.iter().map(|b| b.y + b.height() + 15.).fold(200., f32::max);
    let screen_width = (width * zoom).max(ui.available_width());
    let (outer, _) = ui.allocate_exact_size(Vec2::new(screen_width, height * zoom), Sense::hover());
    let transform = egui::emath::TSTransform::from_translation(outer.min.to_vec2() * (1. - zoom))
        * egui::emath::TSTransform::from_scaling(zoom);
    let layer = egui::LayerId::new(ui.layer_id().order, scope.with(("canvas-zoom-layer", network.id)));
    ui.ctx().set_sublayer(ui.layer_id(), layer);
    ui.ctx().set_transform_layer(layer, transform);
    let mut child = ui.new_child(egui::UiBuilder::new().layer_id(layer)
        .max_rect(Rect::from_min_size(outer.min, Vec2::new(screen_width / zoom, height))));
    child.set_clip_rect(transform.inverse() * ui.clip_rect().intersect(outer.expand(10.)));
    let mut local_targets = BTreeMap::new();
    network_canvas_inner(&mut child, network, state, scope, editable, supported, block_count, screen_width / zoom, &mut local_targets);
    for (key, rect) in local_targets {
        // Popup menu widgets already use their own global layer.
        let on_canvas = ["canvas-", "input-", "output-", "wire-", "missing-marker-"].iter().any(|prefix| key.starts_with(prefix))
            || key.strip_prefix("block-").and_then(|tail| tail.split('-').next()).is_some_and(|id| id.parse::<u64>().is_ok());
        targets.insert(key, if on_canvas { transform * rect } else { rect });
    }
}
#[allow(clippy::too_many_arguments)]
fn network_canvas_inner(
    ui: &mut egui::Ui,
    network: &mut Network,
    state: &mut CanvasState,
    scope: egui::Id,
    editable: bool,
    supported: &[String],
    block_count: usize,
    width: f32,
    targets: &mut BTreeMap<String, Rect>,
) {
    // Cache before reading pointer input: accessing Context again inside input() would deadlock.
    let to_local = ui.ctx().layer_transform_from_global(ui.layer_id())
        .unwrap_or_else(|| egui::emath::TSTransform::from_scaling(1.));
    let height = network
        .graph
        .blocks
        .iter()
        .map(|b| b.y + b.height() + 15.)
        .fold(200., f32::max);
    let selection_enabled = state.tool.is_none() && state.pending.is_none();
    let sense = if selection_enabled { Sense::click_and_drag() } else { Sense::click() };
    let (canvas, response) = ui.allocate_exact_size(Vec2::new(width, height), sense);
    response.clone().on_hover_text(crate::i18n::tr("Drag empty space to select whole blocks. Hold Shift or Ctrl/Cmd to add to the selection. Escape cancels."));
    targets.insert(format!("canvas-{}", network.id), canvas);
    targets.insert(format!("canvas-visible-{}", network.id), canvas.intersect(ui.clip_rect()));
    let origin = canvas.min;
    let painter = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(canvas.expand(10.)));
    painter.rect_filled(canvas, 0., crate::theme::editor());
    let clipped = canvas.intersect(ui.clip_rect());
    if clipped.is_positive() {
        let left = ((clipped.left() - origin.x) / 24.).floor() as i32;
        let right = ((clipped.right() - origin.x) / 24.).ceil() as i32;
        let top = ((clipped.top() - origin.y) / 24.).floor() as i32;
        let bottom = ((clipped.bottom() - origin.y) / 24.).ceil() as i32;
        for x in left..=right {
            for y in top..=bottom {
                painter.circle_filled(
                    origin + Vec2::new(x as f32 * 24., y as f32 * 24.),
                    0.8,
                    crate::theme::border().gamma_multiply(0.5),
                );
            }
        }
    }
    let values = network.graph.evaluate().unwrap_or_default();
    let rects: BTreeMap<_, _> = network
        .graph
        .blocks
        .iter()
        .map(|b| {
            (
                b.id,
                Rect::from_min_size(origin + Vec2::new(b.x, b.y), Vec2::new(180., b.height())),
            )
        })
        .collect();
    let mut delete_wire = None;
    let mut edit_wire = None;
    let mut insert_on_wire = None;
    for wire in &network.graph.wires {
        if let (Some(from), Some(to)) = (rects.get(&wire.from), rects.get(&wire.to)) {
            let Some(source_block) = network
                .graph
                .blocks
                .iter()
                .find(|block| block.id == wire.from)
            else {
                continue;
            };
            let from = output_port(*from, source_block, wire.from_pin);
            let to = port(*to, true, wire.pin);
            let mid = (from.x + to.x) / 2.;
            let color = if wire.feedback {
                Color32::from_rgb(230, 165, 75)
            } else if state.preview && network.enabled && source_block.output_type_at(wire.from_pin).is_some_and(|kind|kind.is_bool()) && !crate::online_values::active(ui.ctx()) && values.get(&wire.from) == Some(&true) {
                crate::theme::success()
            } else {
                crate::theme::wire()
            };
            let route_y = from.y.min(to.y) - 68.;
            let points = if wire.feedback {
                vec![
                    from,
                    from + Vec2::new(18., 0.),
                    egui::pos2(from.x + 18., route_y),
                    egui::pos2(to.x - 18., route_y),
                    to - Vec2::new(18., 0.),
                    to,
                ]
            } else {
                vec![from, egui::pos2(mid, from.y), egui::pos2(mid, to.y), to]
            };
            let mut hovered = false;
            for (segment, pair) in points.windows(2).enumerate() {
                if pair[0].distance_sq(pair[1]) < 1. {
                    continue;
                }
                let hit = Rect::from_two_pos(pair[0], pair[1]).expand(5.);
                targets.insert(
                    format!("wire-{}-{}-{}-{segment}", network.id, wire.to, wire.pin),
                    hit,
                );
                let response = ui
                    .interact(
                        hit,
                        scope.with((network.id, wire.from, wire.to, wire.pin, segment, "wire")),
                        Sense::click(),
                    )
                    .on_hover_text(crate::i18n::tr("Click to select the wire (Delete removes it); right-click for connection options"));
                hovered |= response.hovered();
                if response.clicked() || response.secondary_clicked() {
                    state.select_one(None);
                    state.selected_wire = Some((network.id, wire.to, wire.pin));
                    state.active = network.id;
                    state.pending = None;
                    ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
                }
                procerion_ui::menu::context(&response, |ui| {
                    if let Some(source) = network.graph.blocks.iter().find(|b| b.id == wire.from) {
                        let signal = crate::fbd_compile::output_signal(&crate::fbd_compile::block_signal_name(network.id, source), wire.from_pin);
                        crate::watch_requests::menu(ui, &[signal], None);
                        ui.separator();
                    }
                    let name = |id| {
                        network
                            .graph
                            .blocks
                            .iter()
                            .find(|b| b.id == id)
                            .map(|b| b.name.as_str())
                            .unwrap_or("?")
                    };
                    let input = network
                        .graph
                        .blocks
                        .iter()
                        .find(|b| b.id == wire.to)
                        .map(|b| b.input_name(wire.pin))
                        .unwrap_or_else(|| "?".into());
                    ui.label(format!(
                        "{} → {} · {}",
                        name(wire.from),
                        name(wire.to),
                        input
                    ));
                    if wire.feedback {
                        crate::theme::note(ui, crate::i18n::tr("Tilbakekobling fra forrige syklus"));
                    }
                    ui.separator();
                    let insert = ui.add_enabled(
                        editable && block_count < 512 && supported.iter().any(|s| s == "not"),
                        egui::Button::new(crate::i18n::tr("Sett inn NOT-blokk")),
                    );
                    targets.insert(
                        format!("insert-not-{}-{}-{}", network.id, wire.to, wire.pin),
                        insert.rect,
                    );
                    if insert.clicked() {
                        insert_on_wire = Some(wire.clone());
                        procerion_ui::menu::close(ui);
                    }
                    let mut feedback = wire.feedback;
                    let mode = ui.add_enabled(
                        editable,
                        egui::Checkbox::new(
                            &mut feedback,
                            crate::i18n::tr("Bruk verdi fra forrige syklus"),
                        ),
                    );
                    targets.insert(
                        format!("feedback-wire-{}-{}-{}", network.id, wire.to, wire.pin),
                        mode.rect,
                    );
                    if mode.changed() {
                        let mut changed = wire.clone();
                        changed.feedback = feedback;
                        edit_wire = Some(changed);
                        procerion_ui::menu::close(ui);
                    }
                    let mut inverted = wire.inverted;
                    let inversion = ui.add_enabled(
                        editable,
                        egui::Checkbox::new(&mut inverted, crate::i18n::tr("Inverter inngang")),
                    );
                    targets.insert(
                        format!("invert-wire-{}-{}-{}", network.id, wire.to, wire.pin),
                        inversion.rect,
                    );
                    if inversion.changed() {
                        let mut changed = wire.clone();
                        changed.inverted = inverted;
                        edit_wire = Some(changed);
                        procerion_ui::menu::close(ui);
                    }
                    let delete = ui.add_enabled(
                        editable,
                        egui::Button::new(crate::i18n::tr("Slett kobling")),
                    );
                    targets.insert(
                        format!("delete-wire-{}-{}-{}", network.id, wire.to, wire.pin),
                        delete.rect,
                    );
                    if delete.clicked() {
                        delete_wire = Some((wire.to, wire.pin));
                        procerion_ui::menu::close(ui);
                    }
                });
            }
            let selected = state.selected_wire == Some((network.id, wire.to, wire.pin));
            painter.add(egui::Shape::line(
                points,
                Stroke::new(
                    if selected { 4_f32 } else if hovered { 3_f32 } else { 2_f32 },
                    if hovered || selected { theme::accent() } else { color },
                ),
            ));
            if wire.feedback {
                painter.text(
                    egui::pos2(mid, route_y - 2.),
                    egui::Align2::CENTER_BOTTOM,
                    "1 scan",
                    egui::FontId::monospace(10.),
                    color,
                );
            }
        }
    }
    if let Some((owner, from)) = state.pending {
        if owner == network.id {
            if let (Some(rect), Some(mouse)) =
                (rects.get(&from), ui.input(|i| i.pointer.hover_pos().map(|pos| to_local * pos)))
            {
                painter.line_segment(
                    [
                        output_port(
                            *rect,
                            network
                                .graph
                                .blocks
                                .iter()
                                .find(|block| block.id == from)
                                .expect("Pending block"),
                            state.pending_pin,
                        ),
                        mouse,
                    ],
                    Stroke::new(1.5_f32, theme::accent()),
                );
            }
        }
    }
    let mut wire = edit_wire;
    let mut disconnect = delete_wire;
    let mut remove = None;
    let mut disconnect_block = None;
    let mut collapse = None;
    let mut group_movement = None;
    let mut snap_group = false;
    let block_names: BTreeMap<u64, String> = network.graph.blocks.iter().map(|b| (b.id, b.name.clone())).collect();
    for block in &mut network.graph.blocks {
        let rect = rects[&block.id];
        if state.reveal == Some((network.id, block.id)) {
            ui.scroll_to_rect(ui.ctx().layer_transform_to_global(ui.layer_id()).map_or(rect.expand(20.), |t| t * rect.expand(20.)), Some(egui::Align::Center));
            state.reveal = None;
        }
        let header = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 26.));
        let body = ui.interact(rect, ui.scope_id().with(("body", block.id)), Sense::click());
        if body.double_clicked() {
            if let Some(definition) = &block.user_fb {
                state.open_project_source = Some(definition.object_name.clone());
            }
        }
        if body.clicked() || body.secondary_clicked() {
            ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            state.active = network.id;
            let toggle = ui.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift);
            state.click_block(network.id, block.id, toggle);
            state.inspector = true;
        }
        if !block.comment.is_empty() {
            body.clone().on_hover_text(&block.comment);
        }
        procerion_ui::menu::context(&body, |ui| {
            crate::watch_requests::menu(ui, &watched_names(network.id, block), None);
            ui.separator();
            block_clipboard_menu(ui, state, network.id, block.id, editable, targets);
            if block.kind == BlockKind::Not {
                let convert = ui.add_enabled(
                    editable,
                    egui::Button::new(crate::i18n::tr("Erstatt NOT med inverterte innganger")),
                );
                targets.insert(
                    format!("collapse-not-{}-{}", network.id, block.id),
                    convert.rect,
                );
                if convert.clicked() {
                    collapse = Some(block.id);
                    procerion_ui::menu::close(ui);
                }
            }
            if ui
                .add_enabled(editable, egui::Button::new(crate::i18n::tr("Endre navn …")))
                .clicked()
            {
                state.focus_name = true;
                state.active = network.id;
                state.select_one(Some((network.id, block.id)));
                state.inspector = true;
                procerion_ui::menu::close(ui);
            }
            let disconnect_response = ui.add_enabled(
                editable
                    && network
                        .graph
                        .wires
                        .iter()
                        .any(|w| w.from == block.id || w.to == block.id),
                egui::Button::new(crate::i18n::tr("Koble fra blokk")),
            );
            targets.insert(
                format!("disconnect-block-{}-{}", network.id, block.id),
                disconnect_response.rect,
            );
            if disconnect_response.clicked() {
                disconnect_block = Some(block.id);
                procerion_ui::menu::close(ui);
            }
            if ui
                .add_enabled(editable, egui::Button::new(crate::i18n::tr("Slett blokk")))
                .clicked()
            {
                remove = Some(block.id);
                procerion_ui::menu::close(ui);
            }
        });
        let drag = ui.interact(
            header,
            ui.scope_id().with(("block", block.id)),
            Sense::click_and_drag(),
        );
        targets.insert(format!("block-{}-{}", network.id, block.id), header);
        if editable && drag.dragged() {
            ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            state.active = network.id;
            if !state.contains(network.id, block.id) {
                state.select_one(Some((network.id, block.id)));
            } else {
                state.selected = Some((network.id, block.id));
            }
            state.inspector = true;
            group_movement = Some(canvas_delta(ui, ui.input(|i| i.pointer.delta())));
        }
        if editable && drag.drag_stopped() && state.snap && !ui.input(|i| i.modifiers.alt) {
            snap_group = true;
        }
        if drag.clicked() || drag.secondary_clicked() {
            ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            state.active = network.id;
            let toggle = ui.input(|i| i.modifiers.command || i.modifiers.ctrl || i.modifiers.shift);
            state.click_block(network.id, block.id, toggle);
            state.inspector = true;
        }
        if !block.comment.is_empty() {
            drag.clone().on_hover_text(&block.comment);
        }
        procerion_ui::menu::context(&drag, |ui| {
            crate::watch_requests::menu(ui, &watched_names(network.id, block), None);
            ui.separator();
            block_clipboard_menu(ui, state, network.id, block.id, editable, targets);
            if block.kind == BlockKind::Not {
                let convert = ui.add_enabled(
                    editable,
                    egui::Button::new(crate::i18n::tr("Erstatt NOT med inverterte innganger")),
                );
                targets.insert(
                    format!("collapse-not-{}-{}", network.id, block.id),
                    convert.rect,
                );
                if convert.clicked() {
                    collapse = Some(block.id);
                    procerion_ui::menu::close(ui);
                }
            }
            if ui
                .add_enabled(editable, egui::Button::new(crate::i18n::tr("Endre navn …")))
                .clicked()
            {
                state.focus_name = true;
                procerion_ui::menu::close(ui);
            }
            let disconnect_response = ui.add_enabled(
                editable
                    && network
                        .graph
                        .wires
                        .iter()
                        .any(|w| w.from == block.id || w.to == block.id),
                egui::Button::new(crate::i18n::tr("Koble fra blokk")),
            );
            targets.insert(
                format!("disconnect-block-{}-{}", network.id, block.id),
                disconnect_response.rect,
            );
            if disconnect_response.clicked() {
                disconnect_block = Some(block.id);
                procerion_ui::menu::close(ui);
            }
            if ui
                .add_enabled(editable, egui::Button::new(crate::i18n::tr("Slett blokk")))
                .clicked()
            {
                remove = Some(block.id);
                procerion_ui::menu::close(ui);
            }
        });
        let online=crate::online_values::value(ui.ctx(),&crate::fbd_compile::block_signal_name(network.id,block));
        let selected = state.contains(network.id, block.id);
        painter.rect_filled(rect, 4., crate::theme::panel());
        painter.rect_filled(
            header,
            4.,
            if selected {
                crate::theme::selection()
            } else {
                crate::theme::toolbar()
            },
        );
        if selected {
            painter.rect_stroke(
                rect,
                4.,
                Stroke::new(if state.selected == Some((network.id, block.id)) { 2.0_f32 } else { 1.0_f32 }, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        painter.text(
            header.center(),
            egui::Align2::CENTER_CENTER,
            format!("{} · {}", block.id, block.label()),
            egui::FontId::proportional(13.),
            crate::theme::text(),
        );
        // The block a device block works through (its Master), above it.
        if let Some(target) = block.port_bindings.values().find(|value| value.starts_with('@')) {
            let name = target
                .rsplit('.')
                .next()
                .and_then(|id| id.parse::<u64>().ok())
                .and_then(|id| block_names.get(&id))
                .map_or_else(|| target.clone(), Clone::clone);
            painter.text(
                rect.left_top() + Vec2::new(2., -4.),
                egui::Align2::LEFT_BOTTOM,
                format!("⇄ {name}"),
                egui::FontId::monospace(11.),
                crate::theme::info(),
            );
        }
        // The module the block drives, above it like the instance name in CODESYS.
        if !block.module.trim().is_empty() {
            let ports = crate::module_ports::active();
            let found = crate::module_ports::find(&ports, &block.module);
            painter.text(
                rect.left_top() + Vec2::new(2., -4.),
                egui::Align2::LEFT_BOTTOM,
                match found {
                    Some(port) => format!("⇄ {} · {}", port.name, port.model),
                    None => format!("⇄ {} ?", block.module.trim()),
                },
                egui::FontId::monospace(11.),
                if found.is_some() { crate::theme::info() } else { crate::theme::warning() },
            );
        }
        if !block.comment.is_empty() {
            let bubble = Rect::from_center_size(
                egui::pos2(header.right() - 13., header.center().y - 1.),
                Vec2::new(11., 8.),
            );
            painter.rect_stroke(
                bubble,
                2,
                Stroke::new(1.3_f32, crate::theme::wire()),
                egui::StrokeKind::Inside,
            );
            painter.line_segment(
                [
                    bubble.left_bottom() + Vec2::new(2., 0.),
                    bubble.left_bottom() + Vec2::new(2., 3.),
                ],
                Stroke::new(1.3_f32, crate::theme::wire()),
            );
        }
        // A project block has its type in the header and pin names where «FB» would stand.
        if block.kind != BlockKind::UserFb {
            crate::block_symbols::paint_inputs(
                &painter,
                Rect::from_center_size(rect.center() + Vec2::new(0., -8.), Vec2::new(58., 29.)),
                block.kind,
                block.inputs(),
                crate::theme::wire(),
            );
        }
        // A value written on PT is shown at the pin instead (0.999.209).
        if matches!(block.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp)
            && block.timer_pt_pin().and_then(|pin| block.input_value(pin)).is_none()
        {
            painter.text(
                rect.min + Vec2::new(8., 96.),
                egui::Align2::LEFT_CENTER,
                if network.graph.wires.iter().any(|w|w.to==block.id&&Some(w.pin)==block.timer_pt_pin()) {crate::i18n::tr("PT connected (TIME)").into()}else{format!("PT {}ms",block.delay_ms)},
                egui::FontId::monospace(10.),
                Color32::GRAY,
            );
        }
        if block.counter_pv_pin().is_some() {
            painter.text(
                egui::pos2(rect.left()+8.,rect.bottom()-12.),
                egui::Align2::LEFT_CENTER,
                if network.graph.wires.iter().any(|w|w.to==block.id&&Some(w.pin)==block.counter_pv_pin()) {"PV connected (INT)".into()}else{format!("PV {}", block.preset)},
                egui::FontId::monospace(10.),
                Color32::GRAY,
            );
            painter.text(
                egui::pos2(rect.right() - 8., rect.top() + if block.kind==BlockKind::Ctud {99.}else{75.}),
                egui::Align2::RIGHT_CENTER,
                "CV · Watch",
                egui::FontId::monospace(10.),
                Color32::GRAY,
            );
        }
        painter.with_clip_rect(rect.shrink(5.)).text(
            egui::pos2(rect.left() + 12., rect.bottom() - 12.),
            egui::Align2::LEFT_CENTER,
            if block.kind == BlockKind::Jump {
                format!("→ {}", block.target.trim())
            } else if block.binding.is_empty() {
                block.name.clone()
            } else {
                block.binding.clone()
            },
            egui::FontId::monospace(12.),
            crate::theme::muted(),
        );
        for pin in 0..block.pin_inputs() {
            let pt_supported=block.timer_pt_pin()!=Some(pin) || supported.iter().any(|s|s==&format!("{}_dynamic_pt",block.kind.id()));
            let p = port(rect, true, pin);
            let hit = Rect::from_center_size(p, Vec2::splat(18.));
            targets.insert(format!("input-{}-{}-{pin}", network.id, block.id), hit);
            let response = ui
                .interact(hit, ui.scope_id().with((block.id, "in", pin)), Sense::click())
                .on_hover_text(crate::i18n::format(
                    "{}-inngang · klikk for kobling, høyreklikk for å koble fra",
                    &[block.input_type(pin).unwrap().name()],
                ));
            if !pt_supported {response.clone().on_hover_text(crate::i18n::tr("Selected runtime does not support dynamic timer PT. Disconnect an existing PT wire to use the saved fixed value."));}
            painter.circle_filled(p, 5., if pt_supported {Color32::from_rgb(125,183,190)}else{crate::theme::muted()});
            if state.show_missing && block.input_required(pin)
                && !network
                    .graph
                    .wires
                    .iter()
                    .any(|w| w.to == block.id && w.pin == pin)
            {
                painter.circle_stroke(p, 8., Stroke::new(2.0_f32, crate::theme::warning()));
                targets.insert(
                    format!("missing-marker-{}-{}-{pin}", network.id, block.id),
                    hit,
                );
            }
            if network
                .graph
                .wires
                .iter()
                .any(|w| w.to == block.id && w.pin == pin && w.inverted)
            {
                let bubble = p - Vec2::new(10., 0.);
                painter.circle_filled(bubble, 4., theme::editor());
                painter.circle_stroke(bubble, 4., Stroke::new(1.5_f32, theme::accent()));
            }
            painter.text(
                p + Vec2::new(9., 0.),
                egui::Align2::LEFT_CENTER,
                block.input_name(pin),
                egui::FontId::monospace(10.),
                crate::theme::muted(),
            );
            if let Some(text) = block.input_value(pin) {
                painter.line_segment([p - Vec2::new(14., 0.), p], Stroke::new(1.3_f32, crate::theme::info()));
                let label = painter.text(p - Vec2::new(17., 0.), egui::Align2::RIGHT_CENTER, text, egui::FontId::monospace(11.), crate::theme::info());
                // A variable on the pin shows its online value to the left of its name.
                if let Some(value) = crate::online_values::value(ui.ctx(), text) {
                    let width = crate::online_values::badge_width(ui, &value);
                    crate::online_values::badge(ui, egui::pos2(label.min.x - 6. - width, p.y - 8.), &format!("fbd-in-{}-{}-{}", network.id, block.id, pin), &value);
                }
            }
            // A wire being drawn takes the click; only an idle double-click opens the value.
            if block.has_pin_values() && response.double_clicked() && state.pending.is_none() {
                state.select_one(Some((network.id, block.id)));
                state.inspector = true;
                state.focus_pin = Some((false, pin));
            }
            let dropped = state.wire_drag
                && ui.input(|i| {
                    i.pointer.button_released(egui::PointerButton::Primary)
                        && i.pointer
                            .interact_pos().map(|pos| to_local * pos)
                            .is_some_and(|pos| hit.contains(pos) && ui.clip_rect().contains(pos))
                });
            if editable && pt_supported && (response.clicked() || dropped) {
                if let Some((owner, from)) = state.pending {
                    if owner == network.id {
                        wire = Some(Wire {
                            from_pin: state.pending_pin,
                            from,
                            to: block.id,
                            pin,
                            feedback: state.feedback,
                            inverted: false,
                        });
                    } else {
                        state.message = crate::i18n::tr("Koblinger må være innenfor samme network").into();
                    }
                }
            }
            if editable && response.secondary_clicked() {
                disconnect = Some((block.id, pin));
            }
        }
        for output_pin in 0..block.pin_outputs() {
            let p = output_port(rect, block, output_pin);
            targets.insert(
                if output_pin == 0 {
                    format!("output-{}-{}", network.id, block.id)
                } else {
                    format!("output-{}-{}-{output_pin}", network.id, block.id)
                },
                Rect::from_center_size(p, Vec2::splat(18.)),
            );
            let response = ui
                .interact(
                    Rect::from_center_size(p, Vec2::splat(18.)),
                    ui.scope_id().with((block.id, "out", output_pin)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(crate::i18n::format(
                    "{}-utgang · start kobling",
                    &[block.output_type_at(output_pin).unwrap().name()],
                ));
            painter.circle_filled(p, 5., theme::accent());
            if matches!(
                block.kind,
                BlockKind::Not | BlockKind::Nand | BlockKind::Nor
            ) {
                painter.circle_filled(p, 5., theme::editor());
                painter.circle_stroke(p, 5., Stroke::new(1.5_f32, theme::accent()));
            }
            painter.text(
                p - Vec2::new(9., 0.),
                egui::Align2::RIGHT_CENTER,
                block.output_name_at(output_pin),
                egui::FontId::monospace(10.),
                crate::theme::muted(),
            );
            if editable && (response.clicked() || response.drag_started()) {
                state.pending = Some((network.id, block.id));
                state.pending_pin = output_pin;
                state.tool = None;
                state.wire_drag = response.drag_started();
                state.active = network.id;
                ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            }
            // The online value sits after the variable written on the pin, not on top of it.
            let mut badge_x = 8.;
            if let Some(text) = block.output_value(output_pin) {
                painter.line_segment([p, p + Vec2::new(14., 0.)], Stroke::new(1.3_f32, crate::theme::info()));
                // Above the wire when the output also feeds a block.
                let wired = network.graph.wires.iter().any(|w| w.from == block.id && w.from_pin == output_pin);
                let up = if wired { 8. } else { 0. };
                let label = painter.text(p + Vec2::new(17., -up), egui::Align2::LEFT_CENTER, text, egui::FontId::monospace(11.), crate::theme::info());
                badge_x = label.max.x - p.x + 6.;
            }
            if (output_pin==1 && matches!(block.kind,BlockKind::Ctu|BlockKind::Ctd|BlockKind::Ton|BlockKind::Tof|BlockKind::Tp)) || (block.kind==BlockKind::Ctud && output_pin>0) || block.kind==BlockKind::UserFb {
                let signal=crate::fbd_compile::output_signal(&crate::fbd_compile::block_signal_name(network.id,block),output_pin);
                if let Some(value)=crate::online_values::value(ui.ctx(),&signal) {
                    crate::online_values::badge(ui,p+Vec2::new(badge_x,-8.),&format!("fbd-extra-{}-{}-{}",network.id,block.id,output_pin),&value);
                }
            }
            if block.has_pin_values() && response.double_clicked() {
                state.select_one(Some((network.id, block.id)));
                state.inspector = true;
                state.pending = None;
                state.wire_drag = false;
                state.focus_pin = Some((true, output_pin));
            }
        }
        if !block.signal_type.is_bool()
            && online.is_none()
            && block.kind == BlockKind::Input
            && block.binding.is_empty()
        {
            painter.text(
                rect.center() + Vec2::new(0., 28.),
                egui::Align2::CENTER_CENTER,
                block
                    .constant_literal()
                    .unwrap_or_else(|_| crate::i18n::tr("Invalid constant").into()),
                egui::FontId::monospace(12.),
                crate::theme::info(),
            );
        }
        // A project FB shows every output at its pin, the first one included.
        if let Some(value)=online.as_ref().filter(|_| block.kind!=BlockKind::UserFb) {crate::online_values::badge(ui,rect.center_bottom()+Vec2::new(-40.,-35.),&format!("fbd-{}-{}",network.id,block.id),value);}
        if state.preview && network.enabled && !crate::online_values::active(ui.ctx()) {
            painter.text(
                rect.center() + Vec2::new(0., 28.),
                egui::Align2::CENTER_CENTER,
                if values.get(&block.id) == Some(&true) {
                    "TRUE"
                } else {
                    "FALSE"
                },
                egui::FontId::monospace(12.),
                crate::theme::success(),
            );
        }
    }
    if let Some(delta) = group_movement {
        move_selection(network, state, delta, false);
    }
    if snap_group { move_selection(network, state, Vec2::ZERO, true); }
    if let Some(id) = collapse {
        match network.graph.collapse_not(id) {
            Ok(()) => {
                state.select_one(None);
                state.pending = None;
                state.message.clear();
            }
            Err(error) => state.message = error,
        }
    }
    if let Some(original) = insert_on_wire {
        match insert_not(network, &original) {
            Ok(id) => {
                state.active = network.id;
                state.select_one(Some((network.id, id)));
                state.inspector = true;
                state.pending = None;
                state.message.clear();
            }
            Err(error) => state.message = error,
        }
    }
    if let Some(wire) = wire {
        let adoption = network.graph.adoption(&wire);
        match network.graph.connect(wire.clone()) {
            Ok(()) => {
                state.pending = None;
                state.message.clear();
                ui.memory_mut(|memory| memory.request_focus(scope.with("keyboard")));
            }
            // A BOOL IN/OUT block takes the type of the pin it is wired to; a bound one asks
            // first, since its variable no longer fits.
            Err(error) => match adoption.and_then(|(id, kind)| network.graph.blocks.iter().find(|b| b.id == id).map(|b| (b, kind))) {
                Some((block, kind)) if !block.binding.is_empty() => {
                    state.retype = Some(Retype {
                        network: network.id,
                        wire,
                        block: block.id,
                        name: block.name.clone(),
                        kind,
                        binding: block.binding.clone(),
                    });
                    state.pending = None;
                }
                Some((block, kind)) => {
                    let mut candidate = network.graph.clone();
                    candidate.retype(block.id, kind);
                    match candidate.connect(wire) {
                        Ok(()) => {
                            network.graph = candidate;
                            state.pending = None;
                            state.message.clear();
                            ui.memory_mut(|memory| memory.request_focus(scope.with("keyboard")));
                        }
                        Err(_) => state.message = error,
                    }
                }
                None => state.message = error,
            },
        }
    }
    if let Some((id, pin)) = disconnect {
        network.graph.wires.retain(|w| (w.to, w.pin) != (id, pin));
        if let Some(block) = network.graph.blocks.iter_mut().find(|b| b.id == id) {
            block.set_pin_value(false, pin, "");
        }
    }
    if let Some(id) = disconnect_block {
        network.graph.wires.retain(|w| w.from != id && w.to != id);
        state.pending = None;
        state.wire_drag = false;
    }
    if let Some(id) = remove {
        network.graph.remove(id);
        state.select_one(None);
        if state.pending == Some((network.id, id)) {
            state.pending = None;
        }
    }
    if selection_enabled && response.drag_started() && ui.input(|i| i.pointer.primary_down()) {
        if let Some(start) = ui.input(|i| i.pointer.press_origin().map(|pos| to_local * pos)) {
            if canvas.intersect(ui.clip_rect()).contains(start)
                && !rects.values().any(|rect| rect.expand(8.).contains(start))
            {
                state.marquee = Some(Marquee {
                    network: network.id,
                    start: start - origin,
                    additive: ui.input(|i| i.modifiers.shift || i.modifiers.command || i.modifiers.ctrl),
                });
                ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
            }
        }
    }
    if state.marquee.as_ref().is_some_and(|selection| selection.network == network.id) {
        if let Some(pointer) = ui.input(|i| i.pointer.interact_pos().map(|pos| to_local * pos)) {
            let selection = state.marquee.as_ref().unwrap();
            let bounds = Rect::from_two_pos(origin + selection.start, pointer);
            painter.rect_filled(bounds, 0., Color32::from_rgba_unmultiplied(255, 174, 32, 25));
            painter.rect_stroke(bounds, 0., Stroke::new(1.0_f32, theme::accent()), egui::StrokeKind::Inside);
            if response.drag_stopped() {
                let additive = selection.additive;
                state.marquee = None;
                state.select_region(network.id, &rects, bounds, additive);
            }
        }
        if !ui.input(|i| i.pointer.primary_down()) { state.marquee = None; }
    }
    let dropped = if response
        .dnd_hover_payload::<PaletteDrag>()
        .is_some_and(|p| p.scope == scope)
    {
        response.dnd_release_payload::<PaletteDrag>()
    } else {
        None
    };
    let clicked_tool = if response.clicked() { state.tool } else { None };
    let definition = dropped
        .as_ref()
        .and_then(|payload| payload.definition.clone())
        .or_else(|| state.project_tool.clone());
    let kind = dropped
        .filter(|p| p.scope == scope)
        .map(|p| p.kind)
        .or(clicked_tool);
    if response.clicked() {
        ui.memory_mut(|m| m.request_focus(scope.with("keyboard")));
        state.active = network.id;
        state.select_one(None);
    }
    if let Some(kind) = kind {
        if editable && block_count < 512 && supported.iter().any(|s| s == kind.id()) {
            if let Some(position) = ui.input(|i| i.pointer.interact_pos().map(|pos| to_local * pos)) {
                let mut location = position - origin;
                if state.snap && !ui.input(|i| i.modifiers.alt) {
                    location.x = grid(location.x, 4000.);
                    location.y = grid(location.y, 3000.);
                }
                let id = insert_block(network, kind, location);
                if kind == BlockKind::UserFb {
                    if let Some(block) =
                        network.graph.blocks.iter_mut().find(|block| block.id == id)
                    {
                        block.user_fb = definition;
                    }
                }
                state.project_tool = None;
                state.active = network.id;
                state.select_one(Some((network.id, id)));
                state.inspector = true;
                state.tool = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn project_rename_discards_stale_history_clipboard_and_placement() {
        let mut editor = FbdEditor::default();
        let old = crate::user_fb::tests::pump_diagram(&crate::user_fb::tests::pump_definition());
        editor.undo.push(old.clone());
        editor.redo.push(old.clone());
        editor.pending_history = Some(old.clone());
        editor.clipboard = Some(old.networks[0].graph.blocks[3].clone());
        editor.clipboard_cut = true;
        editor.state.project_tool = Some(crate::user_fb::tests::pump_definition());
        editor.state.tool = Some(BlockKind::UserFb);
        editor.state.select_one(Some((1, 4)));
        let mut renamed = old.clone();
        let definition = renamed.networks[0].graph.blocks[3]
            .user_fb
            .as_mut()
            .unwrap();
        definition.object_name = "NewPump".into();
        definition.type_name = "NewPump".into();
        editor.apply_project_rename(renamed.clone());
        editor.undo_document();
        assert_eq!(editor.document, renamed);
        assert!(
            editor.undo.is_empty() && editor.redo.is_empty() && editor.pending_history.is_none()
        );
        assert!(
            editor.clipboard.is_none()
                && !editor.clipboard_cut
                && editor.state.project_tool.is_none()
                && editor.state.tool.is_none()
        );
        assert_eq!(editor.state.selected, Some((1, 4)));
        assert!(editor.refresh_project_blocks);
    }

    use super::*;
    struct Harness {
        ctx: egui::Context,
        editor: FbdEditor,
        editable: bool,
        dynamic_pt: Vec<String>,
    }
    impl Harness {
        fn new(editable: bool) -> Self {
            let mut test = Self {
                ctx: egui::Context::default(),
                editor: FbdEditor {
                    tools_id: Some(egui::Id::unique("fbd-harness")),
                    document: Document::demo(),
                    ..Default::default()
                },
                editable,
                dynamic_pt:vec!["ton".into(),"tof".into(),"tp".into()],
            };
            test.frame(vec![]);
            test.frame(vec![]);
            test
        }
        fn frame(&mut self, events: Vec<egui::Event>) {
            self.modified_frame(events, egui::Modifiers::NONE);
        }
        fn modified_frame(&mut self, events: Vec<egui::Event>, held: egui::Modifiers) {
            let caps = crate::objects::offline_capabilities();
            let _ = procerion_ui::preview::run(&self.ctx, 
                {
                let modifiers = if held != egui::Modifiers::NONE { held } else { events.iter().find_map(|event| match event {
                        egui::Event::PointerButton { modifiers, .. } | egui::Event::Key { modifiers, .. } => Some(*modifiers),
                        _ => None,
                    }).unwrap_or_default() };
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1600., 1400.))),
                    events: procerion_ui::preview::held(modifiers, events),
                    ..Default::default()
                }
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        self.editor.show(ui, self.editable, &caps.fbd_blocks, &self.dynamic_pt);
                    });
                },
            );
        }
        fn button(pos: Pos2, pressed: bool) -> egui::Event {
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            }
        }
        fn click(&mut self, pos: Pos2) {
            self.frame(vec![
                egui::Event::PointerMoved(pos),
                Self::button(pos, true),
            ]);
            self.frame(vec![Self::button(pos, false)]);
            self.frame(vec![]);
        }
        /// What a click in the ribbon does.
        fn tool(&mut self, tool: Tool) {
            crate::diagram_tools::ask(&self.ctx, self.editor.tools_id.unwrap(), tool);
            self.frame(vec![]);
            self.frame(vec![]);
        }
        fn drag(&mut self, from: Pos2, to: Pos2) {
            self.frame(vec![
                egui::Event::PointerMoved(from),
                Self::button(from, true),
            ]);
            self.frame(vec![egui::Event::PointerMoved(from + Vec2::new(8., 8.))]);
            self.frame(vec![egui::Event::PointerMoved(to)]);
            self.frame(vec![Self::button(to, false)]);
            self.frame(vec![]);
        }
    }
    #[test]
    fn footer_insertion_is_undoable_and_disabled_in_readonly_view() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            let before = test.editor.document.clone();
            let pos = test.editor.targets["add-network-footer"].center();
            test.click(pos);
            if editable {
                assert_eq!(
                    test.editor.document.networks.len(),
                    before.networks.len() + 1
                );
                test.editor.undo_document();
            }
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn disconnected_input_can_select_int_type_through_properties_and_undo() {
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.wires.clear();
        test.editor.state.select_one(Some((1, 1)));
        test.editor.state.inspector = true;
        test.frame(vec![]);
        test.click(test.editor.targets["signal-type-picker"].center());
        test.click(test.editor.targets["signal-type-INT"].center());
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[0].signal_type,
            crate::fbd_types::SignalType::Int
        );
        test.editor.undo_document();
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[0].signal_type,
            crate::fbd_types::SignalType::Bool
        );
    }

    #[test]
    fn undo_and_redo_clear_selections_that_no_longer_exist() {
        let mut test = Harness::new(true);
        let original = test.editor.document.clone();
        test.editor.undo.push(original.clone());
        let id = test.editor.document.duplicate_network(1).unwrap();
        test.editor.state.active = id;
        test.editor.state.select_one(Some((id, 1)));
        test.editor.state.collapsed.insert(id);
        test.editor.state.pending = Some((id, 1));
        test.editor.state.wire_drag = true;
        test.editor.undo_document();
        assert_eq!(test.editor.document, original);
        assert_eq!(test.editor.state.selected, None);
        assert_eq!(test.editor.state.active, 1);
        assert_eq!(test.editor.state.pending, None);
        assert!(!test.editor.state.wire_drag);
        assert!(!test.editor.state.collapsed.contains(&id));
        test.editor.redo_document();
        assert_eq!(test.editor.document.networks.len(), 3);
        assert_eq!(test.editor.state.selected, None);
    }
    #[test]
    fn ctrl_d_duplicates_without_replacing_clipboard_or_move_mode() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        let clipboard = test.editor.document.networks[0].graph.blocks[0].clone();
        test.editor.clipboard = Some(clipboard.clone());
        test.editor.clipboard_cut = true;
        test.frame(vec![egui::Event::Key {
            key: egui::Key::D,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[3].kind,
            BlockKind::Not
        );
        assert_eq!(test.editor.clipboard, Some(clipboard));
        assert!(test.editor.clipboard_cut);
    }
    #[test]
    fn context_duplicate_preserves_clipboard_and_can_be_undone() {
        let mut test = Harness::new(true);
        let clipboard = test.editor.document.networks[0].graph.blocks[0].clone();
        test.editor.clipboard = Some(clipboard.clone());
        let before = test.editor.document.clone();
        let point = test.editor.targets["block-1-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["block-duplicate-1-2"].center());
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[3].kind,
            BlockKind::Not
        );
        assert_eq!(test.editor.clipboard, Some(clipboard));
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn f2_renames_selected_network_and_supports_undo() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["network-title-1"].center());
        let before = test.editor.document.clone();
        test.frame(vec![egui::Event::Key {
            key: egui::Key::F2,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        test.frame(vec![egui::Event::Text("Renamed".into())]);
        assert!(test.editor.document.networks[0].name.contains("Renamed"));
        assert_eq!(
            test.editor.document.networks[0].graph,
            before.networks[0].graph
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn opening_another_diagram_clears_move_mode_and_stale_view_selection() {
        let mut test = Harness::new(true);
        let mut block = test.editor.document.networks[0].graph.blocks[2].clone();
        block.binding = "Lamp".into();
        test.editor.clipboard = Some(block);
        test.editor.clipboard_cut = true;
        test.editor.find_open = true;
        test.editor.find_network = Some(2);
        test.editor.references_open = true;
        test.editor.state.collapsed.insert(1);
        test.editor.replace_diagram(Document::default());
        assert!(!test.editor.clipboard_cut);
        assert!(!test.editor.find_open);
        assert_eq!(test.editor.find_network, None);
        assert!(!test.editor.references_open);
        assert!(test.editor.state.collapsed.is_empty());
        test.editor.paste_clipboard(1);
        assert!(test.editor.document.networks[0].graph.blocks[0]
            .binding
            .is_empty());
    }
    #[test]
    fn network_context_paste_uses_clicked_network_and_supports_undo() {
        let mut test = Harness::new(true);
        test.editor.clipboard = Some(test.editor.document.networks[0].graph.blocks[1].clone());
        test.editor.state.active = 1;
        let before = test.editor.document.clone();
        let point = test.editor.targets["network-title-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["network-paste-2"].center());
        assert_eq!(test.editor.document.networks[0], before.networks[0]);
        assert_eq!(test.editor.document.networks[1].graph.blocks.len(), 4);
        assert_eq!(test.editor.state.active, 2);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn block_context_menu_cuts_clicked_block_and_undo_restores_it() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["block-1-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["block-cut-1-2"].center());
        assert_eq!(
            test.editor.clipboard.as_ref(),
            Some(&before.networks[0].graph.blocks[1])
        );
        assert!(test.editor.clipboard_cut);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 2);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        assert!(!test.editor.clipboard_cut);
    }
    #[test]
    fn first_paste_after_cut_preserves_binding_and_later_pastes_are_copies() {
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.blocks[2].binding = "Lamp".into();
        test.click(test.editor.targets["block-1-3"].center());
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        test.frame(vec![key(egui::Key::X)]);
        assert!(test.editor.clipboard_cut);
        test.editor.state.active = 2;
        test.frame(vec![key(egui::Key::V)]);
        let moved = &test.editor.document.networks[1].graph.blocks[3];
        assert_eq!(moved.name, "Lamp copy"); // The destination already has a block named Lamp.
        assert_eq!(moved.binding, "Lamp");
        assert!(!test.editor.clipboard_cut);
        test.frame(vec![key(egui::Key::V)]);
        assert!(test.editor.document.networks[1].graph.blocks[4]
            .binding
            .is_empty());
        test.editor.undo_document();
        assert!(!test.editor.clipboard_cut);
    }
    #[test]
    fn cut_and_paste_between_networks_preserves_block_and_supports_undo() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        let before = test.editor.document.clone();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        test.frame(vec![key(egui::Key::X)]);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 2);
        assert!(test.editor.document.networks[0].graph.wires.is_empty());
        assert_eq!(
            test.editor.clipboard.as_ref().unwrap(),
            &before.networks[0].graph.blocks[1]
        );
        test.editor.state.active = 2;
        test.frame(vec![key(egui::Key::V)]);
        assert_eq!(test.editor.document.networks[1].graph.blocks.len(), 4);
        assert_eq!(
            test.editor.document.networks[1].graph.blocks[3].kind,
            BlockKind::Not
        );
        test.editor.undo_document();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        let mut readonly = Harness::new(false);
        readonly.click(readonly.editor.targets["block-1-2"].center());
        let original = readonly.editor.document.clone();
        readonly.frame(vec![key(egui::Key::X)]);
        assert_eq!(readonly.editor.document, original);
    }
    #[test]
    fn block_search_network_filter_uses_ids_and_recovers_after_removal() {
        let mut test = Harness::new(false);
        test.editor.document.networks[1].name = test.editor.document.networks[0].name.clone();
        test.editor.find_open = true;
        test.editor.find_network = Some(2);
        test.frame(vec![]);
        assert!(!test.editor.targets.contains_key("find-block-1-1"));
        assert!(test.editor.targets.contains_key("find-block-2-1"));
        test.editor.find_unconnected = true;
        test.frame(vec![]);
        assert!(!test.editor.targets.contains_key("find-block-2-1"));
        assert!(test.editor.targets.contains_key("find-block-2-2"));
        test.editor.document.remove_network(2);
        test.frame(vec![]);
        assert_eq!(test.editor.find_network, None);
    }
    #[test]
    fn snapping_network_moves_only_positions_and_can_be_undone() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["network-title-1"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["network-snap-1"].center());
        let mut expected = before.clone();
        for block in &mut expected.networks[0].graph.blocks {
            block.x = grid(block.x, 4000.);
            block.y = grid(block.y, 3000.);
        }
        assert_eq!(test.editor.document, expected);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn variable_reference_filters_distinguish_access_and_enabled_networks() {
        let mut test = Harness::new(false);
        test.editor.document.networks[0].graph.blocks[0].binding = "Lamp".into();
        test.editor.document.networks[1].graph.blocks[2].binding = "Lamp".into();
        test.editor.document.networks[1].enabled = false;
        test.editor.reference_variable = "Lamp".into();
        test.editor.references_open = true;
        test.editor.reference_access = 1;
        let before = test.editor.document.clone();
        test.frame(vec![]);
        assert!(test.editor.targets.contains_key("reference-1-1"));
        assert!(!test.editor.targets.contains_key("reference-2-3"));
        test.editor.reference_access = 2;
        test.frame(vec![]);
        assert!(!test.editor.targets.contains_key("reference-1-1"));
        assert!(test.editor.targets.contains_key("reference-2-3"));
        test.editor.reference_enabled_only = true;
        test.frame(vec![]);
        assert!(!test.editor.targets.contains_key("reference-2-3"));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn bound_block_opens_its_own_references_in_readonly_mode() {
        let mut test = Harness::new(false);
        test.editor.document.networks[0].graph.blocks[0].binding = "Enable".into();
        test.editor.document.networks[1].graph.blocks[0].binding = "Other".into();
        test.click(test.editor.targets["block-1-1"].center());
        test.frame(vec![]);
        let before = test.editor.document.clone();
        test.click(test.editor.targets["block-find-references"].center());
        assert!(test.editor.references_open);
        assert_eq!(test.editor.reference_variable, "Enable");
        assert!(test.editor.targets.contains_key("reference-1-1"));
        assert!(!test.editor.targets.contains_key("reference-2-1"));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn reference_warnings_respect_case_and_disabled_networks() {
        let mut test = Harness::new(false);
        test.editor.document.networks[0].graph.blocks[2].binding = "Lamp".into();
        test.editor.document.networks[1].graph.blocks[2].binding = "LAMP".into();
        test.editor.reference_variable = "lamp".into();
        test.editor.references_open = true;
        test.editor.binding_variables = vec!["lamp".into()];
        test.frame(vec![]);
        test.frame(vec![]);
        assert!(test
            .editor
            .targets
            .contains_key("reference-multiple-writers"));
        assert!(!test.editor.targets.contains_key("reference-undeclared"));
        test.editor.document.networks[1].enabled = false;
        test.editor.binding_variables.clear();
        let before = test.editor.document.clone();
        test.frame(vec![]);
        assert!(!test
            .editor
            .targets
            .contains_key("reference-multiple-writers"));
        assert!(test.editor.targets.contains_key("reference-undeclared"));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn variable_references_match_bindings_case_insensitively_and_navigate_readonly() {
        let mut test = Harness::new(false);
        test.editor.document.networks[0].graph.blocks[0].binding = "Lamp".into();
        test.editor.document.networks[1].graph.blocks[2].binding = "LAMP".into();
        test.editor.reference_variable = "lamp".into();
        test.editor.references_open = true;
        let before = test.editor.document.clone();
        test.frame(vec![]);
        test.frame(vec![]);
        assert!(test.editor.targets.contains_key("reference-1-1"));
        assert!(test.editor.targets.contains_key("reference-2-3"));
        assert!(!test.editor.targets.contains_key("reference-1-2"));
        test.click(test.editor.targets["reference-2-3"].center());
        assert_eq!(test.editor.state.selected, Some((2, 3)));
        assert_eq!(test.editor.document, before);
        assert!(!test.editor.references_open);
    }
    #[test]
    fn connection_list_feedback_is_validated_and_undoable() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        test.frame(vec![]);
        let before = test.editor.document.clone();
        let point = test.editor.targets["connection-peer-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["connection-feedback-0"].center());
        let mut expected = before.clone();
        expected.networks[0].graph.wires[0].feedback = true;
        assert_eq!(test.editor.document, expected);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn connection_list_inversion_preserves_wire_flags_and_supports_undo() {
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.wires[0].feedback = true;
        test.click(test.editor.targets["block-1-2"].center());
        test.frame(vec![]);
        let before = test.editor.document.clone();
        let point = test.editor.targets["connection-peer-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["connection-invert-0"].center());
        let mut expected = before.clone();
        expected.networks[0].graph.wires[0].inverted = true;
        assert_eq!(test.editor.document, expected);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn missing_input_markers_are_optional_and_do_not_modify_document() {
        let mut test = Harness::new(false);
        let before = test.editor.document.clone();
        test.tool(Tool::MissingInputs);
        assert!(test.editor.state.show_missing);
        assert!(test.editor.targets.contains_key("missing-marker-2-2-1"));
        assert!(!test.editor.targets.contains_key("missing-marker-1-2-0"));
        test.tool(Tool::MissingInputs);
        assert!(!test.editor.state.show_missing);
        assert!(!test.editor.targets.contains_key("missing-marker-2-2-1"));
        assert_eq!(test.editor.document, before);
        assert!(test.editor.undo.is_empty());
    }
    #[test]
    fn f8_wraps_missing_inputs_in_enabled_networks_without_editing() {
        let mut test = Harness::new(false);
        test.editor.document.networks[0].graph.blocks[1].kind = BlockKind::And;
        test.click(test.editor.targets["block-1-1"].center());
        let before = test.editor.document.clone();
        let key = |modifiers| egui::Event::Key {
            key: egui::Key::F8,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Modifiers::NONE)]);
        assert_eq!(test.editor.state.selected, Some((1, 2)));
        test.frame(vec![key(egui::Modifiers::NONE)]);
        assert_eq!(test.editor.state.selected, Some((2, 2)));
        test.frame(vec![key(egui::Modifiers::NONE)]);
        assert_eq!(test.editor.state.selected, Some((1, 2)));
        test.frame(vec![key(egui::Modifiers::SHIFT)]);
        assert_eq!(test.editor.state.selected, Some((2, 2)));
        assert_eq!(test.editor.document, before);
        test.editor.document.networks[1].enabled = false;
        test.frame(vec![key(egui::Modifiers::NONE)]);
        assert_eq!(test.editor.state.selected, Some((1, 2)));
    }
    #[test]
    fn block_finder_filters_missing_inputs_across_networks_without_editing() {
        let mut test = Harness::new(false);
        let before = test.editor.document.clone();
        test.editor.find_open = true;
        test.frame(vec![]);
        test.frame(vec![]);
        test.click(test.editor.targets["find-unconnected"].center());
        assert!(test.editor.find_unconnected);
        assert!(!test.editor.targets.contains_key("find-block-1-1"));
        assert!(!test.editor.targets.contains_key("find-block-1-2"));
        assert!(test.editor.targets.contains_key("find-block-2-2"));
        test.click(test.editor.targets["find-block-2-2"].center());
        assert_eq!(test.editor.state.selected, Some((2, 2)));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn missing_input_list_tracks_variable_ports_and_feedback_connections() {
        let mut test = Harness::new(false);
        let block = &mut test.editor.document.networks[0].graph.blocks[1];
        block.kind = BlockKind::And;
        block.input_count = 4;
        test.editor.document.networks[0].graph.wires[0].feedback = true;
        test.editor.state.select_one(Some((1, 2)));
        test.editor.state.inspector = true;
        test.frame(vec![]);
        assert!(!test.editor.targets.contains_key("missing-input-1-2-0"));
        for pin in 1..4 {
            assert!(test
                .editor
                .targets
                .contains_key(&format!("missing-input-1-2-{pin}")));
        }
        test.editor.document.networks[0]
            .graph
            .wires
            .retain(|w| w.to != 2);
        test.frame(vec![]);
        assert!(test.editor.targets.contains_key("missing-input-1-2-0"));
    }
    #[test]
    fn connection_list_deletes_only_one_wire_and_supports_undo() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        test.frame(vec![]);
        let before = test.editor.document.clone();
        let point = test.editor.targets["connection-peer-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["connection-delete-0"].center());
        assert_eq!(
            test.editor.document.networks[0].graph.wires,
            before.networks[0].graph.wires[1..]
        );
        assert_eq!(
            test.editor.document.networks[0].graph.blocks,
            before.networks[0].graph.blocks
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn connection_list_navigates_without_modifying_readonly_document() {
        let mut test = Harness::new(false);
        test.click(test.editor.targets["block-1-1"].center());
        let before = test.editor.document.clone();
        test.frame(vec![]);
        test.click(test.editor.targets["connection-peer-0"].center());
        assert_eq!(test.editor.state.selected, Some((1, 2)));
        assert_eq!(test.editor.document, before);
        assert!(test.editor.undo.is_empty());
    }
    #[test]
    fn block_comments_roundtrip_without_changing_compiled_logic() {
        let mut document = Document::default();
        document.networks[0].graph = crate::fbd::Graph::default();
        let original = crate::fbd_compile::to_st(&document, "Main").unwrap();
        document.networks[0].graph.blocks[1].comment = "Safety explanation\nSecond line".into();
        let text = toml::to_string_pretty(&document).unwrap();
        assert_eq!(Document::from_toml(&text).unwrap(), document);
        assert_eq!(
            crate::fbd_compile::to_st(&document, "Main").unwrap(),
            original
        );
        document.networks[0].graph.blocks[1].comment.clear();
        let legacy = toml::to_string_pretty(&document).unwrap();
        assert_eq!(Document::from_toml(&legacy).unwrap(), document);
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        let before = test.editor.document.clone();
        test.click(test.editor.targets["block-comment"].center());
        test.frame(vec![egui::Event::Text("Explanation".into())]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].comment,
            "Explanation"
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn keyboard_network_navigation_uses_document_order_without_editing() {
        let mut test = Harness::new(false);
        test.click(test.editor.targets["block-1-2"].center());
        let before = test.editor.document.clone();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Key::End, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.state.active, 2);
        assert!(test.editor.state.selected.is_none());
        test.frame(vec![key(egui::Key::PageUp, egui::Modifiers::ALT)]);
        assert_eq!(test.editor.state.active, 1);
        test.frame(vec![key(egui::Key::PageDown, egui::Modifiers::ALT)]);
        assert_eq!(test.editor.state.active, 2);
        test.frame(vec![key(egui::Key::PageDown, egui::Modifiers::ALT)]);
        assert_eq!(test.editor.state.active, 2);
        test.frame(vec![key(egui::Key::Home, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.state.active, 1);
        assert_eq!(test.editor.document, before);
        assert!(test.editor.undo.is_empty());
    }
    #[test]
    fn disconnect_block_menu_keeps_blocks_and_undo_restores_all_wires() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["block-1-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["disconnect-block-1-2"].center());
        assert!(test.editor.document.networks[0].graph.wires.is_empty());
        assert_eq!(
            test.editor.document.networks[0].graph.blocks,
            before.networks[0].graph.blocks
        );
        assert_eq!(test.editor.document.networks[1], before.networks[1]);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn f2_focuses_name_of_selected_block_without_changing_document() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.click(test.editor.targets["block-1-2"].center());
            let before = test.editor.document.clone();
            test.frame(vec![egui::Event::Key {
                key: egui::Key::F2,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }]);
            let focused = test.ctx.memory(|m| m.focused());
            if editable {
                assert!(test.editor.state.inspector);
                assert!(focused.is_some_and(|id| test.ctx.memory(|m| m.has_focus(id))));
                assert!(test.editor.targets.contains_key("block-name"));
            } else {
                assert!(!test.editor.state.focus_name);
            }
            assert_eq!(test.editor.document, before);
            test.frame(vec![egui::Event::Text("Renamed".into())]);
            if editable {
                assert!(test.editor.document.networks[0].graph.blocks[1]
                    .name
                    .contains("Renamed"));
                test.editor.undo_document();
            }
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn network_menu_moves_to_bottom_and_undo_restores_order_and_content() {
        let mut test = Harness::new(true);
        test.editor.document.add_network().unwrap();
        test.frame(vec![]);
        let before = test.editor.document.clone();
        let point = test.editor.targets["network-title-1"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["network-bottom-1"].center());
        assert_eq!(test.editor.document.networks[2], before.networks[0]);
        assert_eq!(test.editor.document.networks[0], before.networks[1]);
        assert_eq!(test.editor.document.networks[1], before.networks[2]);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn network_menu_duplicates_clicked_network_and_undo_restores_document() {
        let mut test = Harness::new(true);
        test.editor.state.active = 1;
        let before = test.editor.document.clone();
        let point = test.editor.targets["network-title-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["network-duplicate-2"].center());
        assert_eq!(test.editor.document.networks.len(), 3);
        let copy = &test.editor.document.networks[2];
        assert_eq!(copy.graph, before.networks[1].graph);
        assert_eq!(test.editor.state.active, copy.id);
        assert_ne!(copy.id, before.networks[1].id);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn fold_all_and_expand_all_are_view_only_even_in_readonly_mode() {
        let mut test = Harness::new(false);
        let before = test.editor.document.clone();
        test.tool(Tool::CollapseAll);
        assert_eq!(test.editor.state.collapsed.len(), before.networks.len());
        assert_eq!(test.editor.document, before);
        test.tool(Tool::ExpandAll);
        assert!(test.editor.state.collapsed.is_empty());
        assert_eq!(test.editor.document, before);
        assert!(test.editor.undo.is_empty());
    }
    #[test]
    fn folding_networks_only_changes_view_and_navigation_reopens_them() {
        let mut test = Harness::new(false);
        let before = test.editor.document.clone();
        let height = test.editor.targets["network-1"].height();
        test.click(test.editor.targets["network-fold-1"].center());
        assert!(test.editor.state.collapsed.contains(&1));
        assert!(test.editor.targets["network-1"].height() < height);
        assert_eq!(test.editor.document, before);
        assert!(test.editor.undo.is_empty());
        test.editor.state.reveal_network = Some(1);
        test.frame(vec![]);
        assert!(!test.editor.state.collapsed.contains(&1));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn network_move_buttons_preserve_content_and_support_undo() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        test.click(test.editor.targets["network-move-down-1"].center());
        assert_eq!(test.editor.document.networks[0], before.networks[1]);
        assert_eq!(test.editor.document.networks[1], before.networks[0]);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.frame(vec![]);
        test.click(test.editor.targets["network-move-up-2"].center());
        assert_eq!(test.editor.document.networks[0].id, 2);
        let mut readonly = Harness::new(false);
        let original = readonly.editor.document.clone();
        readonly.click(readonly.editor.targets["network-move-down-1"].center());
        assert_eq!(readonly.editor.document, original);
    }
    #[test]
    fn network_enabled_checkbox_is_undoable_and_does_not_remove_blocks() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        test.click(test.editor.targets["network-enabled-1"].center());
        assert!(!test.editor.document.networks[0].enabled);
        assert_eq!(
            test.editor.document.networks[0].graph,
            before.networks[0].graph
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn block_finder_selects_correct_network_without_editing_document() {
        let mut test = Harness::new(false);
        let before = test.editor.document.clone();
        test.editor.find_open = true;
        test.editor.find_query = "Permit".into();
        test.frame(vec![]);
        test.frame(vec![]);
        let target = test.editor.targets["find-block-2-2"].center();
        test.click(target);
        assert_eq!(test.editor.state.selected, Some((2, 2)));
        assert_eq!(test.editor.state.active, 2);
        assert!(!test.editor.find_open);
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn not_conversion_preserves_values_and_rejects_feedback_changes() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["block-1-2"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["collapse-not-1-2"].center());
        let graph = &test.editor.document.networks[0].graph;
        assert_eq!(graph.blocks.len(), 2);
        assert!(graph.evaluate().unwrap()[&3]);
        assert!(graph.wires[0].inverted);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        for input in [false, true] {
            for output in [false, true] {
                let mut graph = before.networks[0].graph.clone();
                graph.wires[0].inverted = input;
                graph.wires[1].inverted = output;
                let result = graph.evaluate().unwrap()[&3];
                graph.collapse_not(2).unwrap();
                assert_eq!(graph.evaluate().unwrap()[&3], result);
            }
        }
        let mut graph = before.networks[0].graph.clone();
        graph.wires[1].feedback = true;
        let saved = graph.clone();
        assert!(graph.collapse_not(2).is_err());
        assert_eq!(graph, saved);
    }
    #[test]
    fn inserting_not_on_wire_preserves_flags_and_is_undoable() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["wire-1-2-0-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["insert-not-1-2-0"].center());
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        assert!(!test.editor.document.networks[0].graph.evaluate().unwrap()[&3]);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        let network = &mut test.editor.document.networks[0];
        let mut original = network.graph.wires[0].clone();
        original.feedback = true;
        original.inverted = true;
        network.graph.connect(original.clone()).unwrap();
        let id = insert_not(network, &original).unwrap();
        assert!(network
            .graph
            .wires
            .iter()
            .any(|w| w.to == id && w.feedback && w.inverted));
        assert!(network
            .graph
            .wires
            .iter()
            .any(|w| w.from == id && w.to == original.to && !w.feedback && !w.inverted));
    }
    #[test]
    fn wire_menu_inverts_input_and_undo_restores_original() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["wire-1-2-0-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        test.click(test.editor.targets["invert-wire-1-2-0"].center());
        assert!(
            test.editor.document.networks[0]
                .graph
                .wires
                .iter()
                .find(|w| w.to == 2 && w.pin == 0)
                .unwrap()
                .inverted
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn related_function_blocks_keep_parameters_and_connections() {
        for (from, to) in [
            (BlockKind::Ton, BlockKind::Tof),
            (BlockKind::Ctu, BlockKind::Ctd),
            (BlockKind::Sr, BlockKind::Rs),
            (BlockKind::Rising, BlockKind::Falling),
        ] {
            let mut test = Harness::new(true);
            let graph = &mut test.editor.document.networks[0].graph;
            graph.blocks[1].kind = from;
            graph.blocks[1].delay_ms = 2500;
            graph.blocks[1].preset = 42;
            if graph.blocks[1].inputs() == 2 {
                let from=if graph.blocks[1].input_type(1)==Some(crate::fbd_types::SignalType::Time) {
                    let mut input=graph.blocks[0].clone();input.id=graph.blocks.iter().map(|b|b.id).max().unwrap()+1;input.name="Delay".into();input.binding.clear();input.signal_type=crate::fbd_types::SignalType::Time;input.numeric_value="2500".into();input.y=260.;let id=input.id;graph.blocks.push(input);id
                }else{1};
                graph
                    .connect(Wire {
                        from_pin: 0,
                        from,
                        to: 2,
                        pin: 1,
                        feedback: false,
                        inverted: false,
                    })
                    .unwrap();
            }
            test.frame(vec![]);
            test.click(test.editor.targets["block-1-2"].center());
            let before = test.editor.document.clone();
            test.click(test.editor.targets["block-kind-picker"].center());
            test.click(test.editor.targets[&format!("block-kind-{}", to.id())].center());
            let graph = &test.editor.document.networks[0].graph;
            assert_eq!(graph.blocks[1].kind, to);
            assert_eq!(graph.blocks[1].delay_ms, 2500);
            assert_eq!(graph.blocks[1].preset, 42);
            assert_eq!(graph.wires, before.networks[0].graph.wires);
            test.editor.undo_document();
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn changing_logic_type_prunes_removed_inputs_and_undo_restores_wires() {
        let mut test = Harness::new(true);
        let graph = &mut test.editor.document.networks[0].graph;
        graph.blocks[1].kind = BlockKind::And;
        graph
            .connect(Wire {
                from_pin: 0,
                from: 1,
                to: 2,
                pin: 1,
                feedback: false,
                inverted: false,
            })
            .unwrap();
        test.frame(vec![]);
        test.click(test.editor.targets["block-1-2"].center());
        let before = test.editor.document.clone();
        test.click(test.editor.targets["block-kind-picker"].center());
        test.click(test.editor.targets["block-kind-not"].center());
        let graph = &test.editor.document.networks[0].graph;
        assert_eq!(graph.blocks[1].kind, BlockKind::Not);
        assert!(graph.wires.iter().any(|w| w.to == 2 && w.pin == 0));
        assert!(!graph.wires.iter().any(|w| w.to == 2 && w.pin == 1));
        assert!(graph.wires.iter().any(|w| w.from == 2 && w.to == 3));
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn dragging_output_to_input_creates_one_undoable_connection() {
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.wires.clear();
        test.frame(vec![]);
        let before = test.editor.document.clone();
        let from = test.editor.targets["output-1-1"].center();
        let to = test.editor.targets["input-1-2-0"].center();
        test.drag(from, to);
        assert!(test.editor.document.networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.from == 1 && w.to == 2 && w.pin == 0));
        assert!(!test.editor.state.wire_drag);
        assert!(test.editor.state.pending.is_none());
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.drag(from, from + Vec2::new(25., 80.));
        assert_eq!(test.editor.document, before);
        assert!(test.editor.state.pending.is_none());
        test.editable = false;
        test.drag(from, to);
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn arrangement_menu_is_undoable_at_zoom_and_disabled_in_readonly_mode() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.editor.document.networks[0].graph.blocks[1].y = 200.;
            test.editor.state.canvas_zoom = Some(0.5);
            test.frame(vec![]); test.frame(vec![]);
            test.click(test.editor.targets["block-1-1"].center());
            toggle_click(&mut test, 2);
            let before = test.editor.document.clone();
            test.click(test.editor.targets["arrange-selection"].center());
            if editable {
                test.click(test.editor.targets["arrange-top"].center());
                assert_eq!(test.editor.document.networks[0].graph.blocks[1].y, 70.);
                assert_eq!(test.editor.document.networks[0].graph.wires, before.networks[0].graph.wires);
                assert_eq!(test.editor.document.networks[1], before.networks[1]);
                let after = test.editor.document.clone();
                test.frame(vec![group_key(egui::Key::Z, egui::Modifiers::COMMAND)]);
                assert_eq!(test.editor.document, before);
                test.frame(vec![group_key(egui::Key::Z, egui::Modifiers { shift: true, ..egui::Modifiers::COMMAND })]);
                assert_eq!(test.editor.document, after);
                test.editor.undo_document();
            }
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn fit_network_is_view_only_including_readonly_and_reopens_collapsed_network() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.editor.document.networks[0].graph.blocks[2].x = 2400.;
            test.editor.document.networks[0].graph.blocks[2].y = 900.;
            test.editor.state.active = 1;
            test.editor.state.select_one(Some((1, 2)));
            test.editor.state.group = [1, 2].into();
            test.editor.state.collapsed.insert(1);
            test.frame(vec![]);
            let before = test.editor.document.clone();
            let history = test.editor.undo.len();
            let app_zoom = test.ctx.zoom_factor();
            test.click(test.editor.targets["fit-network"].center());
            assert!(test.editor.state.zoom() < 1.);
            assert!(!test.editor.state.collapsed.contains(&1));
            assert_eq!(test.editor.state.selected, Some((1, 2)));
            assert_eq!(test.editor.state.group.len(), 2);
            assert_eq!(test.editor.document, before);
            assert_eq!(test.editor.undo.len(), history);
            assert_eq!(test.ctx.zoom_factor(), app_zoom);
            for _ in 0..30 { test.frame(vec![]); }
            let visible = test.editor.targets["canvas-visible-1"].expand(2.);
            for block in &test.editor.document.networks[0].graph.blocks {
                let header = test.editor.targets[&format!("block-1-{}", block.id)];
                let rect = Rect::from_min_size(header.min, Vec2::new(180., block.height()) * test.editor.state.zoom());
                assert!(visible.contains_rect(rect), "fit should reveal the whole network: {visible:?} / {rect:?}");
            }
        }
    }
    #[test]
    fn fit_zoom_is_bounded_and_handles_empty_networks_and_tall_blocks() {
        let mut document = Document::demo();
        let network = &mut document.networks[0];
        network.graph.blocks[0].kind = BlockKind::And;
        network.graph.blocks[0].input_count = 16;
        let zoom = fit_zoom(network, Vec2::new(600., 300.));
        let bounds = network_bounds(network).unwrap().expand(24.);
        assert!(bounds.width() * zoom <= 600.1);
        assert!(bounds.height() * zoom <= 300.1);
        assert_eq!(fit_zoom(network, Vec2::splat(1.)), 0.25);
        assert_eq!(fit_zoom(network, Vec2::splat(20000.)), 2.);
        network.graph.blocks.clear();
        assert_eq!(fit_zoom(network, Vec2::new(600., 300.)), 1.);
    }
    #[test]
    fn a_diagram_opens_with_its_first_network_in_view_but_readable() {
        let mut document = Document::demo();
        let right = network_bounds(&document.networks[0]).unwrap().right() + 24.;
        assert_eq!(first_zoom(&document.networks, right * 2.), 1.);
        let zoom = first_zoom(&document.networks, right * 0.83);
        assert!((zoom - 0.8).abs() < 0.001, "{zoom}");
        assert_eq!(first_zoom(&document.networks, right * 0.2), 0.6);
        document.networks[0].graph.blocks.clear();
        assert_eq!(first_zoom(&document.networks[..1], 300.), 1.);
    }
    fn set_canvas_zoom(test: &mut Harness, percent: u32) {
        test.click(test.editor.targets["canvas-zoom-picker"].center());
        test.frame(vec![]);
        test.click(test.editor.targets[&format!("canvas-zoom-{percent}")].center());
        test.frame(vec![]);
        test.frame(vec![]);
    }
    #[test]
    fn diagram_zoom_changes_geometry_without_changing_application_or_document() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let header_width = test.editor.targets["block-1-1"].width();
        let toolbar_size = test.editor.targets["canvas-zoom-picker"].size();
        let app_zoom = test.ctx.zoom_factor();
        let history = test.editor.undo.len();
        set_canvas_zoom(&mut test, 50);
        assert!((test.editor.targets["block-1-1"].width() - header_width * 0.5).abs() < 0.1);
        assert_eq!(test.ctx.zoom_factor(), app_zoom);
        assert_eq!(test.editor.targets["canvas-zoom-picker"].size(), toolbar_size);
        assert_eq!(test.editor.document, before);
        assert_eq!(test.editor.undo.len(), history);
        set_canvas_zoom(&mut test, 100);
        assert!((test.editor.targets["block-1-1"].width() - header_width).abs() < 0.1);
    }
    #[test]
    fn zoomed_block_drag_uses_model_units_and_supports_undo() {
        for zoom in [0.5, 2.] {
            let mut test = Harness::new(true);
            test.editor.state.canvas_zoom = Some(zoom);
            test.frame(vec![]); test.frame(vec![]);
            let before = test.editor.document.clone();
            let from = test.editor.targets["block-1-1"].center();
            test.drag(from, from + Vec2::new(40. * zoom, 24. * zoom));
            let block = &test.editor.document.networks[0].graph.blocks[0];
            assert!((block.x - before.networks[0].graph.blocks[0].x - 40.).abs() < 0.1);
            assert!((block.y - before.networks[0].graph.blocks[0].y - 24.).abs() < 0.1);
            test.editor.undo_document();
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn zoomed_ports_connect_and_rectangle_selects_in_screen_coordinates() {
        for zoom in [0.5, 1.5] {
            let mut test = Harness::new(true);
            test.editor.state.canvas_zoom = Some(zoom);
            test.editor.document.networks[0].graph.wires.clear();
            test.frame(vec![]); test.frame(vec![]);
            let from = test.editor.targets["output-1-1"].center();
            let to = test.editor.targets["input-1-2-0"].center();
            test.drag(from, to);
            assert!(test.editor.document.networks[0].graph.wires.iter().any(|w| w.from == 1 && w.to == 2));
            let first = test.editor.targets["block-1-1"];
            let second = test.editor.targets["block-1-2"];
            let bounds = Rect::from_min_max(first.min, second.max + Vec2::new(0., 94. * zoom)).expand(10. * zoom);
            let before = test.editor.document.clone();
            test.drag(bounds.min, bounds.max);
            assert!(test.editor.state.contains(1, 1));
            assert!(test.editor.state.contains(1, 2));
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn zoomed_palette_placement_and_preview_match_model_position() {
        let mut test = Harness::new(true);
        test.editor.state.canvas_zoom = Some(0.5);
        test.frame(vec![]); test.frame(vec![]);
        test.click(test.editor.targets["palette-not"].center());
        let canvas = test.editor.targets["canvas-2"];
        let point = canvas.min + Vec2::new(24., 20.);
        test.frame(vec![egui::Event::PointerMoved(point)]);
        assert!((test.editor.targets["placement-preview"].width() - 90.).abs() < 0.1);
        test.click(point);
        let block = test.editor.document.networks[1].graph.blocks.last().unwrap();
        assert_eq!(block.kind, BlockKind::Not);
        assert!((block.x - 48.).abs() < 0.1);
        assert!((block.y - 40.).abs() < 0.1);
    }
    #[test]
    fn zoomed_context_menu_uses_global_popup_coordinates() {
        let mut test = Harness::new(true);
        test.editor.state.canvas_zoom = Some(0.5);
        test.frame(vec![]); test.frame(vec![]);
        let point = test.editor.targets["block-1-2"].center();
        for pressed in [true, false] {
            test.frame(vec![egui::Event::PointerMoved(point), egui::Event::PointerButton {
                pos: point, button: egui::PointerButton::Secondary, pressed, modifiers: egui::Modifiers::NONE,
            }]);
        }
        test.frame(vec![]);
        let before = test.editor.document.clone();
        test.click(test.editor.targets["block-duplicate-1-2"].center());
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn ctrl_d_duplicates_group_and_wires_without_replacing_either_clipboard() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        toggle_click(&mut test, 2);
        test.frame(vec![group_key(egui::Key::C, egui::Modifiers::COMMAND)]);
        let clipboard = test.editor.clipboard.clone();
        let fragment = test.editor.clipboard_group.clone().unwrap();
        test.editor.clipboard_cut = true;
        test.frame(vec![group_key(egui::Key::A, egui::Modifiers::COMMAND)]);
        let before = test.editor.document.clone();
        test.frame(vec![group_key(egui::Key::D, egui::Modifiers::COMMAND)]);
        let graph = &test.editor.document.networks[0].graph;
        assert_eq!(graph.blocks.len(), 6);
        assert_eq!(graph.wires.len(), 4);
        assert_eq!(&graph.blocks[..3], before.networks[0].graph.blocks.as_slice());
        assert_eq!(test.editor.state.group.len(), 3);
        assert_eq!(test.editor.clipboard, clipboard);
        assert_eq!(test.editor.clipboard_group.as_ref().unwrap().blocks, fragment.blocks);
        assert_eq!(test.editor.clipboard_group.as_ref().unwrap().wires, fragment.wires);
        assert!(test.editor.clipboard_cut);
        let after = test.editor.document.clone();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.editor.redo_document();
        assert_eq!(test.editor.document, after);
    }
    #[test]
    fn duplicate_selection_button_respects_readonly_and_preserves_neighbor_network() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.click(test.editor.targets["block-1-1"].center());
            toggle_click(&mut test, 2);
            let before = test.editor.document.clone();
            test.click(test.editor.targets["duplicate-selection"].center());
            if editable {
                assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 5);
                assert_eq!(test.editor.document.networks[0].graph.wires.len(), 3);
                assert_eq!(test.editor.document.networks[1], before.networks[1]);
                test.editor.undo_document();
            }
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn group_copy_pastes_internal_wires_into_another_network_and_undoes() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        toggle_click(&mut test, 2);
        let before = test.editor.document.clone();
        test.frame(vec![group_key(egui::Key::C, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.clipboard_group.as_ref().unwrap().blocks.len(), 2);
        assert_eq!(test.editor.document, before);
        test.click(test.editor.targets["network-title-2"].center());
        test.frame(vec![egui::Event::Paste("Procerion FBD selection".into())]);
        assert_eq!(test.editor.document.networks[0], before.networks[0]);
        assert_eq!(test.editor.document.networks[1].graph.blocks.len(), 5);
        assert_eq!(test.editor.document.networks[1].graph.wires.len(), before.networks[1].graph.wires.len() + 1);
        assert_eq!(test.editor.state.group.len(), 2);
        let after = test.editor.document.clone();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.editor.redo_document();
        assert_eq!(test.editor.document, after);
    }
    #[test]
    fn group_cut_is_undoable_and_undo_cancels_move_mode() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-2"].center());
        toggle_click(&mut test, 3);
        let before = test.editor.document.clone();
        test.frame(vec![group_key(egui::Key::X, egui::Modifiers::COMMAND)]);
        assert!(test.editor.clipboard_cut);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 1);
        assert!(test.editor.document.networks[0].graph.wires.is_empty());
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        assert!(!test.editor.clipboard_cut);
        test.editor.paste_clipboard(1);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 5);
        let output = test.editor.document.networks[0].graph.blocks.iter().filter(|b| test.editor.state.contains(1, b.id))
            .find(|b| b.kind == BlockKind::Output).unwrap();
        assert!(output.binding.is_empty());
    }
    #[test]
    fn readonly_group_copy_is_available_but_cut_and_paste_do_not_edit() {
        let mut test = Harness::new(false);
        test.click(test.editor.targets["block-1-1"].center());
        toggle_click(&mut test, 2);
        let before = test.editor.document.clone();
        test.frame(vec![group_key(egui::Key::C, egui::Modifiers::COMMAND)]);
        assert!(test.editor.clipboard_group.is_some());
        test.frame(vec![group_key(egui::Key::X, egui::Modifiers::COMMAND)]);
        test.frame(vec![egui::Event::Paste("Procerion FBD selection".into())]);
        assert_eq!(test.editor.document, before);
    }
    fn selection_box(test: &Harness, ids: &[u64]) -> Rect {
        ids.iter().map(|id| {
            let header = test.editor.targets[&format!("block-1-{id}")];
            let block = test.editor.document.networks[0].graph.blocks.iter().find(|b| b.id == *id).unwrap();
            Rect::from_min_size(header.min, Vec2::new(header.width(), block.height()))
        }).fold(Rect::NOTHING, |bounds, rect| bounds.union(rect)).expand(10.)
    }
    #[test]
    fn rectangle_selection_both_directions_is_readonly_and_has_no_history() {
        for editable in [true, false] {
            for reverse in [true, false] {
                let mut test = Harness::new(editable);
                test.click(test.editor.targets["block-1-3"].center());
                let before = test.editor.document.clone();
                let undo_count = test.editor.undo.len();
                let bounds = selection_box(&test, &[1, 2]);
                let (start, end) = if reverse { (bounds.max, bounds.min) } else { (bounds.min, bounds.max) };
                test.drag(start, end);
                assert!(test.editor.state.contains(1, 1));
                assert!(test.editor.state.contains(1, 2));
                assert!(!test.editor.state.contains(1, 3));
                assert!(!test.editor.state.contains(2, 1));
                assert_eq!(test.editor.document, before);
                assert_eq!(test.editor.undo.len(), undo_count);
                assert!(test.editor.state.marquee.is_none());
            }
        }
    }
    #[test]
    fn shift_rectangle_adds_to_selection_and_preserves_active_block() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        let bounds = selection_box(&test, &[2]);
        let before = test.editor.document.clone();
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::SHIFT,
        };
        test.modified_frame(vec![egui::Event::PointerMoved(bounds.min), pointer(bounds.min, true)], egui::Modifiers::SHIFT);
        test.modified_frame(vec![egui::Event::PointerMoved(bounds.max)], egui::Modifiers::SHIFT);
        test.modified_frame(vec![pointer(bounds.max, false)], egui::Modifiers::SHIFT);
        test.frame(vec![]);
        assert!(test.editor.state.contains(1, 1));
        assert!(test.editor.state.contains(1, 2));
        assert_eq!(test.editor.state.selected, Some((1, 1)));
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn escape_cancels_rectangle_without_changing_previous_selection() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-3"].center());
        let before = test.editor.document.clone();
        let bounds = selection_box(&test, &[1, 2]);
        test.frame(vec![egui::Event::PointerMoved(bounds.min), Harness::button(bounds.min, true)]);
        test.frame(vec![egui::Event::PointerMoved(bounds.max)]);
        assert!(test.editor.state.marquee.is_some());
        test.frame(vec![group_key(egui::Key::Escape, egui::Modifiers::NONE)]);
        test.frame(vec![Harness::button(bounds.max, false)]);
        assert_eq!(test.editor.state.selected, Some((1, 3)));
        assert!(test.editor.state.marquee.is_none());
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn partial_rectangle_does_not_select_a_block() {
        let mut test = Harness::new(true);
        let bounds = selection_box(&test, &[2]);
        let end = egui::pos2(bounds.center().x, bounds.max.y);
        test.drag(bounds.min, end);
        assert!(test.editor.state.selected.is_none());
        assert!(test.editor.state.group.is_empty());
    }
    fn toggle_click(test: &mut Harness, id: u64) {
        let pos = test.editor.targets[&format!("block-1-{id}")].center();
        for pressed in [true, false] {
            test.frame(vec![egui::Event::PointerMoved(pos), egui::Event::PointerButton {
                pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::CTRL,
            }]);
        }
        test.frame(vec![]);
    }
    fn group_key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
    }
    #[test]
    fn modifier_click_group_moves_with_keyboard_preserves_wires_and_undoes() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        toggle_click(&mut test, 2);
        assert!(test.editor.state.contains(1, 1));
        assert!(test.editor.state.contains(1, 2));
        assert!(!test.editor.state.contains(1, 3));
        toggle_click(&mut test, 1);
        toggle_click(&mut test, 1);
        assert_eq!(test.editor.state.selected, Some((1, 1)));
        let before = test.editor.document.clone();
        test.frame(vec![group_key(egui::Key::ArrowRight, egui::Modifiers::SHIFT)]);
        let graph = &test.editor.document.networks[0].graph;
        for id in [1, 2] {
            let old = before.networks[0].graph.blocks.iter().find(|b| b.id == id).unwrap();
            let new = graph.blocks.iter().find(|b| b.id == id).unwrap();
            assert_eq!(new.x - old.x, 10.);
        }
        assert_eq!(graph.blocks[2], before.networks[0].graph.blocks[2]);
        assert_eq!(graph.wires, before.networks[0].graph.wires);
        let after = test.editor.document.clone();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.editor.redo_document();
        assert_eq!(test.editor.document, after);
        test.click(test.editor.targets["block-1-1"].center());
        toggle_click(&mut test, 2);
        toggle_click(&mut test, 2);
        assert!(test.editor.state.contains(1, 1));
        assert!(!test.editor.state.contains(1, 2));
    }
    #[test]
    fn group_drag_snaps_as_one_change_and_readonly_selection_does_not_move() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.click(test.editor.targets["block-1-1"].center());
            toggle_click(&mut test, 2);
            test.editor.state.snap = true;
            let before = test.editor.document.clone();
            let from = test.editor.targets["block-1-1"].center();
            test.drag(from, from + Vec2::new(35., 31.));
            if editable {
                let a = &test.editor.document.networks[0].graph.blocks;
                let b = &before.networks[0].graph.blocks;
                assert_ne!(a[0].x, b[0].x);
                assert_eq!(a[1].x - a[0].x, b[1].x - b[0].x);
                assert_eq!(a[1].y - a[0].y, b[1].y - b[0].y);
                assert_eq!(a[0].x % 24., 0.);
                assert_eq!(a[0].y % 24., 0.);
                test.editor.undo_document();
            }
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn select_all_delete_is_local_to_active_network_and_undo_restores_wires() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        test.frame(vec![group_key(egui::Key::A, egui::Modifiers::COMMAND)]);
        let before = test.editor.document.clone();
        assert_eq!(test.editor.state.group.len(), before.networks[0].graph.blocks.len());
        test.frame(vec![group_key(egui::Key::Delete, egui::Modifiers::NONE)]);
        assert!(test.editor.document.networks[0].graph.blocks.is_empty());
        assert!(test.editor.document.networks[0].graph.wires.is_empty());
        assert_eq!(test.editor.document.networks[1], before.networks[1]);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn group_translation_clamps_without_compressing_spacing() {
        let mut network = Document::demo().networks.remove(0);
        let before = network.clone();
        let mut state = CanvasState::default();
        state.click_block(network.id, 1, false);
        state.click_block(network.id, 2, true);
        move_selection(&mut network, &state, Vec2::new(-5000., 5000.), false);
        assert_eq!(network.graph.blocks[1].x - network.graph.blocks[0].x,
                   before.graph.blocks[1].x - before.graph.blocks[0].x);
        assert_eq!(network.graph.blocks[1].y - network.graph.blocks[0].y,
                   before.graph.blocks[1].y - before.graph.blocks[0].y);
        assert_eq!(network.graph.blocks[2], before.graph.blocks[2]);
        assert_eq!(network.graph.wires, before.graph.wires);
        for block in &network.graph.blocks { assert!((0. ..=4000.).contains(&block.x) && (0. ..=3000.).contains(&block.y)); }
    }
    #[test]
    fn arrow_keys_move_selected_blocks_with_shift_grid_and_undo() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["block-1-1"].center());
        let before = test.editor.document.clone();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)]);
        assert_eq!(test.editor.document.networks[0].graph.blocks[0].x, 41.);
        test.frame(vec![key(egui::Key::ArrowDown, egui::Modifiers::SHIFT)]);
        assert_eq!(test.editor.document.networks[0].graph.blocks[0].y, 80.);
        test.editor.undo_document();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        test.editor.state.snap = true;
        test.frame(vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)]);
        let block = &test.editor.document.networks[0].graph.blocks[0];
        assert_eq!(block.x % 24., 0.);
        assert_eq!(block.y % 24., 0.);
        let before = test.editor.document.clone();
        test.editable = false;
        test.frame(vec![key(egui::Key::ArrowRight, egui::Modifiers::NONE)]);
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn keyboard_undo_redo_uses_diagram_history_only_with_canvas_focus() {
        let mut test = Harness::new(true);
        let point = test.editor.targets["block-1-1"].center();
        test.click(point);
        let before = test.editor.document.clone();
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Key::D, egui::Modifiers::COMMAND)]);
        let duplicated = test.editor.document.clone();
        test.frame(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.document, before);
        test.frame(vec![key(
            egui::Key::Z,
            egui::Modifiers {
                shift: true,
                ..egui::Modifiers::COMMAND
            },
        )]);
        assert_eq!(test.editor.document, duplicated);
        test.frame(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        test.frame(vec![key(egui::Key::Y, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.document, duplicated);
        test.ctx
            .memory_mut(|m| m.request_focus(egui::Id::unique("property-field")));
        test.frame(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.document, duplicated);
    }
    #[test]
    fn canvas_shortcuts_duplicate_delete_and_respect_other_focus() {
        let mut test = Harness::new(true);
        let position = test.editor.targets["block-1-1"].center();
        test.click(position);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Key::D, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        test.frame(vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 3);
        test.editor.undo_document();
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 4);
        let before = test.editor.document.clone();
        test.ctx
            .memory_mut(|m| m.request_focus(egui::Id::unique("other-editor")));
        test.frame(vec![key(egui::Key::D, egui::Modifiers::COMMAND)]);
        assert_eq!(test.editor.document, before);
        test.editable = false;
        test.click(position);
        test.frame(vec![key(egui::Key::Delete, egui::Modifiers::NONE)]);
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn dragged_blocks_snap_on_release_as_one_undoable_change() {
        let mut test = Harness::new(true);
        test.editor.state.snap = true;
        let before = test.editor.document.clone();
        let from = test.editor.targets["block-1-1"].center();
        test.drag(from, from + Vec2::new(31., 19.));
        let block = &test.editor.document.networks[0].graph.blocks[0];
        assert_eq!(block.x % 24., 0.);
        assert_eq!(block.y % 24., 0.);
        assert_ne!(test.editor.document, before);
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        assert_eq!(grid(4000., 4000.), 3984.);
        assert_eq!(grid(-10., 3000.), 0.);
    }
    #[test]
    fn wire_menu_changes_feedback_and_preserves_history() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["wire-1-2-0-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        let mode = test.editor.targets["feedback-wire-1-2-0"].center();
        test.click(mode);
        assert!(
            test.editor.document.networks[0]
                .graph
                .wires
                .iter()
                .find(|w| w.to == 2 && w.pin == 0)
                .unwrap()
                .feedback
        );
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
        let graph = &mut test.editor.document.networks[0].graph;
        let feedback = Wire {
            from_pin: 0,
            from: 2,
            to: 2,
            pin: 0,
            feedback: true,
            inverted: false,
        };
        graph.connect(feedback.clone()).unwrap();
        let mut invalid = feedback;
        invalid.feedback = false;
        assert!(graph.connect(invalid).is_err());
        assert!(
            graph
                .wires
                .iter()
                .find(|w| w.to == 2 && w.pin == 0)
                .unwrap()
                .feedback
        );
    }
    #[test]
    fn wire_context_menu_deletes_connection_and_undo_restores_it() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let point = test.editor.targets["wire-1-2-0-0"].center();
        for pressed in [true, false] {
            test.frame(vec![
                egui::Event::PointerMoved(point),
                egui::Event::PointerButton {
                    pos: point,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]);
        }
        test.frame(vec![]);
        let delete = test.editor.targets["delete-wire-1-2-0"].center();
        test.click(delete);
        assert!(!test.editor.document.networks[0]
            .graph
            .wires
            .iter()
            .any(|w| w.to == 2 && w.pin == 0));
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn dragging_network_handle_changes_order_in_both_directions() {
        let mut test = Harness::new(true);
        let from = test.editor.targets["network-handle-1"].center();
        let target = test.editor.targets["network-2"];
        test.drag(from, egui::pos2(target.center().x, target.bottom() - 10.));
        assert_eq!(test.editor.document.networks[0].id, 2);
        let from = test.editor.targets["network-handle-1"].center();
        let target = test.editor.targets["network-2"];
        test.drag(from, egui::pos2(target.center().x, target.top() + 10.));
        assert_eq!(test.editor.document.networks[0].id, 1);
        test.editor.document.validate().unwrap();
    }
    #[test]
    fn math_palette_creates_int_blocks_in_the_target_network() {
        for kind in [
            BlockKind::Add,
            BlockKind::Sub,
            BlockKind::Mul,
            BlockKind::Div,
        ] {
            let mut test = Harness::new(true);
            let from = test.editor.targets[&format!("palette-{}", kind.id())].center();
            let to = test.editor.targets["canvas-2"].min + Vec2::new(30., 25.);
            test.drag(from, to);
            let block = test.editor.document.networks[1]
                .graph
                .blocks
                .last()
                .unwrap();
            assert_eq!(block.kind, kind);
            assert_eq!(block.signal_type, crate::fbd_types::SignalType::Int);
            assert_eq!(block.inputs(), 2);
            test.editor.document.validate().unwrap();
        }
    }
    #[test]
    fn comparison_palette_creates_int_to_bool_blocks() {
        for kind in [
            BlockKind::Eq,
            BlockKind::Ne,
            BlockKind::Lt,
            BlockKind::Le,
            BlockKind::Gt,
            BlockKind::Ge,
        ] {
            let mut test = Harness::new(true);
            let from = test.editor.targets[&format!("palette-{}", kind.id())].center();
            let to = test.editor.targets["canvas-2"].min + Vec2::new(30., 25.);
            test.drag(from, to);
            let block = test.editor.document.networks[1]
                .graph
                .blocks
                .last()
                .unwrap();
            assert_eq!(block.kind, kind);
            assert_eq!(block.input_type(0), Some(crate::fbd_types::SignalType::Int));
            assert_eq!(
                block.output_type(),
                Some(crate::fbd_types::SignalType::Bool)
            );
            test.editor.document.validate().unwrap();
        }
    }

    #[test]
    fn expanded_execute_edits_same_source_and_retains_undo_on_return() {
        let mut test = Harness::new(true);
        let block = &mut test.editor.document.networks[0].graph.blocks[1];
        block.kind = BlockKind::Execute;
        block.execute_code = "Count := 1;".into();
        assert!(test.editor.reveal_execute(1, 2, 9..10));
        test.frame(vec![]);
        test.click(test.editor.targets["execute-expand"].center());
        assert_eq!(test.editor.execute_expanded, Some((1, 2)));
        assert!(test.editor.reveal_execute(1, 2, 9..10));
        test.frame(vec![]);
        test.frame(vec![egui::Event::Text("2".into())]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "Count := 2;"
        );
        test.click(test.editor.targets["execute-close"].center());
        assert!(test.editor.execute_expanded.is_none());
        test.click(test.editor.targets["execute-code"].center());
        test.frame(vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "Count := 1;"
        );
    }

    #[test]
    fn execute_enter_indents_and_tab_edits_are_undoable_in_the_code_field() {
        let mut test = Harness::new(true);
        let source = "IF TRUE THEN";
        let block = &mut test.editor.document.networks[0].graph.blocks[1];
        block.kind = BlockKind::Execute;
        block.execute_code = source.into();
        assert!(test.editor.reveal_execute(1, 2, source.len()..source.len()));
        test.frame(vec![]);
        let key = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        test.frame(vec![key(egui::Key::Enter, egui::Modifiers::NONE)]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "IF TRUE THEN\n    "
        );
        test.frame(vec![key(egui::Key::Tab, egui::Modifiers::NONE)]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "IF TRUE THEN\n        "
        );
        test.frame(vec![key(egui::Key::Tab, egui::Modifiers::SHIFT)]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "IF TRUE THEN\n    "
        );
        test.frame(vec![key(egui::Key::Z, egui::Modifiers::COMMAND)]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "IF TRUE THEN\n        "
        );
    }

    #[test]
    fn execute_diagnostic_focuses_and_selects_local_identifier() {
        let mut test = Harness::new(true);
        let block = &mut test.editor.document.networks[0].graph.blocks[1];
        block.kind = BlockKind::Execute;
        block.execute_code = "First := 1;\nSecond := 2;".into();
        let start = block.execute_code.find("Second").unwrap();
        assert!(test.editor.reveal_execute(1, 2, start..start + 6));
        test.frame(vec![]);
        test.frame(vec![]);
        assert!(test.editor.targets.contains_key("execute-code"));
        test.frame(vec![egui::Event::Text("Other".into())]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[1].execute_code,
            "First := 1;\nOther := 2;"
        );
    }

    #[test]
    fn selected_conversion_follows_pointer_without_editing_until_placement() {
        let mut test = Harness::new(true);
        test.click(test.editor.targets["conversion-menu"].center());
        test.click(test.editor.targets["conversion-place"].center());
        let before = toml::to_string(&test.editor.document).unwrap();
        let canvas = test.editor.targets["canvas-2"];
        let position = canvas.min + Vec2::new(45., 33.);
        test.frame(vec![egui::Event::PointerMoved(position)]);
        let preview = test.editor.targets["placement-preview"];
        assert_eq!(preview.min, position);
        assert_eq!(toml::to_string(&test.editor.document).unwrap(), before);
        test.click(position);
        let block = test.editor.document.networks[1]
            .graph
            .blocks
            .last()
            .unwrap();
        assert_eq!(block.kind, BlockKind::BoolToInt);
        assert!((block.x - 45.).abs() < 0.1);
        assert!((block.y - 33.).abs() < 0.1);
        assert!(test.editor.state.tool.is_none());
        assert!(!test.editor.targets.contains_key("placement-preview"));
    }

    #[test]
    fn conversion_dialog_filters_type_choices_and_cancel_preserves_diagram() {
        let mut test = Harness::new(true);
        let before = toml::to_string(&test.editor.document).unwrap();
        test.click(test.editor.targets["conversion-menu"].center());
        test.frame(vec![]);
        test.click(test.editor.targets["conversion-source"].center());
        test.frame(vec![]);
        test.click(test.editor.targets["conversion-source-search"].center());
        test.frame(vec![egui::Event::Text("int".into())]);
        test.frame(vec![]);
        test.click(test.editor.targets["conversion-source-INT"].center());
        test.frame(vec![]);
        assert_eq!(
            test.editor.conversion.source,
            crate::fbd_types::SignalType::Int
        );
        assert_eq!(
            test.editor.conversion.target,
            crate::fbd_types::SignalType::Int
        );
        test.click(test.editor.targets["conversion-place"].center());
        assert!(test.editor.conversion.open);
        test.click(test.editor.targets["conversion-cancel"].center());
        assert!(!test.editor.conversion.open);
        assert_eq!(toml::to_string(&test.editor.document).unwrap(), before);
    }

    #[test]
    fn conversion_palette_creates_explicit_opposite_port_types() {
        use crate::fbd_types::SignalType;
        for (kind, input, output) in [
            (BlockKind::BoolToInt, SignalType::Bool, SignalType::Int),
            (BlockKind::IntToBool, SignalType::Int, SignalType::Bool),
            (BlockKind::IntToReal, SignalType::Int, SignalType::Real),
            (BlockKind::RealToInt, SignalType::Real, SignalType::Int),
            (BlockKind::IntToDint, SignalType::Int, SignalType::Dint),
            (BlockKind::DintToInt, SignalType::Dint, SignalType::Int),
            (BlockKind::DintToReal, SignalType::Dint, SignalType::Real),
            (BlockKind::RealToDint, SignalType::Real, SignalType::Dint),
        ] {
            let mut test = Harness::new(true);
            test.click(test.editor.targets["conversion-menu"].center());
            test.frame(vec![]);
            test.editor.conversion.source = input;
            test.editor.conversion.target = output;
            test.frame(vec![]);
            test.click(test.editor.targets["conversion-place"].center());
            test.frame(vec![]);
            let to = test.editor.targets["canvas-2"].min + Vec2::new(30., 25.);
            test.click(to);
            let block = test.editor.document.networks[1]
                .graph
                .blocks
                .last()
                .unwrap();
            assert_eq!(block.kind, kind);
            assert_eq!(block.input_type(0), Some(input));
            assert_eq!(block.output_type(), Some(output));
            test.editor.document.validate().unwrap();
        }
    }

    #[test]
    fn analyzed_project_fb_can_be_dragged_from_palette_with_named_typed_ports() {
        let mut test = Harness::new(true);
        test.editor.project_blocks = vec![crate::user_fb::Definition {
            object_name: "Accumulator".into(),
            type_name: "ACCUMULATOR".into(),
            inputs: vec![
                crate::user_fb::Port {
                    name: "ENABLE".into(),
                    kind: crate::fbd_types::SignalType::Bool,
                },
                crate::user_fb::Port {
                    name: "STEP".into(),
                    kind: crate::fbd_types::SignalType::Int,
                },
            ],
            additional_outputs: vec![],
            bound: vec![],
            output: crate::user_fb::Port {
                name: "TOTAL".into(),
                kind: crate::fbd_types::SignalType::Int,
            },
        }];
        test.frame(vec![]);
        let from = test.editor.targets["project-fb-Accumulator"].center();
        let to = test.editor.targets["canvas-2"].min + Vec2::new(30., 25.);
        test.drag(from, to);
        let block = test.editor.document.networks[1]
            .graph
            .blocks
            .last()
            .unwrap();
        assert_eq!(block.kind, BlockKind::UserFb);
        assert_eq!(block.input_name(0), "ENABLE");
        assert_eq!(block.input_type(1), Some(crate::fbd_types::SignalType::Int));
        assert_eq!(block.output_name(), "TOTAL");
        test.editor.document.validate().unwrap();
    }

    #[test]
    fn palette_drag_inserts_block_in_the_target_network() {
        let mut test = Harness::new(true);
        let from = test.editor.targets["palette-or"].center();
        let to = test.editor.targets["canvas-2"].min + Vec2::new(30., 25.);
        test.drag(from, to);
        assert_eq!(test.editor.document.networks[0].graph.blocks.len(), 3);
        assert_eq!(test.editor.document.networks[1].graph.blocks.len(), 4);
        assert_eq!(
            test.editor.document.networks[1]
                .graph
                .blocks
                .last()
                .unwrap()
                .kind,
            BlockKind::Or
        );
    }
    #[test]
    fn block_can_be_moved_renamed_and_deleted_through_ui() {
        let mut test = Harness::new(true);
        let before = test.editor.document.networks[0].graph.blocks[0].x;
        let from = test.editor.targets["block-1-1"].center();
        test.drag(from, from + Vec2::new(45., 30.));
        assert!(test.editor.document.networks[0].graph.blocks[0].x > before + 30.);
        let name = test.editor.targets["block-name"].center();
        test.click(name);
        test.frame(vec![egui::Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl: true,
                command: true,
                ..Default::default()
            },
        }]);
        test.frame(vec![egui::Event::Text("RenamedInput".into())]);
        assert_eq!(
            test.editor.document.networks[0].graph.blocks[0].name,
            "RenamedInput"
        );
        let delete = test.editor.targets["delete-block"].center();
        let before_delete = test.editor.document.clone();
        test.click(delete);
        let graph = &test.editor.document.networks[0].graph;
        assert!(!graph.blocks.iter().any(|b| b.id == 1));
        assert!(graph.wires.iter().all(|w| w.from != 1 && w.to != 1));
        test.editor.document.validate().unwrap();
        test.editor.undo_document();
        assert_eq!(test.editor.document, before_delete);
        test.editor.redo_document();
        assert!(!test.editor.document.networks[0]
            .graph
            .blocks
            .iter()
            .any(|b| b.id == 1));
    }
    #[test]
    fn readonly_editor_rejects_network_and_palette_drags() {
        let mut test = Harness::new(false);
        let before = toml::to_string(&test.editor.document).unwrap();
        let from = test.editor.targets["network-handle-1"].center();
        let target = test.editor.targets["network-2"];
        test.drag(from, target.center());
        let from = test.editor.targets["palette-or"].center();
        let to = test.editor.targets["canvas-1"].min + Vec2::new(30., 25.);
        test.drag(from, to);
        assert_eq!(toml::to_string(&test.editor.document).unwrap(), before);
    }
    #[test]
    fn ctud_pv_and_secondary_outputs_connect_with_undo_and_readonly_protection() {
        for editable in [true,false] {for (source,target,from,pin,to,input) in [("output-1-9","input-1-2-4",9,0,2,4),("output-1-2-1","input-1-7-0",2,1,7,0),("output-1-2-2","input-1-8-0",2,2,8,0)] {
            let mut test=Harness::new(editable);test.editor.document=crate::fbd_compile::ctud_fixture(true);
            let graph=&mut test.editor.document.networks[0].graph;
            graph.blocks.retain(|b|![4,5,6].contains(&b.id));graph.wires.retain(|w|![4,5,6].contains(&w.from));
            for block in &mut graph.blocks {if block.id==9 {block.y=260.;}else if block.id==7 {block.y=180.;}else if block.id==8 {block.y=260.;}}
            graph.wires.retain(|w|!(w.to==to&&w.pin==input));test.editor.state=CanvasState::default();test.frame(vec![]);test.frame(vec![]);
            assert!(test.editor.targets.contains_key("palette-ctud"));
            let before=test.editor.document.clone();let start=test.editor.targets[source].center();let end=test.editor.targets[target].center();test.click(start);test.click(end);
            if editable {assert!(test.editor.document.networks[0].graph.wires.iter().any(|w|w.from==from&&w.from_pin==pin&&w.to==to&&w.pin==input),"failed {source} to {target}: {}",test.editor.state.message);test.editor.undo_document();assert_eq!(test.editor.document,before);}else{assert_eq!(test.editor.document,before);}
        }}
    }
    #[test]
    fn dynamic_pt_connection_respects_target_readonly_and_undo() {
        for allowed in [false,true] {for editable in [false,true] {
            let mut test=Harness::new(editable);test.dynamic_pt=if allowed {vec!["ton".into()]}else{vec![]};test.editor.document=crate::fbd_compile::dynamic_timer_fixture(BlockKind::Ton);test.editor.document.networks[0].graph.wires.retain(|w|!(w.to==2&&w.pin==1));test.editor.state=CanvasState::default();test.frame(vec![]);test.frame(vec![]);
            let before=test.editor.document.clone();let from=test.editor.targets["output-1-4"].center();let to=test.editor.targets["input-1-2-1"].center();test.click(from);test.click(to);
            if editable && allowed {assert!(test.editor.document.networks[0].graph.wires.iter().any(|w|w.from==4&&w.to==2&&w.pin==1));assert_eq!(test.editor.document.networks[0].graph.blocks[1].delay_ms,1500);
                let wired=test.editor.document.clone();test.click(test.editor.targets["block-1-2"].center());test.click(test.editor.targets["block-kind-picker"].center());test.click(test.editor.targets["block-kind-tof"].center());assert_eq!(test.editor.document,wired,"TON-only dynamic PT support must not permit switching the wired timer to TOF");
                test.editor.undo_document();assert_eq!(test.editor.document,before);}else{assert_eq!(test.editor.document,before);}
        }}
    }
    #[test]
    fn counter_pv_connects_as_int_with_undo_and_readonly_protection() {
        for editable in [true,false] {
            let mut test=Harness::new(editable);test.editor.document=Document::default();
            let graph=&mut test.editor.document.networks[0].graph;*graph=crate::fbd::Graph::default();graph.blocks[1].kind=BlockKind::Ctu;graph.blocks[1].preset=42;
            let mut input=graph.blocks[0].clone();input.id=4;input.name="Limit".into();input.binding="Limit".into();input.signal_type=crate::fbd_types::SignalType::Int;input.y=260.;graph.blocks.push(input);
            graph.wires.push(Wire{from:1,from_pin:0,to:2,pin:1,inverted:false,feedback:false});
            test.editor.state=CanvasState::default();test.frame(vec![]);test.frame(vec![]);
            let source=test.editor.targets["output-1-4"].center();let target=test.editor.targets["input-1-2-2"].center();
            let before=test.editor.document.clone();test.click(source);test.click(target);
            if editable {
                assert!(test.editor.document.networks[0].graph.wires.iter().any(|w|w.from==4&&w.to==2&&w.pin==2));
                assert_eq!(test.editor.document.networks[0].graph.blocks[1].preset,42);
                test.editor.undo_document();assert_eq!(test.editor.document,before);
            } else {assert_eq!(test.editor.document,before);}
        }
    }
    #[test]
    fn second_project_output_connects_independently_and_undo_restores_wire() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            let definition = crate::user_fb::tests::pump_definition();
            test.editor.document = crate::user_fb::tests::pump_diagram(&definition);
            test.editor.document.networks[0]
                .graph
                .wires
                .retain(|w| w.from != 4);
            test.editor.state = CanvasState::default();
            test.frame(vec![]);
            test.frame(vec![]);
            let first = test.editor.targets["output-1-4"].center();
            let second = test.editor.targets["output-1-4-1"].center();
            assert!(second.y > first.y + 20.);
            let target = test.editor.targets["input-1-6-0"].center();
            let before = test.editor.document.clone();
            test.click(second);
            test.click(target);
            if editable {
                let wire = test.editor.document.networks[0]
                    .graph
                    .wires
                    .iter()
                    .find(|w| w.to == 6)
                    .expect("Alarm wire");
                assert_eq!((wire.from, wire.from_pin), (4, 1));
                assert!(!test.editor.document.networks[0]
                    .graph
                    .wires
                    .iter()
                    .any(|w| w.to == 5));
                test.frame(vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                }]);
                assert_eq!(test.editor.document, before);
            } else {
                assert_eq!(test.editor.document, before);
            }
        }
    }
    #[test]
    fn insert_and_collapse_not_preserves_secondary_output_port() {
        let mut document =
            crate::user_fb::tests::pump_diagram(&crate::user_fb::tests::pump_definition());
        let network = &mut document.networks[0];
        let original = network
            .graph
            .wires
            .iter()
            .find(|w| w.from_pin == 1)
            .unwrap()
            .clone();
        let id = insert_not(network, &original).unwrap();
        assert!(network
            .graph
            .wires
            .iter()
            .any(|w| w.from == 4 && w.from_pin == 1 && w.to == id));
        network.graph.collapse_not(id).unwrap();
        let restored = network.graph.wires.iter().find(|w| w.to == 6).unwrap();
        assert_eq!((restored.from, restored.from_pin), (4, 1));
    }
    #[test]
    fn interface_update_preview_applies_as_one_undo_and_preserves_block_identity() {
        let mut test = Harness::new(true);
        let old = crate::user_fb::tests::pump_definition();
        test.editor.document = crate::user_fb::tests::pump_diagram(&old);
        let before = test.editor.document.clone();
        let mut latest = old.clone();
        latest.inputs.swap(0, 2);
        std::mem::swap(&mut latest.output, &mut latest.additional_outputs[0]);
        test.editor.project_blocks = vec![latest.clone()];
        let plan = crate::fb_interface::plan(&before.networks[0], 4, &latest).unwrap();
        let expected = plan.after.clone();
        test.editor.state.select_one(Some((1, 4)));
        test.editor.state.inspector = true;
        test.frame(vec![]);
        test.frame(vec![]);
        let point = test.editor.targets["update-project-interface"].center();
        test.click(point);
        assert!(test.editor.interface_update.is_some());
        assert_eq!(test.editor.document, before);
        let point = test.editor.targets["apply-project-interface"].center();
        test.click(point);
        assert_eq!(test.editor.document.networks[0], expected);
        assert!(test.editor.interface_update.is_none());
        let block = &test.editor.document.networks[0].graph.blocks[3];
        assert_eq!(
            (block.id, block.name.as_str(), block.x, block.y),
            (4, "Pump", 350., 24.)
        );
        test.frame(vec![egui::Event::Key {
            key: egui::Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }]);
        assert_eq!(test.editor.document, before);
    }
    #[test]
    fn interface_preview_blocks_stale_and_readonly_apply_and_cancel_does_not_edit() {
        for stale in [false, true] {
            let mut test = Harness::new(stale);
            let old = crate::user_fb::tests::pump_definition();
            test.editor.document = crate::user_fb::tests::pump_diagram(&old);
            let mut latest = old.clone();
            latest.inputs[1].name = "NewPressure".into();
            test.editor.project_blocks = vec![latest.clone()];
            test.editor.interface_update = Some(
                crate::fb_interface::plan(&test.editor.document.networks[0], 4, &latest).unwrap(),
            );
            if stale {
                test.editor.document.networks[0].comment = "changed after preview".into();
            }
            let before = test.editor.document.clone();
            test.frame(vec![]);
            test.frame(vec![]);
            let point = test.editor.targets["apply-project-interface"].center();
            test.click(point);
            assert_eq!(test.editor.document, before);
            assert!(test.editor.interface_update.is_some());
            let point = test.editor.targets["cancel-project-interface"].center();
            test.click(point);
            assert!(test.editor.interface_update.is_none());
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn project_refresh_icon_shares_header_row_and_disables_while_busy() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            let before = test.editor.document.clone();
            let header = test.editor.targets["project-blocks-header"];
            let icon = test.editor.targets["refresh-project-blocks"];
            assert!((header.center().y - icon.center().y).abs() < 2.);
            assert!(icon.left() >= header.right());
            test.click(icon.center());
            assert!(test.editor.refresh_project_blocks);
            assert_eq!(test.editor.document, before);
            test.editor.refresh_project_blocks = false;
            test.editor.project_blocks_busy = true;
            test.frame(vec![]);
            let icon = test.editor.targets["refresh-project-blocks"].center();
            test.click(icon);
            assert!(!test.editor.refresh_project_blocks);
            assert_eq!(test.editor.document, before);
        }
    }
    #[test]
    fn real_constant_can_be_edited_in_properties_and_readonly_keeps_value() {
        for editable in [true, false] {
            let mut test = Harness::new(editable);
            test.editor.document =
                crate::user_fb::tests::pump_diagram(&crate::user_fb::tests::pump_definition());
            test.editor.document.networks[0].graph.blocks[1]
                .binding
                .clear();
            test.editor.state.select_one(Some((1, 2)));
            test.editor.state.inspector = true;
            test.frame(vec![]);
            test.frame(vec![]);
            let point = test.editor.targets["numeric-constant"].center();
            test.click(point);
            test.frame(vec![egui::Event::Text("12.5".into())]);
            let block = &test.editor.document.networks[0].graph.blocks[1];
            if editable {
                assert_eq!(block.numeric_value, "12.5");
                assert_eq!(block.constant_literal().unwrap(), "12.5");
            } else {
                assert!(block.numeric_value.is_empty());
            }
        }
    }
    #[test]
    fn disconnected_numeric_blocks_offer_supported_types() {
        for (kind, signal_type) in [
            (BlockKind::Add, crate::fbd_types::SignalType::Real),
            (BlockKind::Lt, crate::fbd_types::SignalType::Real),
            (BlockKind::Gt, crate::fbd_types::SignalType::Dint),
            (BlockKind::Div, crate::fbd_types::SignalType::Dint),
            (BlockKind::Mod, crate::fbd_types::SignalType::Dint),
            (BlockKind::Abs, crate::fbd_types::SignalType::Dint),
            (BlockKind::Add, crate::fbd_types::SignalType::Dint),
            (BlockKind::Sub, crate::fbd_types::SignalType::Dint),
            (BlockKind::Mul, crate::fbd_types::SignalType::Dint),
            (BlockKind::Min, crate::fbd_types::SignalType::Dint),
            (BlockKind::Limit, crate::fbd_types::SignalType::Dint),
            (BlockKind::Max, crate::fbd_types::SignalType::Real),
        ] {
            let mut test = Harness::new(true);
            test.editor.document.networks[0].graph.wires.clear();
            test.editor.document.networks[0].graph.blocks[1].kind = kind;
            test.editor.document.networks[0].graph.blocks[1].signal_type =
                crate::fbd_types::SignalType::Int;
            test.editor.state.select_one(Some((1, 2)));
            test.editor.state.inspector = true;
            test.frame(vec![]);
            test.frame(vec![]);
            let point = test.editor.targets["signal-type-picker"].center();
            test.click(point);
            assert_eq!(
                test.editor.targets.contains_key("signal-type-DINT"),
                kind.numeric_types()
                    .contains(&crate::fbd_types::SignalType::Dint)
            );
            let point =
                test.editor.targets[&format!("signal-type-{}", signal_type.name())].center();
            test.click(point);
            let block = &test.editor.document.networks[0].graph.blocks[1];
            assert_eq!(block.signal_type, signal_type);
            assert!(block.label().ends_with(signal_type.name()));
            assert_eq!(block.input_type(0), Some(signal_type));
            assert_eq!(
                block.output_type(),
                Some(if kind.comparison() {
                    crate::fbd_types::SignalType::Bool
                } else {
                    signal_type
                })
            );
        }
    }
    #[test]
    fn sel_type_picker_keeps_bool_guard_and_types_data_ports() {
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.wires.clear();
        test.editor.document.networks[0].graph.blocks[1].kind = BlockKind::Sel;
        test.editor.state.select_one(Some((1, 2)));
        test.editor.state.inspector = true;
        test.frame(vec![]);
        test.frame(vec![]);
        let point = test.editor.targets["signal-type-picker"].center();
        test.click(point);
        let point = test.editor.targets["signal-type-REAL"].center();
        test.click(point);
        let block = &test.editor.document.networks[0].graph.blocks[1];
        assert_eq!(
            block.input_type(0),
            Some(crate::fbd_types::SignalType::Bool)
        );
        assert_eq!(
            block.input_type(1),
            Some(crate::fbd_types::SignalType::Real)
        );
        assert_eq!(
            block.input_type(2),
            Some(crate::fbd_types::SignalType::Real)
        );
        assert_eq!(
            block.output_type(),
            Some(crate::fbd_types::SignalType::Real)
        );
    }
    #[test]
    fn sqrt_placement_defaults_to_real_and_type_picker_excludes_integers() {
        let block = placement_block(BlockKind::Sqrt, 2, Vec2::ZERO);
        assert_eq!(block.signal_type, crate::fbd_types::SignalType::Real);
        let mut test = Harness::new(true);
        test.editor.document.networks[0].graph.wires.clear();
        test.editor.document.networks[0].graph.blocks[1] = block;
        test.editor.state.select_one(Some((1, 2)));
        test.editor.state.inspector = true;
        test.frame(vec![]);
        test.frame(vec![]);
        let point = test.editor.targets["signal-type-picker"].center();
        test.click(point);
        assert!(test.editor.targets.contains_key("signal-type-REAL"));
        for name in ["BOOL", "INT", "DINT"] {
            assert!(!test
                .editor
                .targets
                .contains_key(&format!("signal-type-{name}")));
        }
    }
    #[test]
    fn a_pin_value_keeps_focus_while_typing_an_undeclared_variable() {
        let mut test = Harness::new(true);
        let network = test.editor.document.networks[1].id;
        test.editor.document.networks[1].graph.wires.retain(|w| w.to != 2 && w.from != 2);
        {
            let port = |name: &str, kind| crate::user_fb::Port { name: name.into(), kind };
            let block = &mut test.editor.document.networks[1].graph.blocks[1];
            block.kind = BlockKind::UserFb;
            block.user_fb = Some(crate::user_fb::Definition {
                object_name: "FB_MPBUS_ADDRESS".into(),
                type_name: "FB_MPBUS_ADDRESS".into(),
                inputs: vec![port("EXECUTE", crate::fbd_types::SignalType::Bool), port("MODE", crate::fbd_types::SignalType::Int)],
                additional_outputs: vec![port("DONE", crate::fbd_types::SignalType::Bool)],
                bound: vec![],
                output: port("BUSY", crate::fbd_types::SignalType::Bool),
            });
            block.input_values.insert("EXECUTE".into(), "Learn".into());
        }
        test.editor.state.select_one(Some((network, 2)));
        test.editor.state.active = network;
        test.editor.state.inspector = true;
        test.frame(vec![]);
        test.frame(vec![]);
        test.click(test.editor.targets["pin-value-in-1"].center());
        test.frame(vec![egui::Event::Text("M".into())]);
        test.frame(vec![]);
        test.frame(vec![egui::Event::Text("ode".into())]);
        let block = &test.editor.document.networks[1].graph.blocks[1];
        assert_eq!(block.input_value(1), Some("Mode"));
    }
    #[test]
    fn a_clicked_wire_is_selected_and_delete_removes_only_it() {
        let mut test = Harness::new(true);
        let before = test.editor.document.clone();
        let target = test.editor.targets.iter().find(|(name, _)| name.starts_with("wire-1-3-0-")).map(|(_, rect)| rect.center()).expect("the wire into the output");
        test.click(target);
        assert_eq!(test.editor.state.selected_wire, Some((1, 3, 0)));
        assert!(test.editor.state.selected.is_none());
        let delete = |pressed| egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        test.frame(vec![delete(true)]);
        test.frame(vec![delete(false)]);
        let graph = &test.editor.document.networks[0].graph;
        assert!(!graph.wires.iter().any(|w| (w.to, w.pin) == (3, 0)));
        assert_eq!(graph.blocks.len(), before.networks[0].graph.blocks.len(), "no block is deleted");
        assert_eq!(graph.wires.len(), before.networks[0].graph.wires.len() - 1);
        assert!(test.editor.state.selected_wire.is_none());
        test.editor.undo_document();
        assert_eq!(test.editor.document, before);
    }

    #[test]
    fn a_bool_out_block_takes_the_type_of_the_pin_it_is_wired_to() {
        for bound in [false, true] {
            let mut test = Harness::new(true);
            {
                let graph = &mut test.editor.document.networks[0].graph;
                graph.blocks[1].kind = BlockKind::BoolToInt;
                graph.wires.retain(|w| w.to != 3);
                graph.blocks[2].binding = if bound { "Lamp".into() } else { String::new() };
            }
            test.frame(vec![]);
            let before = test.editor.document.clone();
            let start = test.editor.targets["output-1-2"].center();
            let end = test.editor.targets["input-1-3-0"].center();
            test.click(start);
            test.click(end);
            if bound {
                // The variable would be lost: asked first, nothing changed yet.
                assert_eq!(test.editor.document, before);
                assert!(test.editor.state.retype.is_some());
                test.click(test.editor.targets["retype-apply"].center());
            }
            let graph = &test.editor.document.networks[0].graph;
            let output = graph.blocks.iter().find(|b| b.id == 3).unwrap();
            assert_eq!(output.signal_type, crate::fbd_types::SignalType::Int, "{}", test.editor.state.message);
            assert!(output.binding.is_empty());
            assert!(graph.wires.iter().any(|w| w.from == 2 && w.to == 3));
            test.editor.document.validate().unwrap();
            test.editor.undo_document();
            assert_eq!(test.editor.document, before);
        }
    }

    #[test]
    fn cancelling_keeps_the_bound_block_and_an_input_follows_only_when_alone() {
        let mut test = Harness::new(true);
        {
            let graph = &mut test.editor.document.networks[0].graph;
            graph.blocks[1].kind = BlockKind::BoolToInt;
            graph.wires.retain(|w| w.to != 3);
            graph.blocks[2].binding = "Lamp".into();
        }
        test.frame(vec![]);
        let before = test.editor.document.clone();
        test.click(test.editor.targets["output-1-2"].center());
        test.click(test.editor.targets["input-1-3-0"].center());
        test.click(test.editor.targets["retype-cancel"].center());
        assert_eq!(test.editor.document, before);
        assert!(test.editor.state.retype.is_none());
        // An IN block with another wire keeps its type; alone, it takes the pin's.
        let mut graph = crate::fbd::Graph::default();
        graph.blocks[1].kind = BlockKind::IntToBool;
        graph.blocks[1].signal_type = crate::fbd_types::SignalType::Int;
        let wire = crate::fbd::Wire { from: 1, from_pin: 0, to: 2, pin: 0, feedback: false, inverted: false };
        graph.wires.retain(|w| w.to != 2);
        assert_eq!(graph.adoption(&wire), Some((1, crate::fbd_types::SignalType::Int)));
        graph.wires.push(crate::fbd::Wire { from: 1, from_pin: 0, to: 3, pin: 0, feedback: false, inverted: false });
        assert_eq!(graph.adoption(&wire), None);
    }
}
