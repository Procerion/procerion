use crate::theme;
use crate::diagram_tools::{Tool, Tools};
use eframe::egui::{self, pos2, vec2, Color32, Rect, RichText, Stroke};
use plc_studio::visu_design::{
    ButtonAlignment, ButtonMargins, ButtonPosition, Canvas, CommandKind, DataRow, Design, ImageData,
    ImageFit, Input, Kind, Limits, LoginPolicy, PanelAction, Preset, RailLayout, Role, Severity, Target, Widget,
    ENERGY_BRANCHES, MAX_DATA_ROWS, MAX_PRESETS, MAX_SAMPLE_CHARS, MAX_WIDGETS,
};
use plc_studio::visu_image::MAX_DESIGN_IMAGE_CHARS;
use plc_studio::visu_native::{
    acknowledge_rect, history_rect,
    action_index_at, action_rect, button_help, free_rail_fits, move_free_button, paint_widget,
    parameter_row_at,
    panel_action, place_free_button, set_rail_layout, AnimatedSample, Colors, SampleSignals,
    SignalSource,
};
use plc_studio::visu_history::{History as LiveHistory, LiveWithHistory};
use plc_studio::hmi_gateway::resolve_command;
use plc_studio::hmi_link::CommandAction;
use plc_studio::visu_design::Command;
use plc_studio::visu_signals::{Signal, Signals};

/// A style colour: the theme's while unticked, otherwise a colour picker. Returns whether
/// it changed.
fn style_color(ui: &mut egui::Ui, label: &str, color: &mut String) -> bool {
    let mut changed = false;
    property_row(ui, crate::i18n::tr(label), |ui| {
        let mut own = !color.is_empty();
        if ui.checkbox(&mut own, "").on_hover_text(crate::i18n::tr("Own colour instead of the theme's")).changed() {
            *color = if own { "#1e90ff".into() } else { String::new() };
            changed = true;
        }
        if own {
            let [r, g, b, a] = plc_studio::visu_design::parse_color(color).unwrap_or([30, 144, 255, 255]);
            let mut picked = egui::Color32::from_rgba_unmultiplied(r, g, b, a);
            if egui::color_picker::color_edit_button_srgba(ui, &mut picked, egui::color_picker::Alpha::Opaque).changed() {
                let [r, g, b, _] = picked.to_array();
                *color = format!("#{r:02x}{g:02x}{b:02x}");
                changed = true;
            }
            ui.weak(color.as_str());
        } else {
            ui.weak(crate::i18n::tr("Theme"));
        }
    });
    changed
}

/// A size in pixels, or the theme's when unticked.
fn optional_size(ui: &mut egui::Ui, size: &mut Option<u32>, max: u32) -> bool {
    let mut changed = false;
    let mut own = size.is_some();
    if ui.checkbox(&mut own, "").changed() {
        *size = own.then_some(if max > 12 { 8 } else { 2 });
        changed = true;
    }
    if let Some(value) = size {
        changed |= ui.add(egui::DragValue::new(value).range(0..=max).suffix(" px")).changed();
    } else {
        ui.weak(crate::i18n::tr("Theme"));
    }
    changed
}

/// Units offered beside the free text, since ° and ³ are not on every keyboard.
const COMMON_UNITS: &[&str] = &[
    "°C", "°F", "K", "%", "%RH", "ppm", "bar", "mbar", "kPa", "Pa", "m³/h", "l/s", "l/min", "m/s",
    "kW", "kWh", "MWh", "W", "V", "A", "Hz", "rpm", "lx", "s", "min", "h",
];

/// What the operator did in the live preview, handled after the canvas is drawn.
enum PreviewAction {
    Press(String),
    Click(Command),
    Entry(String, String, Input),
}

/// Values for the preview from the connected runtime: the values by binding, a status line
/// and whether the values are current.
pub struct LiveData {
    pub values: Signals,
    pub status: String,
    pub current: bool,
    /// Studio is connected to the runtime; otherwise `message` says why, if it knows.
    pub connected: bool,
    pub message: String,
    /// The PLC's alarm history (Studio 0.999.200), when the runtime keeps one and the design
    /// shows PLC alarms; its events only while the preview shows it.
    pub plc_history: Option<plc_studio::visu_alarms::PlcHistory>,
}

/// What the user asked for in the "not connected" prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectRequest {
    /// Connect with the saved connection, as the toolbar's Connect does.
    Now,
    /// Open the runtime connection page.
    Settings,
}

#[derive(Default)]
pub struct Designer {
    /// What the ribbon calls this designer (`diagram_tools`).
    tools_id: Option<egui::Id>,
    selected: Option<usize>,
    preview: bool,
    snap_to_grid: bool,
    hide_margin_guides: bool,
    /// The window with the visualization's operator login (Studio 0.999.273).
    login_window: bool,
    /// The role the preview acts as when the visualization has operator login; none: logged
    /// out (Studio 0.999.274).
    preview_as: Option<Role>,
    zoom: Option<u32>,
    message: String,
    palette_filter: String,
    properties_filter: String,
    icon_filter: String,
    show_layers: bool,
    layers_filter: String,
    layers_scope: LayersScope,
    inspector_tab: InspectorTab,
    inspector_width: Option<f32>,
    active_panel: String,
    panel_id_draft: Option<(usize, String, String)>,
    context_button: Option<(usize, usize)>,
    selected_button: Option<(usize, usize)>,
    moving_button: Option<(usize, usize, egui::Vec2)>,
    cancelled_button_drag: bool,
    title_editor: Option<usize>,
    history: History,
    pending_design: Option<Design>,
    pending_panel_removal: Option<(usize, String)>,
    symbols: Option<(String, crate::visu_symbols::Catalog)>,
    browse: Option<Browse>,
    browse_filter: String,
    analysis_requested: bool,
    /// Name and parameter values of each instance when the design is a template.
    template: Vec<(String, std::collections::BTreeMap<String, String>)>,
    /// The preview shows values from the connected runtime instead of sample data.
    live_wanted: bool,
    /// Studio is connected to a runtime, so a preview that opens shows live data.
    pub connected: bool,
    live: Option<LiveData>,
    /// Recent live values, for Trend widgets bound to a single variable.
    live_history: LiveHistory,
    /// The alarms of the design's alarm lists in the live preview (0.999.144), as the HMI
    /// gateway tracks them.
    alarms: plc_studio::visu_alarms::AlarmTracker,
    /// Alarm changes for the PLC's recordings (text, whether it came), taken by Studio.
    alarm_notes: Vec<(String, bool, bool)>,
    /// The alarms have been read once since live values started: the first read only fills the
    /// list, so alarms already on are not noted again each time the preview goes live.
    alarms_seeded: bool,
    /// Command buttons and operator inputs in the live preview write to the PLC.
    commands_enabled: bool,
    /// The alarm lists of the live preview show the PLC's alarm history (Studio 0.999.200).
    plc_history_shown: bool,
    /// Writes (path, value, secret) waiting for Studio's runtime connection, in order.
    writes: std::collections::VecDeque<(String, String, bool)>,
    /// The momentary button held down in the preview.
    held: Option<String>,
    /// A write waiting for the user to confirm it.
    confirm: Option<(String, String)>,
    /// The value being typed for an operator input: path, title, limits and text.
    entry: Option<(String, String, Input, String)>,
    /// The outcome of the latest preview command, and whether it failed.
    write_status: Option<(String, bool)>,
    /// The paths the project's ST programs assign every cycle, and a fingerprint of the
    /// sources they come from.
    assigned: std::collections::BTreeSet<String>,
    assigned_key: u64,
    /// The recipe definitions on the PLC a parameter list can show (Studio 0.999.242).
    pub recipe_names: Vec<String>,
    /// The "not connected" prompt is open; it opens once each time live data is switched on.
    connect_prompt: bool,
    connect_prompted: bool,
    connecting: bool,
    connect_request: Option<ConnectRequest>,
}

/// The binding a symbol picked in the browser is written to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Browse {
    Widget(usize),
    Row(usize, usize),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InspectorTab {
    #[default]
    Properties,
    Bindings,
    Actions,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum LayersScope {
    #[default]
    All,
    ActivePanel,
    Visible,
    Global,
}

impl LayersScope {
    const ALL: [Self; 4] = [Self::All, Self::ActivePanel, Self::Visible, Self::Global];

    fn label(self) -> &'static str {
        match self {
            Self::All => crate::i18n::tr("All panels"),
            Self::ActivePanel => "Active panel only",
            Self::Visible => "Visible on canvas",
            Self::Global => "Global only",
        }
    }

    fn includes(self, panel: &str, active_panel: &str) -> bool {
        match self {
            Self::All => true,
            Self::ActivePanel => !panel.is_empty() && panel == active_panel,
            Self::Visible => panel.is_empty() || panel == active_panel,
            Self::Global => panel.is_empty(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CanvasCommand {
    Add,
    Duplicate,
    Remove,
    ConfirmRemovePanel,
    Earlier,
    Later,
    Detach,
    SavePreset,
    SelectRail,
}

const HISTORY_LIMIT: usize = 32;
const GRID: u32 = 20;
const PALETTE_WIDTH: f32 = 228.;
const SIDE_MARGIN: f32 = 8.;
const ZOOM_LEVELS: [u32; 6] = [50, 75, 100, 125, 150, 200];
/// The components the ribbon offers.
pub(crate) const QUICK_KINDS: [Kind; 9] = [
    Kind::Text,
    Kind::Button,
    Kind::Numeric,
    Kind::Status,
    Kind::Gauge,
    Kind::Trend,
    Kind::AlarmList,
    Kind::Image,
    Kind::Panel,
];
const CANVAS_FOCUS: &str = "visu-canvas-keyboard";
const PALETTE_GROUPS: [(&str, &[Kind]); 10] = [
    (
        "Basic",
        &[Kind::Text, Kind::Button, Kind::Numeric, Kind::Status, Kind::Parameters, Kind::Image],
    ),
    ("Shapes", &[Kind::Rectangle, Kind::Ellipse, Kind::Line]),
    ("Containers", &[Kind::Panel]),
    ("Navigation", &[Kind::ButtonRail]),
    (
        "Indicators",
        &[
            Kind::Kpi,
            Kind::StatusList,
            Kind::Bar,
            Kind::Progress,
            Kind::Gauge,
            Kind::AlarmList,
            Kind::Table,
        ],
    ),
    (
        "Charts",
        &[Kind::Trend, Kind::BarChart, Kind::DonutChart],
    ),
    (
        "Process",
        &[
            Kind::Tank,
            Kind::Pipe,
            Kind::Pump,
            Kind::Valve,
            Kind::Motor,
        ],
    ),
    (
        "Energy & solar",
        &[
            Kind::EnergyFlow,
            Kind::PvArray,
            Kind::Inverter,
            Kind::Battery,
            Kind::Grid,
            Kind::PowerMeter,
            Kind::Irradiance,
            Kind::Weather,
        ],
    ),
    (
        "Building automation",
        &[
            Kind::HvacZone,
            Kind::Setpoint,
            Kind::AirQuality,
            Kind::Fan,
            Kind::Damper,
            Kind::Climate,
            Kind::Lighting,
        ],
    ),
    (
        "CNC & motion",
        &[
            Kind::Dro,
            Kind::Jog,
            Kind::Knob,
            Kind::Toolpath,
            Kind::VirtualControls,
        ],
    ),
];

#[derive(Default)]
struct History {
    undo: std::collections::VecDeque<Design>,
    redo: Vec<Design>,
    drag_start: Option<Design>,
}

impl History {
    fn record(&mut self, before: Design) {
        if self.undo.len() == HISTORY_LIMIT {
            self.undo.pop_front();
        }
        self.undo.push_back(before);
        self.redo.clear();
    }

    fn cancel_drag(&mut self, current: &mut Design) -> bool {
        let Some(before) = self.drag_start.take() else {
            return false;
        };
        let changed = before != *current;
        *current = before;
        changed
    }

    fn finish_drag(&mut self, current: &Design) {
        if let Some(before) = self.drag_start.take() {
            if before != *current {
                self.record(before);
            }
        }
    }

    fn update(&mut self, before: Design, current: &Design, dragging: bool) {
        if dragging {
            if before != *current && self.drag_start.is_none() {
                self.drag_start = Some(before);
            }
        } else {
            self.finish_drag(&before);
            if before != *current {
                self.record(before);
            }
        }
    }

    fn undo(&mut self, current: &mut Design) -> bool {
        self.finish_drag(current);
        let Some(previous) = self.undo.pop_back() else {
            return false;
        };
        self.redo.push(std::mem::replace(current, previous));
        true
    }

    fn redo(&mut self, current: &mut Design) -> bool {
        self.finish_drag(current);
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo.push_back(std::mem::replace(current, next));
        true
    }
}

/// The designer of the visualization `id`, for the ribbon.
pub(crate) fn tools_id(id: &str) -> egui::Id {
    egui::Id::unique(("visu-designer", id))
}

impl Designer {
    pub fn show(&mut self, ui: &mut egui::Ui, design: &mut Design) -> bool {
        plc_studio::visu_native::set_decimal_comma(design.decimal_comma);
        // Translated rows (PLC alarm messages) in Studio's language.
        plc_studio::visu_native::set_language(crate::i18n::code());
        self.connect_prompt_ui(ui.ctx());
        let colors = Colors::HMI;
        let cancel_button_drag = self.moving_button.is_some()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut reverted = false;
        if cancel_button_drag {
            self.moving_button = None;
            self.cancelled_button_drag = true;
            ui.ctx().stop_dragging();
            reverted = self.history.cancel_drag(design);
        }
        let mut before = design.clone();
        let mut dragging = false;
        let tools_id = self.tools_id.unwrap_or_else(|| egui::Id::unique("visu-designer"));
        let mut tools = Tools::begin(ui.ctx(), tools_id);
        let (mut changed, restored) = self.toolbar(ui, design, &mut tools);
        changed |= reverted;
        if restored {
            // Undo and redo replace the design; they must not be recorded as a new edit.
            before = design.clone();
            self.selected = None;
            self.panel_id_draft = None;
            self.context_button = None;
            self.selected_button = None;
            self.title_editor = None;
            self.pending_panel_removal = None;
        }
        changed |= self.notices(ui, design);
        let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
        if !panels.iter().any(|panel| panel == &self.active_panel) {
            self.active_panel = design.initial_panel().to_owned();
        }
        let mut add = None;
        let (canvas_width, canvas_height) = design.canvas.dimensions();
        ui.add_space(4.);
        let available_width = ui.available_width();
        let viewport_height = (ui.clip_rect().bottom() - ui.cursor().top() - 4.).max(240.);
        let side_inspector = !self.preview && available_width >= 880.;
        let max_inspector_width = (available_width - 700.).clamp(240., 440.);
        let inspector_width = self
            .inspector_width
            .unwrap_or(280.)
            .clamp(240., max_inspector_width);
        let spacing = ui.spacing().item_spacing.x;
        let palette_space = if self.preview {
            0.
        } else {
            PALETTE_WIDTH + 2. * SIDE_MARGIN + 2. + spacing
        };
        let inspector_space = if side_inspector {
            inspector_width + 2. * SIDE_MARGIN + 2. + 8. + 2. * spacing
        } else {
            0.
        };
        let ruler = if self.preview {
            vec2(0., 0.)
        } else {
            vec2(30., 20.)
        };
        let canvas_room = (available_width - palette_space - inspector_space).max(120.);
        let fit = ((canvas_room - ruler.x - 4.) / canvas_width as f32).clamp(0.05, 1.2);
        let zoom = self.zoom.filter(|_| !self.preview);
        let scale = zoom.map_or(fit, |zoom| zoom as f32 / 100.);
        let canvas_view_height = if zoom.is_some() {
            viewport_height.max(200.)
        } else {
            f32::INFINITY
        };
        let side_height = if zoom.is_some() {
            viewport_height
        } else {
            viewport_height.max(canvas_height as f32 * scale + ruler.y)
        } - 2. * SIDE_MARGIN
            - 2.;
        ui.horizontal_top(|ui| {
            if !self.preview {
                side_frame().show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(PALETTE_WIDTH);
                        ui.set_min_height(side_height);
                        tab_strip(
                            ui,
                            &mut self.show_layers,
                            &[(false, "Components"), (true, "Layers")],
                        );
                        ui.add_space(6.);
                        if self.show_layers {
                            changed |= self.layers_list(ui, design, &panels);
                        } else {
                            let (preset, palette_changed) = self.components(ui, design);
                            add = preset;
                            changed |= palette_changed;
                        }
                    });
                });
            }
            ui.vertical(|ui| {
                if !self.preview {
                    changed |= self.canvas_commands(ui, design, &mut tools);
                }
                egui::ScrollArea::both()
                    .id_salt("visu-canvas-scroll")
                    .max_width(canvas_room)
                    .max_height(canvas_view_height)
                    .scroll_source(egui::scroll_area::ScrollSource { drag: egui::scroll_area::DragScroll::Never, ..Default::default() })
                    .show(ui, |ui| {
                        let (board_changed, board_dragging) =
                            self.canvas_board(ui, design, scale, ruler, colors, panels.clone());
                        changed |= board_changed;
                        dragging |= board_dragging;
                    });
            });
            if side_inspector {
                let height = (ui.clip_rect().bottom() - ui.cursor().top()).max(24.);
                let (splitter, response) =
                    ui.allocate_exact_size(vec2(8., height), egui::Sense::click_and_drag());
                let response = response
                    .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                    .on_hover_text(crate::i18n::tr("Drag to resize. Double-click to reset."));
                let color = if response.hovered() || response.dragged() {
                    ui.visuals().widgets.hovered.fg_stroke.color
                } else {
                    ui.visuals().widgets.noninteractive.bg_stroke.color
                };
                ui.painter().vline(
                    splitter.center().x,
                    splitter.y_range(),
                    Stroke::new(1.0_f32, color),
                );
                if response.double_clicked() {
                    self.inspector_width = None;
                    ui.ctx().request_repaint();
                } else if response.dragged() && response.drag_delta().x != 0. {
                    self.inspector_width = Some(
                        (inspector_width - response.drag_delta().x)
                            .clamp(240., max_inspector_width),
                    );
                    ui.ctx().request_repaint();
                }
                side_frame().show(ui, |ui| {
                    ui.vertical(|ui| {
                        ui.set_width(inspector_width);
                        ui.set_min_height(side_height.min(height - 2. * SIDE_MARGIN - 2.));
                        changed |= self.inspector(ui, design);
                    });
                });
            }
        });
        // The components used most, in the ribbon; the palette has them all.
        for kind in QUICK_KINDS {
            if tools.offer(Tool::Component(kind), !self.preview && design.widgets.len() < MAX_WIDGETS) {
                add = Some(new_component(kind));
            }
        }
        tools.end(ui.ctx(), tools_id);
        let canvas = design.canvas;
        if let Some(preset) = add {
            if preset.kind == Kind::Panel {
                match design.create_panel() {
                    Ok(panel) => {
                        if preset != Preset::builtin(Kind::Panel) {
                            design.widgets.last_mut().unwrap().preset = preset;
                        }
                        self.active_panel = panel;
                        self.selected = Some(design.widgets.len() - 1);
                        changed = true;
                    }
                    Err(error) => self.message = error,
                }
            } else {
                let mut widget = Widget::new(preset, design.widgets.len(), canvas);
                if widget.preset.kind == Kind::ButtonRail {
                    widget.x = 20;
                    widget.y = 20;
                    widget.width = 145;
                    widget.height = 280;
                } else if widget.preset.kind != Kind::Button {
                    widget.panel = self.active_panel.clone();
                }
                self.selected = Some(design.widgets.len());
                design.widgets.push(widget);
                changed = true;
            }
        }
        if !self.preview && !side_inspector {
            ui.add_space(6.);
            side_frame().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                changed |= self.inspector(ui, design);
            });
        }
        changed |= self.symbol_browser(ui.ctx(), design);
        // Pipes attached to equipment (or to a pipe moved as a whole) move with it; part of the
        // same edit, so one undo step.
        if !restored && plc_studio::visu_design::follow_connections(&before, design) {
            changed = true;
        }
        self.history.update(before, design, dragging);
        if !ui.input(|input| input.pointer.primary_down()) {
            self.cancelled_button_drag = false;
        }
        changed || restored
    }

    /// One row over the canvas; the other tools are in the ribbon's Visu tab.
    fn toolbar(&mut self, ui: &mut egui::Ui, design: &mut Design, tools: &mut Tools) -> (bool, bool) {
        let mut changed = false;
        let mut restored = false;
        bar_frame().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            // Wraps in a narrow pane (Studio 0.999.275: the status and File were drawn over the
            // preview button).
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.;
                let can_undo = !self.history.undo.is_empty() || self.history.drag_start.is_some();
                if tool_button(ui, "undo-2", crate::i18n::tr("Undo"), can_undo, false).clicked() | tools.offer(Tool::Undo, can_undo) {
                    restored = self.history.undo(design);
                }
                let can_redo = !self.history.redo.is_empty() && self.history.drag_start.is_none();
                if tool_button(ui, "redo-2", crate::i18n::tr("Redo"), can_redo, false).clicked() | tools.offer(Tool::Redo, can_redo) {
                    restored = self.history.redo(design);
                }
                if !self.preview {
                    self.view_controls(ui, design);
                }
                ui.separator();
                let mut preview = self.preview;
                preview ^= icon_text_button(ui, "play", crate::i18n::tr("Preview"), self.preview)
                    .on_hover_text(crate::i18n::tr("Run the panels with sample data"))
                    .clicked();
                tools.toggle(Tool::PreviewHmi, true, &mut preview);
                if preview != self.preview {
                    self.preview = preview;
                    if self.preview {
                        self.active_panel = design.initial_panel().to_owned();
                        // A connected program is what the user wants to see (0.999.389).
                        self.live_wanted |= self.connected && !plc_studio::hmi_gateway::bound_paths(design).is_empty();
                    }
                }
                tools.toggle(Tool::LiveData, self.preview, &mut self.live_wanted);
                if self.preview {
                    ui.checkbox(&mut self.live_wanted, crate::i18n::tr("Live data"))
                        .on_hover_text(Tool::LiveData.hint());
                }
                if self.preview && design.login.is_some() {
                    let shown = |role: Option<Role>| match role {
                        None => crate::i18n::tr("Logged out"),
                        Some(role) => crate::runtime_users::level_text(role),
                    };
                    egui::ComboBox::from_id_salt("visu-preview-as")
                        .selected_text(format!("{} {}", crate::i18n::tr("Preview as"), shown(self.preview_as)))
                        .show_ui(ui, |ui| {
                            for option in std::iter::once(None).chain(Role::ALL.map(Some)) {
                                ui.selectable_value(&mut self.preview_as, option, shown(option));
                            }
                        })
                        .response
                        .on_hover_text(crate::i18n::tr(
                            "The preview shows the pages and lets through the writes this login would get on a panel.",
                        ));
                }
                if self.preview && self.live_wanted {
                    ui.checkbox(
                        &mut self.commands_enabled,
                        RichText::new(crate::i18n::tr("Commands write to the PLC")).color(theme::warning()),
                    )
                    .on_hover_text(crate::i18n::tr(
                        "Buttons and operator inputs in the preview write to the connected runtime, once (not forced), and each write is logged in the project's audit log. Make sure it is safe for the plant.",
                    ));
                }
                if ui.available_size_before_wrap().x < 200. {
                    ui.end_row();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some((message, failed)) = self.write_status.as_ref().filter(|_| self.preview) {
                        let color = if *failed { theme::error() } else { theme::muted() };
                        ui.label(RichText::new(message).small().color(color));
                    }
                    match self.live.as_ref().filter(|_| self.preview && self.live_wanted) {
                        Some(live) => {
                            let color = if live.current { theme::success() } else { theme::warning() };
                            ui.label(RichText::new(&live.status).small().color(color))
                                .on_hover_text(crate::i18n::tr("Operator commands are inactive in the preview."));
                        }
                        None => {
                            ui.label(RichText::new(crate::i18n::tr("Sample data")).small().color(theme::muted()))
                                .on_hover_text(crate::i18n::tr("Runtime bindings and operator commands are inactive."));
                        }
                    }
                });
            });
        });
        tools.toggle(Tool::OperatorLogin, true, &mut self.login_window);
        if self.login_window {
            let mut open = true;
            egui::Window::new(crate::i18n::tr("Operator login"))
                .id(egui::Id::unique("visu-login-window"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
                    changed |= login_settings(ui, &mut design.login, &panels);
                });
            self.login_window = open;
        }
        tools.toggle(Tool::Snap, !self.preview, &mut self.snap_to_grid);
        let mut guides = !self.hide_margin_guides;
        tools.toggle(Tool::MarginGuides, !self.preview, &mut guides);
        self.hide_margin_guides = !guides;
        let mut layers = self.show_layers;
        tools.toggle(Tool::Layers, !self.preview, &mut layers);
        self.show_layers = layers;
        for menu in [Tool::ScreenSize, Tool::StartPage, Tool::VisuTarget, Tool::DecimalSign] {
            tools.offer(menu, true);
        }
        changed |= self.files(design, tools);
        (changed, restored)
    }

    /// The ribbon's menus for the settings of the whole visualization.
    pub(crate) fn settings_menu(&mut self, ui: &mut egui::Ui, tool: Tool, design: &mut Design) {
        let before = design.clone();
        match tool {
            Tool::ScreenSize => {
                let mut canvas = design.canvas;
                for option in Canvas::ALL {
                    ui.selectable_value(&mut canvas, option, crate::i18n::tr(option.label()));
                }
                if canvas != design.canvas {
                    design.set_canvas(canvas);
                }
            }
            Tool::StartPage => {
                let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
                ui.selectable_value(&mut design.start_panel, String::new(), crate::i18n::tr("First panel"));
                for panel in panels {
                    ui.selectable_value(&mut design.start_panel, panel.clone(), panel);
                }
            }
            Tool::VisuTarget => {
                for (target, label) in [(Target::Web, "Web"), (Target::NativeRust, "Native Rust")] {
                    ui.selectable_value(&mut design.target, target, label);
                }
            }
            Tool::DecimalSign => {
                ui.selectable_value(&mut design.decimal_comma, false, crate::i18n::tr("17.9 (decimal point)"));
                ui.selectable_value(&mut design.decimal_comma, true, crate::i18n::tr("17,9 (decimal comma)"));
            }
            _ => {}
        }
        if before != *design {
            // Chosen outside `show`, so it is one undo step of its own.
            self.history.finish_drag(&before);
            self.history.record(before);
            procerion_ui::menu::close(ui);
        }
    }

    fn files(&mut self, design: &mut Design, tools: &mut Tools) -> bool {
        let mut changed = false;
        if tools.offer(Tool::ImportDesign, !self.preview) {
            if let Some(path) = rfd::FileDialog::new().add_filter("Visu design", &["json"]).pick_file() {
                match Design::read_json(&path) {
                    Ok(imported) => {
                        self.pending_design = Some(imported);
                        self.message.clear();
                    }
                    Err(error) => {
                        self.pending_design = None;
                        self.message = format!("Could not import design: {error}");
                    }
                }
            }
        }
        if tools.offer(Tool::ExportDesign, true) {
            save_export(&mut self.message, "visu-design.json", || design.export_json());
        }
        if tools.offer(Tool::ExportWeb, design.target == Target::Web) {
            save_export(&mut self.message, "visu-preview.html", || design.export());
        }
        if tools.offer(Tool::ImportPalette, !self.preview) {
            if let Some(path) = rfd::FileDialog::new().add_filter("Visu palette", &["json"]).pick_file() {
                self.message = match std::fs::File::open(path)
                    .map_err(|error| error.to_string())
                    .and_then(|file| design.import_palette(file))
                {
                    Ok(count) => {
                        changed |= count > 0;
                        format!("Imported {count} palette presets")
                    }
                    Err(error) => error,
                };
            }
        }
        if tools.offer(Tool::ExportPalette, !design.palette.is_empty()) {
            save_export(&mut self.message, "visu-palette.json", || design.export_palette());
        }
        changed
    }

    fn notices(&mut self, ui: &mut egui::Ui, design: &mut Design) -> bool {
        let mut changed = false;
        if !self.preview && self.pending_design.is_some() {
            notice(ui, "triangle-exclamation-point", |ui| {
                ui.label(crate::i18n::tr("Replace the current canvas and project palette?"));
                if ui.button(crate::i18n::tr("Replace design")).clicked() {
                    if let Some(imported) = self.pending_design.take() {
                        changed |= *design != imported;
                        *design = imported;
                        self.selected = None;
                        self.message = crate::i18n::tr("Design imported").into();
                    }
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    self.pending_design = None;
                }
            });
        }
        if !self.message.is_empty() {
            let mut dismiss = false;
            notice(ui, "info", |ui| {
                ui.label(&self.message);
                dismiss = tool_button(ui, "x", crate::i18n::tr("Dismiss"), true, false).clicked();
            });
            if dismiss {
                self.message.clear();
            }
        }
        if self.preview {
            return changed;
        }
        let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
        let missing: Vec<_> = design.missing_panel_targets().collect();
        if missing.is_empty() {
            return changed;
        }
        ui.add_space(4.);
        egui::CollapsingHeader::new(
            RichText::new(crate::i18n::format("Missing panel links ({})", &[&(missing.len()).to_string()]))
                .color(ui.visuals().warn_fg_color),
        )
        .id_salt("visu-missing-panel-links")
        .show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(144.).show_rows(
                ui,
                ui.spacing().interact_size.y,
                missing.len(),
                |ui, rows| {
                    for &(owner, button) in &missing[rows] {
                        let widget = &design.widgets[owner];
                        let action = &widget.preset.actions[button];
                        let component = if widget.preset.title.trim().is_empty() {
                            widget.preset.kind.label()
                        } else {
                            widget.preset.title.trim()
                        };
                        let label = if action.label.trim().is_empty() {
                            crate::i18n::format("Button {}", &[&(button + 1).to_string()])
                        } else {
                            action.label.trim().to_owned()
                        };
                        let panel = widget.panel.trim();
                        let location = if panel.is_empty() { crate::i18n::tr("Global") } else { panel };
                        if ui
                            .button(format!(
                                "{location} / {component} / {label} -> {}",
                                action.target.trim()
                            ))
                            .clicked()
                        {
                            if panels.iter().any(|known| known == panel) {
                                self.active_panel = panel.to_owned();
                            }
                            self.selected = Some(owner);
                            self.selected_button = Some((owner, button));
                            self.context_button = None;
                            self.inspector_tab = InspectorTab::Actions;
                        }
                    }
                },
            );
        });
        changed
    }

    fn components(&mut self, ui: &mut egui::Ui, design: &mut Design) -> (Option<Preset>, bool) {
        let mut add = None;
        let mut changed = false;
        search_field(ui, &mut self.palette_filter, crate::i18n::tr("Search components…"));
        ui.add_space(4.);
        let query = self.palette_filter.trim().to_lowercase();
        let searching = !query.is_empty();
        let can_add = design.widgets.len() < MAX_WIDGETS;
        let height = (ui.clip_rect().bottom() - ui.cursor().top() - SIDE_MARGIN).max(200.);
        egui::ScrollArea::vertical()
            .id_salt("visu-components")
            .max_height(height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let mut found = false;
                for (group, kinds) in PALETTE_GROUPS {
                    let matching = kinds
                        .iter()
                        .copied()
                        .filter(|&kind| {
                            palette_matches(
                                &query,
                                &[group, crate::i18n::tr(group), kind.label(), crate::i18n::tr(kind.label()), component_keywords(kind)],
                            )
                        })
                        .collect::<Vec<_>>();
                    if matching.is_empty() {
                        continue;
                    }
                    found = true;
                    if section_header(ui, &format!("visu-palette-{group}"), group, searching) {
                        tile_grid(ui, matching.len(), |ui, slot, size| {
                            let kind = matching[slot];
                            let response = palette_tile(
                                ui,
                                size,
                                component_icon(kind),
                                crate::i18n::tr(component_short_label(kind)),
                                can_add,
                            )
                            .on_hover_text(crate::i18n::tr(kind.label()));
                            if can_add && response.clicked() {
                                add = Some(new_component(kind));
                            }
                        });
                        ui.add_space(4.);
                    }
                }
                let presets = design
                    .palette
                    .iter()
                    .enumerate()
                    .filter(|(_, preset)| {
                        palette_matches(
                            &query,
                            &[&preset.title, &preset.binding, preset.kind.label()],
                        )
                    })
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>();
                if !presets.is_empty() {
                    found = true;
                    let mut remove = None;
                    if section_header(ui, "visu-palette-project", "Project palette", searching) {
                        tile_grid(ui, presets.len(), |ui, slot, size| {
                            let index = presets[slot];
                            let preset = &design.palette[index];
                            let response = palette_tile(
                                ui,
                                size,
                                component_icon(preset.kind),
                                &preset.title,
                                can_add,
                            )
                            .on_hover_text(crate::i18n::format("{} · {}\nRight-click to remove", &[&preset.title.to_string(), (preset.kind.label())]));
                            if can_add && response.clicked() {
                                add = Some(preset.clone());
                            }
                            procerion_ui::menu::context(&response, |ui| {
                                if ui.button(crate::i18n::tr("Remove from palette")).clicked() {
                                    remove = Some(index);
                                    procerion_ui::menu::close(ui);
                                }
                            });
                        });
                    }
                    if let Some(index) = remove {
                        design.palette.remove(index);
                        changed = true;
                    }
                }
                if !found {
                    ui.weak(crate::i18n::tr("No matching components."));
                }
            });
        (add, changed)
    }

    fn layers_list(&mut self, ui: &mut egui::Ui, design: &mut Design, panels: &[String]) -> bool {
        let mut changed = false;
        search_field(ui, &mut self.layers_filter, crate::i18n::tr("Search layers…"));
        ui.add_space(2.);
        egui::ComboBox::from_id_salt("visu-layers-scope")
            .selected_text(crate::i18n::tr(self.layers_scope.label()))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                for scope in LayersScope::ALL {
                    ui.selectable_value(&mut self.layers_scope, scope, crate::i18n::tr(scope.label()));
                }
            });
        ui.add_space(4.);
        let active_panel = self.active_panel.clone();
        let query = self.layers_filter.trim().to_lowercase();
        let mut found = false;
        let mut toggle_lock = None;
        let mut toggle_visibility = None;
        egui::ScrollArea::vertical()
            .id_salt("visu-layers")
            .max_height((ui.clip_rect().bottom() - ui.cursor().top() - SIDE_MARGIN).max(200.))
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for (index, widget) in design.widgets.iter().enumerate().rev() {
                    let panel = widget.panel.trim();
                    if !self.layers_scope.includes(panel, &active_panel)
                        || (self.layers_scope == LayersScope::Visible && widget.hidden) {
                        continue;
                    }

                    let location = if panel.is_empty() { crate::i18n::tr("Global") } else { panel };
                    let kind = crate::i18n::tr(widget.preset.kind.label());
                    let title = widget.preset.title.trim();
                    let fields = [title, kind, location];
                    let direct = palette_matches(&query, &fields);
                    let matches = matching_layer_buttons(&query, widget, fields);
                    let title = if title.is_empty() && widget.preset.kind == Kind::Button {
                        widget.preset.actions.first()
                            .map(|action| action.label.trim())
                            .filter(|label| !label.is_empty())
                            .unwrap_or(kind)
                    } else if title.is_empty() {
                        kind
                    } else {
                        title
                    };
                    let mut row = |ui: &mut egui::Ui, button: Option<usize>, label: String| {
                        found = true;
                        let selected = self.selected == Some(index)
                            && (button.is_none()
                                || self.selected_button == button.map(|button| (index, button)));
                        let action = button.or_else(|| (widget.preset.kind == Kind::Button).then_some(0))
                            .and_then(|button| widget.preset.actions.get(button));
                        let icon = action.and_then(|action| action.icon.as_deref()).or(Some(
                            if button.is_none() || widget.preset.kind == Kind::Button {
                                component_icon(widget.preset.kind)
                            } else {
                                "square-mouse-pointer"
                            },
                        ));
                        let mut help = format!("{label} · {location}");
                        if let Some(target) = action.map(|action| action.target.trim()).filter(|target| !target.is_empty()) {
                            help.push_str("\nOpens panel: ");
                            help.push_str(target);
                        }
                        let component_row = button.is_none() || widget.preset.kind == Kind::Button;
                        let locked = component_row && widget.layout_locked;
                        let can_hide = component_row && widget.preset.kind != Kind::Panel;
                        let make_button = |ui: &mut egui::Ui| {
                            let width = ui.available_width();
                            ui.add(
                                egui::Button::new(&label)
                                    .selected(selected)
                                    .frame(selected)
                                    .truncate()
                                    .min_size(vec2(width, 0.)),
                            )
                        };
                        if widget.hidden {
                            help.push_str("\nHidden in preview and Visu");
                        }
                        let response = if locked || widget.hidden || icon.is_some() {
                            ui.horizontal(|ui| {
                                let height = ui.spacing().interact_size.y;
                                if widget.hidden {
                                    let sense = if can_hide { egui::Sense::click() } else { egui::Sense::hover() };
                                    let (rect, eye) = ui.allocate_exact_size(vec2(15., height), sense);
                                    plc_studio::visu_lucide::paint(ui.painter(), rect, "eye-off", ui.visuals().weak_text_color());
                                    if can_hide && eye.on_hover_text(crate::i18n::tr("Show component")).clicked() {
                                        toggle_visibility = Some(index);
                                    }
                                }
                                if locked {
                                    let (rect, lock) = ui.allocate_exact_size(vec2(15., height), egui::Sense::click());
                                    plc_studio::visu_lucide::paint(ui.painter(), rect, "lock", ui.visuals().weak_text_color());
                                    if lock.on_hover_text(crate::i18n::tr("Unlock position and size")).clicked() {
                                        toggle_lock = Some(index);
                                    }
                                }
                                let icon_response = icon.map(|icon| {
                                    let (rect, response) = ui.allocate_exact_size(vec2(15., height), egui::Sense::click());
                                    plc_studio::visu_lucide::paint(ui.painter(), rect, icon, ui.visuals().text_color());
                                    response
                                });
                                let button = make_button(ui);
                                match icon_response { Some(icon) => icon.union(button), None => button }
                            }).inner
                        } else {
                            make_button(ui)
                        };
                        if component_row {
                            procerion_ui::menu::context(&response, |ui| {
                                if can_hide {
                                    let label = if widget.hidden { crate::i18n::tr("Show component") } else { "Hide component" };
                                    if ui.button(label).clicked() {
                                        toggle_visibility = Some(index);
                                        procerion_ui::menu::close(ui);
                                    }
                                }
                                let label = if locked { crate::i18n::tr("Unlock position and size") } else { crate::i18n::tr("Lock position and size") };
                                if ui.button(label).clicked() {
                                    toggle_lock = Some(index);
                                    procerion_ui::menu::close(ui);
                                }
                            });
                        }
                        if response.on_hover_text(help).clicked() {
                            if panels.iter().any(|key| key == panel) {
                                self.active_panel = panel.to_owned();
                            }
                            self.selected = Some(index);
                            self.selected_button = button.map(|button| (index, button));
                            self.context_button = None;
                            self.inspector_tab = InspectorTab::Properties;
                        }
                    };
                    let is_rail = widget.preset.kind == Kind::ButtonRail;
                    if query.is_empty() && is_rail && !widget.preset.actions.is_empty() {
                        let id = ui.make_persistent_id(("visu-rail-layer", index));
                        egui::collapsing_header::CollapsingState::load_with_default_open(
                            ui.ctx(), id, false,
                        )
                        .show_header(ui, |ui| row(ui, None, title.to_owned()))
                        .body(|ui| {
                            for (button, action) in widget.preset.actions.iter().enumerate() {
                                let label = action.label.trim();
                                let number = button + 1;
                                let label = if label.is_empty() {
                                    crate::i18n::format("Button {}", &[&number.to_string()])
                                } else {
                                    format!("{number} · {label}")
                                };
                                row(ui, Some(button), label);
                            }
                        });
                    } else {
                        if direct {
                            row(ui, None, title.to_owned());
                        }
                        if is_rail || !direct {
                            for button in matches {
                                let label = widget.preset.actions[button].label.trim();
                                let label = if label.is_empty() {
                                    format!("{title} / {}", crate::i18n::format("Button {}", &[&(button + 1).to_string()]))
                                } else {
                                    format!("{title} / {} · {label}", button + 1)
                                };
                                row(ui, Some(button), label);
                            }
                        }
                    }
                }
            });
        if let Some(index) = toggle_lock {
            design.widgets[index].layout_locked = !design.widgets[index].layout_locked;
            changed = true;
        }
        if let Some(index) = toggle_visibility {
            design.widgets[index].hidden = !design.widgets[index].hidden;
            changed = true;
        }
        if !found {
            ui.weak(if design.widgets.is_empty() {
                crate::i18n::tr("No components on the canvas.")
            } else if query.is_empty() {
                crate::i18n::tr("No layers in this view.")
            } else {
                crate::i18n::tr("No matching layers.")
            });
        }
        changed
    }

    /// The variable of the selected component, and of the one under the pointer, on a tag below
    /// it. On every component at once they stood on top of the values (Studio 0.999.346).
    fn paint_bindings(&self, ui: &egui::Ui, board: Rect, design: &Design, scale: f32) {
        let pointer = ui
            .ctx()
            .pointer_hover_pos()
            .filter(|at| board.contains(*at) && ui.clip_rect().contains(*at));
        let bounds = |widget: &Widget| {
            Rect::from_min_size(
                board.min + vec2(widget.x as f32, widget.y as f32) * scale,
                vec2(widget.width as f32, widget.height as f32) * scale,
            )
        };
        let hovered = pointer.and_then(|at| {
            design
                .widgets
                .iter()
                .rposition(|w| !w.hidden && w.visible_in(&self.active_panel) && bounds(w).contains(at))
        });
        for index in [self.selected, hovered.filter(|h| Some(*h) != self.selected)]
            .into_iter()
            .flatten()
        {
            let Some(widget) = design.widgets.get(index).filter(|w| w.visible_in(&self.active_panel)) else {
                continue;
            };
            if widget.preset.binding.is_empty() {
                continue;
            }
            let painter = ui.painter_at(board);
            let galley = painter.layout_no_wrap(
                crate::spelling::shown(&widget.preset.binding),
                egui::FontId::monospace(11.),
                Colors::HMI.text,
            );
            let size = galley.size() + vec2(10., 4.);
            let rect = bounds(widget);
            let mut min = rect.left_bottom() + vec2(0., 3.);
            if min.y + size.y > board.bottom() {
                min.y = rect.top() - size.y - 3.;
            }
            min.x = min.x.min(board.right() - size.x).max(board.left());
            let tag = Rect::from_min_size(min, size);
            painter.rect(
                tag,
                3.,
                Colors::HMI.editor,
                Stroke::new(1.0_f32, if Some(index) == self.selected { Colors::HMI.accent } else { Colors::HMI.border }),
                egui::StrokeKind::Inside,
            );
            painter.galley(tag.min + vec2(5., 2.), galley, Colors::HMI.text);
        }
    }

    fn canvas_board(
        &mut self,
        ui: &mut egui::Ui,
        design: &mut Design,
        scale: f32,
        ruler: egui::Vec2,
        colors: Colors,
        panels: Vec<String>,
    ) -> (bool, bool) {
        let mut changed = false;
        let mut dragging = false;
        let canvas = design.canvas;
        let (canvas_width, canvas_height) = canvas.dimensions();
        let canvas_size = vec2(canvas_width as f32, canvas_height as f32) * scale;
        let (outer, _) = ui.allocate_exact_size(canvas_size + ruler, egui::Sense::hover());
        let board = Rect::from_min_size(outer.min + ruler, canvas_size);
        if !self.preview {
            paint_rulers(ui, outer, board, canvas_width, canvas_height, scale);
        }
        ui.painter().rect_filled(
            board.translate(vec2(0., 3.)).expand(3.),
            8.,
            Color32::from_black_alpha(70),
        );
        let painter = ui.painter_at(board);
        painter.rect_filled(board, 6., colors.editor);
        if !self.preview {
            let grid_line = |value: u32| {
                let color = if value.is_multiple_of(100) {
                    colors.border.gamma_multiply(0.7)
                } else {
                    theme::border().gamma_multiply(0.35)
                };
                Stroke::new(0.5_f32, color)
            };
            for value in (GRID..canvas_width).step_by(GRID as usize) {
                let x = board.left() + value as f32 * scale;
                painter.line_segment(
                    [pos2(x, board.top()), pos2(x, board.bottom())],
                    grid_line(value),
                );
            }
            for value in (GRID..canvas_height).step_by(GRID as usize) {
                let y = board.top() + value as f32 * scale;
                painter.line_segment(
                    [pos2(board.left(), y), pos2(board.right(), y)],
                    grid_line(value),
                );
            }
        }
        ui.painter().rect_stroke(
            board,
            6.,
            Stroke::new(1.0_f32, theme::border()),
            egui::StrokeKind::Outside,
        );
        if design.widgets.is_empty() {
            painter.text(
                board.center(),
                egui::Align2::CENTER_CENTER,
                crate::i18n::tr("Choose a component from the palette"),
                egui::FontId::proportional(15.),
                theme::muted(),
            );
        }
        let bounds = |widget: &Widget| {
            Rect::from_min_size(
                board.min + vec2(widget.x as f32, widget.y as f32) * scale,
                vec2(widget.width as f32, widget.height as f32) * scale,
            )
        };
        let canvas_focus = egui::Id::unique(CANVAS_FOCUS);
        if !self.preview {
            let background = ui.interact(board, canvas_focus, egui::Sense::click());
            // Escape can release egui focus before this frame's widgets are rendered.
            let canvas_had_focus = ui.memory(|memory| {
                memory.has_focus(canvas_focus)
                    || (memory.focused().is_none()
                        && memory.had_focus_last_frame(canvas_focus))
            });
            let escape = canvas_had_focus
                && ui.input_mut(|input| {
                    input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                });
            let selected_child = self.selected
                .and_then(|index| design.widgets.get(index)
                    .and_then(|widget| self.selected_rail_button(index, widget)));
            let clicked_background = background.clicked_by(egui::PointerButton::Primary);
            if escape && selected_child.is_some() && !clicked_background {
                self.select_parent_rail();
                focus_canvas(ui, canvas_focus);
            } else if clicked_background || escape {
                self.selected = None;
                self.selected_button = None;
                self.context_button = None;
                ui.memory_mut(|memory| memory.surrender_focus(canvas_focus));
            }
        }
        if !self.preview && ui.memory(|memory| memory.has_focus(canvas_focus)) {
            focus_canvas(ui, canvas_focus);
            if let Some(index) = self.selected.filter(|&index| index < design.widgets.len())
            {
                let widget = &design.widgets[index];
                if widget.preset.kind == Kind::ButtonRail
                    && !widget.preset.actions.is_empty()
                    && self.selected_rail_button(index, widget).is_none()
                    && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
                {
                    self.selected_button = Some((index, 0));
                    self.context_button = None;
                    self.inspector_tab = InspectorTab::Properties;
                }
                if let Some(button) = self.selected_rail_button(index, widget) {
                    let direction = ui.input_mut(|input| {
                        let next = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::PageDown) as i32;
                        let previous = input.count_and_consume_key(egui::Modifiers::NONE, egui::Key::PageUp) as i32;
                        next - previous
                    });
                    if direction != 0 {
                        let last = widget.preset.actions.len() as i32 - 1;
                        let next = (button as i32 + direction).clamp(0, last) as usize;
                        self.selected_button = Some((index, next));
                        self.context_button = None;
                    }
                }
                let (dx, dy) = ui.input_mut(canvas_arrow_delta);
                if (dx, dy) != (0, 0) {
                    let widget = &mut design.widgets[index];
                    let free_button = self.selected_rail_button(index, widget)
                        .filter(|&button| widget.preset.rail_layout.button_is_free(widget.preset.actions[button].alignment));
                    if let Some(button) = free_button {
                        let rect = bounds(widget);
                        let before = action_rect(widget, rect, button, scale);
                        let origin = (before.min - rect.min) / scale;
                        let position = ButtonPosition {
                            x: (origin.x.round() + dx as f32).clamp(0., widget.width as f32)
                                as u32,
                            y: (origin.y.round() + dy as f32)
                                .clamp(0., widget.height as f32)
                                as u32,
                        };
                        if widget.preset.rail_layout == RailLayout::Free {
                            changed |= move_free_button(widget, button, position);
                        } else {
                        let previous = widget.preset.actions[button].position;
                        widget.preset.actions[button].position = Some(position);
                        if action_rect(widget, rect, button, scale) == before {
                            widget.preset.actions[button].position = previous;
                        } else {
                            changed = true;
                        }
                        }
                    } else if !widget.layout_locked && self.selected_rail_button(index, widget).is_none() {
                        let old = (widget.x, widget.y);
                        widget.move_by(dx, dy, canvas);
                        changed |= old != (widget.x, widget.y);
                    }
                }
            }
        }
        let handle = |rect: Rect| Rect::from_min_max(rect.max - vec2(14., 14.), rect.max);
        let mut button_drop = None;
        let mut menu_action: Option<(usize, usize, Option<String>)> = None;
        let mut next_panel = None;
        let live_values = self
            .live
            .as_ref()
            .filter(|_| self.preview && self.live_wanted)
            .map(|live| live.values.clone());
        let live_history = self.live_history.clone();
        // Studio's own alarms (0.999.144): tracked while live values come, gone without them.
        match live_values.as_ref() {
            Some(values) => {
                let plain = LiveWithHistory { values, history: &live_history, alarms: None, plc_history: None };
                self.track_alarms(design, &plain);
            }
            None => {
                self.alarms.clear();
                self.alarms_seeded = false;
            }
        }
        let live_alarms = self.alarms.clone();
        let live_plc_history = self
            .live
            .as_ref()
            .filter(|_| live_values.is_some())
            .and_then(|live| live.plc_history.clone())
            .map(|mut history| {
                history.shown = self.plc_history_shown;
                history
            });
        let mut toggle_history = false;
        let live_signals = live_values.as_ref().map(|values| LiveWithHistory {
            values,
            history: &live_history,
            alarms: Some(&live_alarms),
            plc_history: live_plc_history.as_ref(),
        });
        let mut acknowledge: Option<std::collections::BTreeSet<plc_studio::visu_alarms::AlarmKey>> = None;
        let signals: &dyn SignalSource = match &live_signals {
            Some(live) => live,
            None if self.preview => &AnimatedSample,
            None => &SampleSignals,
        };
        // Where pipe points snap: the connection points of every widget.
        let anchors: Vec<(usize, [i32; 2])> = design
            .widgets
            .iter()
            .enumerate()
            .flat_map(|(owner, widget)| widget.connection_points().into_iter().map(move |point| (owner, point)))
            .collect();
        let commands: Vec<Command> = design.commands().into_iter().filter(|c| c.complete()).collect();
        let inputs: Vec<(String, Input)> =
            design.inputs().map(|(path, input)| (path.to_owned(), input.clone())).collect();
        let mut preview_actions = Vec::new();
        // As shown: pipes without a binding take their flow from the pump or fan they hang on,
        // and a pipe crossing over another bridges it.
        let shown = design.with_attached_flows();
        // A page the previewed login does not see: as on a panel, only what every page shows.
        let locked = (self.preview && !design.sees_page(&self.active_panel, self.preview_as))
            .then(|| design.page_role(&self.active_panel))
            .flatten();
        for (index, widget) in design.widgets.iter_mut().enumerate() {
            if !widget.visible_in(&self.active_panel)
                && !(!self.preview && self.selected == Some(index))
            {
                continue;
            }
            if locked.is_some() && !widget.panel.trim().is_empty() {
                continue;
            }
            // In the live preview a widget whose visibility signal is off is not drawn.
            if self.preview && !widget.shown_with(signals) {
                continue;
            }
            let rect = bounds(widget);
            let mut drop_preview = None;
            if !self.preview {
                let response = ui.interact(
                    rect,
                    ui.scope_id().with(("visu-widget", index)),
                    egui::Sense::click_and_drag(),
                );
                if response.secondary_clicked() {
                    self.context_button = response
                        .interact_pointer_pos()
                        .and_then(|pointer| action_index_at(widget, rect, scale, pointer))
                        .map(|action| (index, action));
                }
                if let Some((owner, action)) = self.context_button {
                    if owner == index && action < widget.preset.actions.len() {
                        procerion_ui::menu::context(&response, |ui| {
                            procerion_ui::menu::button(ui, crate::i18n::tr("Action"), |ui| {
                                procerion_ui::menu::button(ui, crate::i18n::tr("Show Panel"), |ui| {
                                    for panel in &panels {
                                        if ui.button(panel).clicked() {
                                            menu_action =
                                                Some((index, action, Some(panel.clone())));
                                            procerion_ui::menu::close(ui);
                                        }
                                    }
                                    if ui.button(crate::i18n::tr("New…")).clicked() {
                                        menu_action = Some((index, action, None));
                                        procerion_ui::menu::close(ui);
                                    }
                                });
                            });
                        });
                    }
                }
                let button_resize = self
                    .selected_button
                    .filter(|&(owner, button)| {
                        owner == index
                            && self.selected == Some(index)
                            && widget.preset.kind == Kind::ButtonRail
                            && button < widget.preset.actions.len()
                    })
                    .map(|(_, button)| {
                        let bounds = action_rect(widget, rect, button, scale);
                        let resize_handle =
                            Rect::from_min_max(bounds.max - vec2(8., 8.), bounds.max)
                                .intersect(bounds);
                        let response = ui
                            .interact(
                                resize_handle,
                                ui.scope_id().with(("visu-button-resize", index, button)),
                                egui::Sense::drag(),
                            )
                            .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
                        (button, bounds, response)
                    });
                let resize = (self.selected == Some(index) && !widget.layout_locked
                    && self.selected_rail_button(index, widget).is_none()).then(|| {
                    ui.interact(
                        handle(rect),
                        ui.scope_id().with(("visu-resize", index)),
                        egui::Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe)
                });
                if !self.cancelled_button_drag && response.drag_started() {
                    self.moving_button = None;
                }
                if !self.cancelled_button_drag && response.drag_started() && widget.preset.kind == Kind::ButtonRail {
                    self.selected_button = ui.input(|input| input.pointer.press_origin())
                        .and_then(|point| action_index_at(widget, rect, scale, point))
                        .map(|button| (index, button));
                    self.moving_button = self.selected_button.and_then(|(owner, button)| {
                        widget.preset.rail_layout.button_is_free(widget.preset.actions[button].alignment)
                            .then(|| {
                                let start = ui.input(|input| input.pointer.press_origin()).unwrap_or(rect.min);
                                let offset = start - action_rect(widget, rect, button, scale).min;
                                (owner, button, offset)
                            })
                    });
                    self.inspector_tab = InspectorTab::Properties;
                }
                if response.clicked() || response.drag_started() {
                    self.selected = Some(index);
                }
                if response.is_pointer_button_down_on() {
                    focus_canvas(ui, canvas_focus);
                }
                if response.clicked() {
                    focus_canvas(ui, canvas_focus);
                    self.selected_button = response
                        .interact_pointer_pos()
                        .and_then(|pointer| action_index_at(widget, rect, scale, pointer))
                        .map(|button| (index, button));
                    if widget.preset.kind == Kind::ButtonRail
                        || (self.selected_button.is_some() && self.inspector_tab == InspectorTab::Bindings)
                    {
                        self.inspector_tab = InspectorTab::Properties;
                    }
                }
                let old = (widget.x, widget.y, widget.width, widget.height);
                if let Some((button, bounds, response)) =
                    button_resize.as_ref().filter(|(_, _, response)| {
                        response.dragged() || response.drag_stopped()
                    })
                {
                    dragging = true;
                    let delta = response.drag_delta() / scale;
                    let action = &mut widget.preset.actions[*button];
                    for (delta, actual, size, max) in [
                        (delta.x, bounds.width() / scale, &mut action.width, 1920.),
                        (delta.y, bounds.height() / scale, &mut action.height, 1080.),
                    ] {
                        if delta != 0. {
                            let value =
                                Some((actual + delta).round().clamp(16., max) as u32);
                            changed |= *size != value;
                            *size = value;
                        }
                    }
                } else if let Some(resize) =
                    resize.filter(|r| r.dragged() || r.drag_stopped())
                {
                    dragging = true;
                    let delta = resize.drag_delta() / scale;
                    let mut width = widget.width as i32 + delta.x.round() as i32;
                    let mut height = widget.height as i32 + delta.y.round() as i32;
                    if self.snap_to_grid && resize.drag_stopped() {
                        width = snap(widget.x as i32 + width) - widget.x as i32;
                        height = snap(widget.y as i32 + height) - widget.y as i32;
                    }
                    widget.resize(width, height, canvas);
                } else if !self.cancelled_button_drag && (response.dragged() || response.drag_stopped()) {
                    dragging = true;
                    if let Some((owner, button, offset)) = self.moving_button {
                        if owner == index && button < widget.preset.actions.len() {
                            if let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) {
                                let relative = (pointer - offset - rect.min) / scale;
                                let snap_on_release = self.snap_to_grid && response.drag_stopped();
                                let position = |snap_to_grid| {
                                    let coordinate = |relative: f32, origin: u32, limit: u32| {
                                        let absolute = origin as i32 + relative.round() as i32;
                                        let absolute = if snap_to_grid && widget.preset.rail_layout != RailLayout::Free {
                                            snap(absolute)
                                        } else {
                                            absolute
                                        };
                                        (absolute - origin as i32).clamp(0, limit as i32) as u32
                                    };
                                    ButtonPosition {
                                        x: coordinate(relative.x, widget.x, widget.width),
                                        y: coordinate(relative.y, widget.y, widget.height),
                                    }
                                };
                                let requested = position(snap_on_release);
                                let preview_position = (self.snap_to_grid && response.dragged())
                                    .then(|| position(true));
                                changed |= place_free_button(widget, button, requested, snap_on_release.then_some(GRID));
                                if let Some(position) = preview_position {
                                    let mut preview = widget.clone();
                                    if place_free_button(&mut preview, button, position, Some(GRID)) {
                                        let landing = action_rect(&preview, rect, button, scale);
                                        if landing != action_rect(widget, rect, button, scale) {
                                            drop_preview = Some(landing);
                                        }
                                    }
                                }
                            }
                            if response.drag_stopped() {
                                self.moving_button = None;
                            }
                        }
                    } else if !widget.layout_locked && self.selected_rail_button(index, widget).is_none() {
                        if widget.preset.kind == Kind::Button && response.drag_stopped() {
                            if let Some(pointer) =
                                ui.input(|input| input.pointer.latest_pos())
                            {
                                button_drop = Some((index, pointer));
                            }
                        }
                        let delta = response.drag_delta() / scale;
                        widget.move_by(
                            delta.x.round() as i32,
                            delta.y.round() as i32,
                            canvas,
                        );
                        if self.snap_to_grid && response.drag_stopped() {
                            let x = widget.x as i32;
                            let y = widget.y as i32;
                            widget.move_by(snap(x) - x, snap(y) - y, canvas);
                        }
                    }
                }
                widget.clamp_points();
                changed |= old != (widget.x, widget.y, widget.width, widget.height);
            }
            if self.preview {
                let response = ui.interact(
                    rect,
                    ui.scope_id().with(("visu-preview-widget", index)),
                    egui::Sense::click_and_drag(),
                );
                button_help(widget, rect, scale, &response);
                let command = response
                    .interact_pointer_pos()
                    .and_then(|pointer| action_index_at(widget, rect, scale, pointer))
                    .and_then(|button| widget.preset.actions[button].command.clone())
                    .filter(Command::complete);
                // A row of a parameter list: its command (Switch, Button) or its input.
                let row = response
                    .interact_pointer_pos()
                    .and_then(|pointer| parameter_row_at(widget, rect, scale, pointer))
                    .map(|row| &widget.preset.rows[row]);
                let command = command.or_else(|| row.and_then(|row| row.parameter_command()));
                if let Some(command) = &command {
                    if command.kind == CommandKind::Momentary
                        && response.is_pointer_button_down_on()
                        && self.held.is_none()
                    {
                        preview_actions.push(PreviewAction::Press(command.path.clone()));
                    }
                }
                if response.clicked() {
                    // The alarm list's Acknowledge: the alarms it shows.
                    let on_acknowledge = response
                        .interact_pointer_pos()
                        .is_some_and(|pointer| acknowledge_rect(widget, rect, scale).is_some_and(|button| button.contains(pointer)));
                    toggle_history |= live_plc_history.is_some()
                        && response
                            .interact_pointer_pos()
                            .is_some_and(|pointer| history_rect(widget, rect, scale).is_some_and(|button| button.contains(pointer)));
                    if on_acknowledge && live_values.is_some() {
                        acknowledge.get_or_insert_with(Default::default).extend(widget.preset.rows.iter().map(plc_studio::visu_alarms::key));
                    }
                    if let Some((path, input)) = row.and_then(|row| row.parameter_input()) {
                        let label = row.map_or(String::new(), |row| row.label.clone());
                        preview_actions.push(PreviewAction::Entry(path.to_owned(), label, input.clone()));
                    }
                    next_panel = response
                        .interact_pointer_pos()
                        .and_then(|pointer| panel_action(widget, rect, scale, pointer))
                        .filter(|target| panels.iter().any(|panel| panel == target))
                        .map(str::to_owned);
                    if let Some(command) = command.filter(|c| c.kind != CommandKind::Momentary) {
                        preview_actions.push(PreviewAction::Click(command));
                    }
                    let path = widget.preset.binding.trim();
                    if let Some(input) = widget.preset.input.as_ref().filter(|_| !path.is_empty()) {
                        preview_actions.push(PreviewAction::Entry(
                            path.to_owned(),
                            widget.preset.title.clone(),
                            input.clone(),
                        ));
                    }
                }
            }
            let rect = bounds(widget);
            let selected = !self.preview && self.selected == Some(index);
            let rail_button = self.selected_rail_button(index, widget);
            let mut painter = painter.with_clip_rect(rect.intersect(board));
            if widget.hidden {
                painter.set_opacity(0.45);
            }
            paint_widget(
                &painter,
                rect,
                shown.widgets.get(index).filter(|s| s.preset.kind == widget.preset.kind).unwrap_or(widget),
                selected && rail_button.is_none(),
                scale,
                colors,
                signals,
                if self.preview { &self.active_panel } else { "" },
            );
            // The points of a selected pipe with bends: drag them on the canvas.
            if selected && widget.preset.kind == Kind::Pipe && widget.preset.points.len() >= 2 {
                for point_index in 0..widget.preset.points.len() {
                    let [x, y] = widget.preset.points[point_index];
                    let center = rect.min + vec2(x as f32, y as f32) * scale;
                    let response = ui.interact(
                        Rect::from_center_size(center, vec2(14., 14.)),
                        ui.scope_id().with(("visu-pipe-point", index, point_index)),
                        egui::Sense::drag(),
                    );
                    if response.dragged() {
                        if let Some(pointer) = response.interact_pointer_pos() {
                            let local = (pointer - rect.min) / scale;
                            let mut absolute = [widget.x as i32 + local.x.round() as i32, widget.y as i32 + local.y.round() as i32];
                            // A connection point of another widget (equipment or a pipe) within
                            // 12 px wins; otherwise the grid.
                            let nearest = anchors
                                .iter()
                                .filter(|(owner, _)| *owner != index)
                                .map(|(_, point)| *point)
                                .min_by_key(|[ax, ay]| (ax - absolute[0]).pow(2) + (ay - absolute[1]).pow(2))
                                .filter(|[ax, ay]| (ax - absolute[0]).pow(2) + (ay - absolute[1]).pow(2) <= 144);
                            if let Some(anchor) = nearest {
                                absolute = anchor;
                            } else if self.snap_to_grid {
                                absolute = [(absolute[0] as f32 / 10.).round() as i32 * 10, (absolute[1] as f32 / 10.).round() as i32 * 10];
                            }
                            widget.set_pipe_point(point_index, absolute, canvas);
                            changed = true;
                        }
                    }
                    if response.dragged() {
                        // Show where the point can attach.
                        for (owner, [ax, ay]) in &anchors {
                            if *owner != index {
                                let at = rect.min + (vec2(*ax as f32, *ay as f32) - vec2(widget.x as f32, widget.y as f32)) * scale;
                                ui.painter().circle_stroke(at, 4., Stroke::new(1.0_f32, colors.accent.gamma_multiply(0.7)));
                            }
                        }
                    }
                    let hovered = response.hovered() || response.dragged();
                    ui.painter().circle(
                        center,
                        if hovered { 6. } else { 5. },
                        colors.toolbar,
                        Stroke::new(1.5_f32, colors.accent),
                    );
                    if hovered {
                        response.on_hover_text(crate::i18n::tr("Drag to move this point of the pipe"));
                    }
                }
            }
            if let Some(landing) = drop_preview {
                painter.rect_filled(landing, 4., colors.accent.gamma_multiply(0.18));
                painter.rect_stroke(
                    landing, 4., Stroke::new(1.5_f32, colors.accent),
                    egui::StrokeKind::Inside,
                );
            }
            if selected {
                if let Some((owner, button)) = self.selected_button {
                    if owner == index && button < widget.preset.actions.len() {
                        let bounds = action_rect(widget, rect, button, scale);
                        if !self.hide_margin_guides && rail_button.is_some_and(|button| {
                            widget.preset.rail_layout.button_is_free(widget.preset.actions[button].alignment)
                        }) {
                            let margins = widget.preset.actions[button].margins
                                .unwrap_or_else(|| ButtonMargins::uniform(widget.preset.button_margin));
                            let guide = Rect::from_min_max(
                                bounds.min - vec2(margins.left as f32, margins.top as f32) * scale,
                                bounds.max + vec2(margins.right as f32, margins.bottom as f32) * scale,
                            );
                            if guide != bounds {
                                let corners = [guide.left_top(), guide.right_top(), guide.right_bottom(),
                                    guide.left_bottom(), guide.left_top()];
                                painter.extend(egui::Shape::dashed_line(
                                    &corners, Stroke::new(1.0_f32, colors.accent.gamma_multiply(0.65)), 4., 3.,
                                ));
                            }
                        }
                        painter.rect_stroke(
                            bounds,
                            4.,
                            Stroke::new(1.5_f32, colors.accent),
                            egui::StrokeKind::Inside,
                        );
                        if widget.preset.kind == Kind::ButtonRail {
                            painter.rect_filled(
                                Rect::from_min_max(bounds.max - vec2(6., 6.), bounds.max)
                                    .intersect(bounds),
                                1.,
                                colors.accent,
                            );
                        }
                    }
                }
                if !widget.layout_locked && rail_button.is_none() {
                    painter.rect_filled(handle(rect).shrink(3.), 2., colors.accent);
                }
            }
        }
        if let Some((button, pointer)) = button_drop {
            let rail = design.widgets.iter().rposition(|widget| {
                widget.preset.kind == Kind::ButtonRail
                    && widget.visible_in(&self.active_panel)
                    && bounds(widget).intersect(board).contains(pointer)
            });
            if let Some(rail) = rail {
                match design.move_button_to_rail(button, rail) {
                    Ok(index) => {
                        self.selected = Some(index);
                        self.context_button = None;
                        self.selected_button =
                            Some((index, design.widgets[index].preset.actions.len() - 1));
                        self.inspector_tab = InspectorTab::Properties;
                        changed = true;
                    }
                    Err(error) => self.message = error,
                }
            }
        }
        if let Some((index, action, target)) = menu_action {
            let target = match target {
                Some(target) => Ok(target),
                None => design.create_panel(),
            };
            match target {
                Ok(target) => {
                    design.widgets[index].preset.actions[action].target = target.clone();
                    self.active_panel = target;
                    self.selected = None;
                    self.context_button = None;
                    self.selected_button = None;
                    changed = true;
                }
                Err(error) => self.message = error,
            }
        }
        if !self.preview {
            self.paint_bindings(ui, board, design, scale);
        }
        if let Some(needed) = locked {
            let rect = plc_studio::visu_native::paint_locked_page(&ui.painter_at(board), board, needed, colors);
            if ui.interact(rect, ui.scope_id().with("visu-preview-locked"), egui::Sense::click()).clicked() {
                self.write_status = Some((crate::i18n::tr("Choose a role under Preview as to see this page.").into(), true));
            }
        }
        if let Some(panel) = next_panel {
            self.active_panel = panel;
            ui.ctx().request_repaint();
        }
        // The previewed login: refused as the gateway would refuse it.
        if design.login.is_some() {
            let pages = if design.login.as_ref().is_some_and(|login| !login.pages.is_empty()) {
                plc_studio::hmi_gateway::restricted(design).0
            } else {
                Default::default()
            };
            let session = self.preview_as.map(|role| (crate::i18n::tr("The preview"), role));
            let session = session.as_ref().map(|(name, role)| (name.as_ref(), *role));
            let refusal = |path: &str, action: CommandAction| {
                let mut needed = plc_studio::hmi_gateway::needed_role(design, path, action);
                if let Some(page) = pages.get(path.trim()) {
                    needed = Some(needed.map_or(*page, |needed| needed.max(*page)));
                }
                plc_studio::hmi_gateway::login_refusal(needed, session, &format!("write {}", path.trim()))
            };
            let mut refused = None;
            preview_actions.retain(|action| {
                let found = match action {
                    PreviewAction::Press(path) => refusal(path, CommandAction::Set),
                    PreviewAction::Click(command) => refusal(&command.path, CommandAction::Set),
                    PreviewAction::Entry(path, _, _) => refusal(path, CommandAction::Input),
                };
                let keep = found.is_none();
                refused = refused.take().or(found);
                keep
            });
            if acknowledge.is_some() {
                if let Some(found) = plc_studio::hmi_gateway::login_refusal(design.acknowledge_level(), session, "acknowledge alarms") {
                    acknowledge = None;
                    refused = Some(found);
                }
            }
            if let Some(refusal) = refused {
                self.write_status = Some((refusal, true));
            }
        }
        self.preview_commands(ui.ctx(), preview_actions, (&commands, &inputs));
        if let Some(keys) = acknowledge {
            self.acknowledge_alarms(&keys);
        }
        if toggle_history {
            self.plc_history_shown = !self.plc_history_shown;
            ui.ctx().request_repaint();
        }
        (changed, dragging)
    }

    /// Updates the preview's alarms from `signals`, noting what changed.
    fn track_alarms(&mut self, design: &Design, signals: &dyn SignalSource) {
        let before = self.alarms.entries().clone();
        self.alarms.update(design, signals, &plc_studio::visu_alarms::local_clock());
        if std::mem::replace(&mut self.alarms_seeded, true) {
            self.note_alarms(&before, None);
        }
    }

    /// The operator acknowledged the alarms among `keys` in the preview.
    fn acknowledge_alarms(&mut self, keys: &std::collections::BTreeSet<plc_studio::visu_alarms::AlarmKey>) {
        let before = self.alarms.entries().clone();
        // The PLC's own alarms are acknowledged in the PLC, through the preview's writes.
        let writes = self.alarms.plc_acknowledgements(keys);
        if !writes.is_empty() {
            if self.commands_active() {
                self.writes.extend(writes.into_iter().map(|path| (path, "TRUE".to_owned(), false)));
            } else {
                self.write_status = Some((crate::i18n::tr("PLC alarms are acknowledged in the PLC: switch on «Commands write to the PLC» with live data.").into(), true));
            }
        }
        self.alarms.acknowledge(keys);
        self.note_alarms(&before, Some("Studio"));
    }

    /// Alarm changes since `before` as notes for the PLC's recordings, as the HMI gateway
    /// sends them; "normal" only tidies the list.
    fn note_alarms(&mut self, before: &std::collections::BTreeMap<plc_studio::visu_alarms::AlarmKey, plc_studio::visu_alarms::AlarmEntry>, by: Option<&str>) {
        for (event, key) in plc_studio::visu_alarms::transitions(before, self.alarms.entries()) {
            if event != "normal" && self.alarm_notes.len() < 32 {
                let plc = self.alarms.is_plc(&key);
                self.alarm_notes.push((plc_studio::visu_alarms::note_text(event, &key, by), event == "raised", plc));
            }
        }
    }

    /// The alarm changes since the last call, for Studio to note in the PLC's recordings;
    /// `leave_plc`: without the alarms of the PLC's alarm configuration, which a runtime with
    /// `capabilities.alarm_marks` notes itself (Studio 0.999.202).
    pub fn take_alarm_notes(&mut self, leave_plc: bool) -> Vec<(String, bool)> {
        std::mem::take(&mut self.alarm_notes)
            .into_iter()
            .filter(|(_, _, plc)| !(leave_plc && *plc))
            .map(|(text, raised, _)| (text, raised))
            .collect()
    }

    /// Whether preview commands write: live data on, commands switched on, values arriving.
    fn commands_active(&self) -> bool {
        self.preview && self.live_wanted && self.commands_enabled && self.live.is_some()
    }

    /// Turns what the operator did in the preview into writes, as the HMI gateway would.
    fn preview_commands(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<PreviewAction>,
        declared: (&[Command], &[(String, Input)]),
    ) {
        if !self.commands_active() {
            self.held = None;
            if actions.iter().any(|action| !matches!(action, PreviewAction::Press(_))) && self.preview {
                self.write_status = Some((
                    crate::i18n::tr("Commands are off in the preview. Turn on Live data and Commands write to the PLC to try them.").into(),
                    true,
                ));
            }
            return;
        }
        let current = |path: &str| -> Option<Signal> {
            self.live.as_ref().and_then(|live| {
                live.values
                    .iter()
                    .find(|(bound, _)| bound.trim().eq_ignore_ascii_case(path.trim()))
                    .map(|(_, signal)| signal.clone())
            })
        };
        let mut queued = Vec::new();
        let mut confirm = None;
        let mut entry = None;
        let mut held = None;
        let mut failure = None;
        for action in actions {
            match action {
                PreviewAction::Press(path) => {
                    match resolve_command(declared, &path, CommandAction::Press, "", None) {
                        Ok((path_written, value)) => {
                            queued.push((path_written, value, false));
                            held = Some(path);
                        }
                        Err(error) => failure = Some(error),
                    }
                }
                PreviewAction::Click(command) => {
                    let action = match command.kind {
                        CommandKind::Set => CommandAction::Set,
                        CommandKind::Reset => CommandAction::Reset,
                        CommandKind::Toggle => CommandAction::Toggle,
                        CommandKind::Momentary => CommandAction::Press,
                        CommandKind::Value => CommandAction::Value,
                    };
                    let now = current(&command.path);
                    match resolve_command(declared, &command.path, action, &command.value, now.as_ref()) {
                        Ok(write) if command.confirm => confirm = Some(write),
                        Ok((path, value)) => queued.push((path, value, false)),
                        Err(error) => failure = Some(error),
                    }
                }
                PreviewAction::Entry(path, title, input) => {
                    let text = match current(&path) {
                        Some(Signal::Text(text)) if !input.password => {
                            plc_studio::visu_native::shown_number(&text).into_owned()
                        }
                        _ => String::new(),
                    };
                    entry = Some((path, title, input, text));
                }
            }
        }
        if let Some(path) = held {
            self.held = Some(path);
        }
        // A momentary button is released wherever the pointer goes.
        if self.held.is_some() && !ctx.input(|input| input.pointer.any_down()) {
            if let Some(path) = self.held.take() {
                match resolve_command(declared, &path, CommandAction::Release, "", None) {
                    Ok((path, value)) => queued.push((path, value, false)),
                    Err(error) => failure = Some(error),
                }
            }
        }
        self.writes.extend(queued);
        if confirm.is_some() {
            self.confirm = confirm;
        }
        if entry.is_some() {
            self.entry = entry;
        }
        if let Some(error) = failure {
            self.write_status = Some((error, true));
        }
        self.confirm_ui(ctx);
        self.entry_ui(ctx, declared);
    }

    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some((path, value)) = self.confirm.clone() else { return };
        let mut decision = None;
        egui::Window::new(crate::i18n::tr("Confirm command"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                ui.label(crate::i18n::format("Write {} to {}?", &[&value, &path]));
                ui.colored_label(theme::warning(), crate::i18n::tr("This changes the running plant."));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, true, crate::i18n::tr("Skriv")).clicked() {
                        decision = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() {
                        decision = Some(false);
                    }
                });
            });
        if let Some(write) = decision {
            self.confirm = None;
            if write {
                self.writes.push_back((path, value, false));
            }
        }
    }

    fn entry_ui(&mut self, ctx: &egui::Context, declared: (&[Command], &[(String, Input)])) {
        let Some((path, title, input, mut text)) = self.entry.take() else { return };
        let checked = input.check(&text);
        let mut decision = None;
        egui::Window::new(crate::i18n::tr("Set value"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                ui.label(if title.trim().is_empty() { path.clone() } else { format!("{title} · {path}") });
                let range = input.range_text();
                if !range.is_empty() {
                    ui.weak(crate::i18n::format("Allowed: {}", &[&range]));
                }
                if !input.options.is_empty() {
                    // Choices: one click writes the value.
                    if let Some(value) = plc_studio::visu_native::option_buttons(ui, &input, &text) {
                        text = value;
                        decision = Some(true);
                    }
                    if ui.button(crate::i18n::tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        decision = Some(false);
                    }
                } else {
                    let field = ui.add(
                        crate::theme::field(&mut text)
                            .password(input.password)
                            .desired_width(172.),
                    );
                    field.request_focus();
                    if input.keypad {
                        plc_studio::visu_native::keypad(ui, &mut text, &input);
                    }
                    plc_studio::visu_native::input_slider(ui, &mut text, &input);
                    if let Err(error) = &checked {
                        if !text.trim().is_empty() {
                            ui.colored_label(theme::error(), error);
                        }
                    }
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::primary(ui, checked.is_ok(), crate::i18n::tr("Skriv")).clicked()
                            || (enter && checked.is_ok())
                        {
                            decision = Some(true);
                        }
                        if ui.button(crate::i18n::tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            decision = Some(false);
                        }
                    });
                }
                ui.colored_label(theme::warning(), crate::i18n::tr("This changes the running plant."));
            });
        match decision {
            Some(true) => match resolve_command(declared, &path, CommandAction::Input, &text, None) {
                Ok((path, value)) => self.writes.push_back((path, value, input.password)),
                Err(error) => self.write_status = Some((error, true)),
            },
            Some(false) => {}
            None => self.entry = Some((path, title, input, text)),
        }
    }

    /// The next preview write for Studio's runtime connection: path, value, secret.
    pub fn pop_write(&mut self) -> Option<(String, String, bool)> {
        self.writes.pop_front()
    }

    /// Shows the runtime's answer to a preview write.
    pub fn write_feedback(&mut self, result: Result<String, String>) {
        self.write_status = Some(match result {
            Ok(message) => (message, false),
            Err(error) => (error, true),
        });
    }

    fn view_controls(&mut self, ui: &mut egui::Ui, design: &Design) {
        let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
        // A label and its list go to the next row together when they do not fit: the wrapping
        // row does not know a combo box's width before it is placed (Studio 0.999.275).
        let keep_together = |ui: &mut egui::Ui, label: &str, width: f32| {
            let text = ui.painter().layout_no_wrap(label.to_owned(), egui::TextStyle::Body.resolve(ui.style()), theme::muted());
            if ui.available_size_before_wrap().x < text.size().x + width + 24. {
                ui.end_row();
            }
        };
        if !panels.is_empty() {
            ui.separator();
            keep_together(ui, crate::i18n::tr("Panel"), 140.);
            ui.label(RichText::new(crate::i18n::tr("Panel")).color(theme::muted()));
            if panel_picker(ui, "designer-panel", &mut self.active_panel, &panels, false, 120.) {
                self.selected = None;
            }
        }
        ui.separator();
        keep_together(ui, "", 100.);
        let (rect, _) = ui.allocate_exact_size(vec2(16., 22.), egui::Sense::hover());
        plc_studio::visu_lucide::paint(ui.painter(), rect.shrink(1.), "zoom-in", theme::muted());
        egui::ComboBox::from_id_salt("visu-zoom")
            .selected_text(self.zoom.map_or(crate::i18n::tr("Fit").to_owned(), |zoom| format!("{zoom} %")))
            .width(64.)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.zoom, None, crate::i18n::tr("Fit"));
                for zoom in ZOOM_LEVELS {
                    ui.selectable_value(&mut self.zoom, Some(zoom), format!("{zoom} %"));
                }
            });
    }

    fn inspector(&mut self, ui: &mut egui::Ui, design: &mut Design) -> bool {
        tab_strip(
            ui,
            &mut self.inspector_tab,
            &[
                (InspectorTab::Properties, "Properties"),
                (InspectorTab::Bindings, "Bindings"),
                (InspectorTab::Actions, crate::i18n::tr("Actions")),
            ],
        );
        ui.add_space(6.);
        if let Some(index) = self.selected.filter(|&index| index < design.widgets.len()) {
            let widget = &design.widgets[index];
            let (icon, name, detail) = match self.selected_rail_button(index, widget) {
                Some(button) => {
                    let action = &widget.preset.actions[button];
                    let label = action.label.trim();
                    (
                        action.icon.as_deref().unwrap_or("square-mouse-pointer"),
                        if label.is_empty() {
                            crate::i18n::format("Button {}", &[&(button + 1).to_string()])
                        } else {
                            format!("{} · {label}", crate::i18n::format("Button {}", &[&(button + 1).to_string()]))
                        },
                        crate::i18n::tr("Button Rail").to_owned(),
                    )
                }
                None => {
                    let kind = crate::i18n::tr(widget.preset.kind.label());
                    let title = widget.preset.title.trim();
                    let panel = widget.panel.trim();
                    let location = if panel.is_empty() { crate::i18n::tr("Global") } else { panel };
                    if title.is_empty() || title == kind || title == widget.preset.kind.label() {
                        (component_icon(widget.preset.kind), kind.to_owned(), location.to_owned())
                    } else {
                        (component_icon(widget.preset.kind), title.to_owned(), kind.to_owned())
                    }
                }
            };
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(22., 22.), egui::Sense::hover());
                plc_studio::visu_lucide::paint(ui.painter(), rect.shrink(2.), icon, theme::accent());
                ui.add(egui::Label::new(RichText::new(name).strong()).truncate());
                ui.label(RichText::new(detail).small().color(theme::muted()));
            });
            ui.add_space(4.);
        }
        let mut search_changed = false;
        if self.inspector_tab == InspectorTab::Properties && self.selected.is_some() {
            search_changed = search_field(ui, &mut self.properties_filter, crate::i18n::tr("Search properties…"));
            ui.add_space(4.);
        }
        let tab = match self.inspector_tab {
            InspectorTab::Properties => "properties",
            InspectorTab::Bindings => "bindings",
            InspectorTab::Actions => "actions",
        };
        let visible_height = (ui.clip_rect().bottom() - ui.cursor().top()).max(160.);
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(("visu-inspector", tab, self.selected, self.selected_button))
            .max_height(visible_height)
            .auto_shrink([false, true]);
        if search_changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll
            .show(ui, |ui| {
                // Room for the edge of the fields, which is drawn around them.
                ui.set_max_width(ui.available_width() - 3.);
                self.inspector_fields(ui, design)
            })
            .inner
    }

    /// The tools for the selected component, and Delete on the canvas.
    fn canvas_commands(&mut self, ui: &mut egui::Ui, design: &mut Design, tools: &mut Tools) -> bool {
        let selected_index = self.selected.filter(|&index| index < design.widgets.len());
        let child = selected_index
            .and_then(|index| self.selected_rail_button(index, &design.widgets[index]));
        let kind = selected_index.map(|index| design.widgets[index].preset.kind);
        let button_count =
            selected_index.map_or(0, |index| design.widgets[index].preset.actions.len());
        let rail_layout = selected_index
            .map(|index| design.widgets[index].preset.rail_layout)
            .unwrap_or_default();
        let named_panel = selected_index
            .filter(|&index| {
                let widget = &design.widgets[index];
                widget.preset.kind == Kind::Panel && !widget.panel.trim().is_empty()
            })
            .map(|index| (index, design.widgets[index].panel.trim().to_owned()));
        let can_save_preset = child.is_none()
            && design.palette.len() < MAX_PRESETS
            && selected_index.is_some_and(|index| {
                let preset = &design.widgets[index].preset;
                !preset.title.trim().is_empty() && preset.image.is_empty()
            });
        let widget_count = design.widgets.len();
        let mut command = None;
        let rail = child.is_some();
        let free = rail_layout == RailLayout::Free;
        for (tool, enabled, value) in [
            (
                Tool::Duplicate,
                child.map_or(selected_index.is_some() && widget_count < MAX_WIDGETS, |_| button_count < 8),
                CanvasCommand::Duplicate,
            ),
            (Tool::Delete, selected_index.is_some(), CanvasCommand::Remove),
            (
                Tool::AddButton,
                !rail
                    && (kind == Some(Kind::ButtonRail) && button_count < 8
                        || kind == Some(Kind::Button) && button_count == 0),
                CanvasCommand::Add,
            ),
            (Tool::ButtonEarlier, !free && child.is_some_and(|button| button > 0), CanvasCommand::Earlier),
            (Tool::ButtonLater, !free && child.is_some_and(|button| button + 1 < button_count), CanvasCommand::Later),
            (Tool::ToBack, !rail && selected_index.is_some_and(|index| index > 0), CanvasCommand::Earlier),
            (Tool::ToFront, !rail && selected_index.is_some_and(|index| index + 1 < widget_count), CanvasCommand::Later),
            (Tool::DetachButton, rail && widget_count < MAX_WIDGETS, CanvasCommand::Detach),
            (Tool::SelectRail, rail, CanvasCommand::SelectRail),
            (Tool::SavePreset, can_save_preset, CanvasCommand::SavePreset),
        ] {
            if tools.offer(tool, enabled) {
                command = Some(value);
            }
        }
        if command.is_none()
            && selected_index.is_some()
            && ui.memory(|memory| memory.has_focus(egui::Id::unique(CANVAS_FOCUS)))
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Delete))
        {
            command = Some(CanvasCommand::Remove);
        }
        if named_panel.is_some() && self.pending_panel_removal == named_panel {
            notice(ui, "triangle-exclamation-point", |ui| {
                ui.label(crate::i18n::tr("Remove this panel and its components? Buttons pointing to it will lose their destination."));
                if ui.button(crate::i18n::tr("Remove panel")).clicked() {
                    command = Some(CanvasCommand::ConfirmRemovePanel);
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    self.pending_panel_removal = None;
                }
            });
        }
        let Some(command) = command else {
            return false;
        };
        let Some(index) = selected_index else {
            return false;
        };
        let widget = &design.widgets[index];
        let kind = widget.preset.kind;
        self.context_button = None;
        if command == CanvasCommand::SelectRail {
            self.select_parent_rail();
            return false;
        }
        if let Some(button) = child {
            if command == CanvasCommand::Detach {
                match design.detach_rail_button(index, button) {
                    Ok(detached) => {
                        self.selected = Some(detached);
                        self.selected_button = None;
                        return true;
                    }
                    Err(error) => self.message = error,
                }
                return false;
            }
            let widget = &mut design.widgets[index];
            let next = match command {
                CanvasCommand::Earlier => {
                    widget.preset.actions.swap(button, button - 1);
                    button - 1
                }
                CanvasCommand::Later => {
                    widget.preset.actions.swap(button, button + 1);
                    button + 1
                }
                CanvasCommand::Duplicate => {
                    let mut copy = widget.preset.actions[button].clone();
                    if widget.preset.rail_layout.button_is_free(copy.alignment) {
                        let rect = Rect::from_min_size(
                            egui::Pos2::ZERO,
                            vec2(widget.width as f32, widget.height as f32),
                        );
                        let origin = action_rect(widget, rect, button, 1.).min;
                        let offset = |coordinate: f32, limit: u32| {
                            let coordinate = coordinate.round() as u32;
                            if coordinate >= 36 {
                                coordinate - 12
                            } else {
                                (coordinate + 12).min(limit)
                            }
                        };
                        copy.position = Some(ButtonPosition {
                            x: offset(origin.x, widget.width),
                            y: offset(origin.y, widget.height),
                        });
                    }
                    widget.preset.actions.insert(button + 1, copy);
                    button + 1
                }
                CanvasCommand::Remove => {
                    widget.preset.actions.remove(button);
                    button.min(widget.preset.actions.len().saturating_sub(1))
                }
                _ => return false,
            };
            self.selected_button = (!widget.preset.actions.is_empty()).then_some((index, next));
            return true;
        }
        self.selected_button = None;
        match command {
            CanvasCommand::Add => {
                self.selected_button = (kind == Kind::ButtonRail).then_some((index, button_count));
                design.widgets[index].preset.actions.push(PanelAction {
                    label: "Button".into(),
                    ..Default::default()
                });
                self.inspector_tab = InspectorTab::Properties;
            }
            CanvasCommand::Remove if named_panel.is_some() => {
                self.pending_panel_removal = named_panel;
                return false;
            }
            CanvasCommand::Remove | CanvasCommand::ConfirmRemovePanel => {
                design.remove_widget(index);
                self.selected = None;
                self.pending_panel_removal = None;
            }
            CanvasCommand::Duplicate if named_panel.is_some() => {
                match design.duplicate_panel(index) {
                    Ok((selection, panel)) => {
                        self.selected = Some(selection);
                        self.active_panel = panel;
                    }
                    Err(error) => {
                        self.message = error;
                        return false;
                    }
                }
            }
            CanvasCommand::Duplicate => {
                let mut copy = widget.clone();
                let (width, height) = design.canvas.dimensions();
                let dx = if copy.x + copy.width + 16 <= width {
                    16
                } else {
                    -16
                };
                let dy = if copy.y + copy.height + 16 <= height {
                    16
                } else {
                    -16
                };
                copy.move_by(dx, dy, design.canvas);
                self.selected = Some(design.widgets.len());
                design.widgets.push(copy);
            }
            CanvasCommand::Earlier | CanvasCommand::Later => {
                let widget = design.widgets.remove(index);
                let target = if command == CanvasCommand::Earlier {
                    0
                } else {
                    design.widgets.len()
                };
                design.widgets.insert(target, widget);
                self.selected = Some(target);
            }
            CanvasCommand::SavePreset => design.palette.push(widget.preset.clone()),
            CanvasCommand::Detach | CanvasCommand::SelectRail => return false,
        }
        true
    }

    fn select_parent_rail(&mut self) {
        self.selected_button = None;
        self.context_button = None;
        self.inspector_tab = InspectorTab::Properties;
    }

    fn selected_rail_button(&self, index: usize, widget: &Widget) -> Option<usize> {
        self.selected_button
            .filter(|&(owner, button)| {
                owner == index
                    && widget.preset.kind == Kind::ButtonRail
                    && button < widget.preset.actions.len()
            })
            .map(|(_, button)| button)
    }

    /// Offers the variables of `key` for bindings. The catalog is only built when the key
    /// changes, for example after a new build or declaration analysis.
    pub fn set_symbols(
        &mut self,
        key: Option<String>,
        catalog: impl FnOnce() -> crate::visu_symbols::Catalog,
    ) {
        match key {
            None => self.symbols = None,
            Some(key) if self.symbols.as_ref().is_some_and(|(current, _)| *current == key) => {}
            Some(key) => self.symbols = Some((key, catalog())),
        }
    }

    /// The bindings the live preview needs, each with the path it reads: a template's
    /// parameters are filled with the first instance. None when the live preview is off.
    pub fn live_paths(&self, design: &Design) -> Option<Vec<(String, String)>> {
        if !(self.preview && self.live_wanted) {
            return None;
        }
        let values = self.template.first().map(|(_, values)| values);
        Some(
            plc_studio::hmi_gateway::bound_paths(design)
                .into_iter()
                .map(|binding| {
                    let path = values
                        .and_then(|values| plc_studio::visu_template::fill(&binding, values).ok())
                        .unwrap_or_else(|| binding.clone());
                    (binding, path)
                })
                .collect(),
        )
    }

    /// Opens the preview, with or without live data, for screenshots.
    pub fn start_preview(&mut self, design: &Design, live: bool) {
        self.preview = true;
        self.live_wanted = live;
        self.active_panel = design.initial_panel().to_owned();
    }

    /// The paths the programs assign; `sources` is read again only when they change.
    pub fn set_assigned(&mut self, sources: &[&str]) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        sources.hash(&mut hasher);
        let key = hasher.finish();
        if key != self.assigned_key {
            self.assigned_key = key;
            self.assigned = sources
                .iter()
                .flat_map(|source| crate::st_assignments::assigned_paths(source))
                .collect();
        }
    }

    /// A warning when the program assigns `path` every cycle, so a write is overwritten.
    fn overwritten_warning(&self, ui: &mut egui::Ui, path: &str) {
        if crate::st_assignments::overwritten(path, &self.assigned) {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                crate::i18n::format(
                    "The program assigns {} every cycle, so a value written from the HMI is overwritten at once. Bind a variable the program only reads, such as a setpoint.",
                    &[path.trim()],
                ),
            );
        }
    }

    /// The connection the user asked for in the prompt, once.
    pub fn take_connect_request(&mut self) -> Option<ConnectRequest> {
        self.connect_request.take()
    }

    /// Asks again on the next frame, while the runtime panel is busy.
    pub fn retry_connect(&mut self) {
        self.connect_request = Some(ConnectRequest::Now);
    }

    /// Asks to connect when live data is on but Studio is not connected to the runtime.
    fn connect_prompt_ui(&mut self, ctx: &egui::Context) {
        let wanted = self.preview && self.live_wanted;
        if !wanted {
            self.connect_prompt = false;
            self.connect_prompted = false;
            self.connecting = false;
            return;
        }
        let Some(live) = self.live.as_ref() else { return };
        if live.connected {
            self.connect_prompt = false;
            self.connecting = false;
            return;
        }
        if !self.connect_prompted {
            self.connect_prompted = true;
            self.connect_prompt = true;
        }
        if !self.connect_prompt {
            return;
        }
        let message = live.message.clone();
        let mut close = false;
        egui::Window::new(crate::i18n::tr("Not connected"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, vec2(0., 0.))
            .show(ctx, |ui| {
                ui.label(crate::i18n::tr("Studio is not connected to the runtime / PLC. Live data needs a connection."));
                if self.connecting {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.weak(crate::i18n::tr("Connecting…"));
                    });
                }
                if !message.trim().is_empty() {
                    ui.colored_label(theme::warning(), message.trim());
                }
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::tr("Connect now")).clicked() {
                        self.connect_request = Some(ConnectRequest::Now);
                        self.connecting = true;
                    }
                    if ui.button(crate::i18n::tr("Connection settings…")).clicked() {
                        self.connect_request = Some(ConnectRequest::Settings);
                        close = true;
                    }
                    if ui.button(crate::i18n::tr("Not now")).clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.connect_prompt = false;
            self.connecting = false;
        }
    }

    /// Whether the live preview shows the PLC's alarm history, so Studio reads it.
    pub fn history_shown(&self) -> bool {
        self.plc_history_shown && self.preview && self.live_wanted
    }

    pub fn set_live(&mut self, live: Option<LiveData>) {
        match &live {
            Some(live) => self.live_history.sample(&live.values, std::time::Instant::now()),
            None => self.live_history.clear(),
        }
        self.live = live;
    }

    /// The instances of the template being designed, or none for an ordinary design.
    pub fn set_template(&mut self, instances: Vec<(String, std::collections::BTreeMap<String, String>)>) {
        self.template = instances;
    }

    pub fn notify(&mut self, message: String) {
        self.message = message;
    }

    /// Whether the user asked for the declarations to be analyzed since the last call.
    pub fn take_analysis_request(&mut self) -> bool {
        std::mem::take(&mut self.analysis_requested)
    }

    fn binding_field(
        &mut self,
        ui: &mut egui::Ui,
        binding: &mut String,
        target: Browse,
        only_bool: bool,
    ) -> bool {
        let mut changed = false;
        let catalog = self.symbols.as_ref().map(|(_, catalog)| catalog);
        let hint = catalog
            .and_then(|catalog| catalog.matches("", only_bool).next())
            .map_or_else(|| "MAININSTANCE.LEVEL".to_owned(), |entry| entry.path.clone());
        let mut browse = false;
        property_row(ui, crate::i18n::tr("Variable"), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                browse = ui
                    .add_sized([26., 22.], egui::Button::new("…"))
                    .on_hover_text(crate::i18n::tr("Browse PLC variables"))
                    .clicked();
                changed |= ui
                    .add_sized(
                        [ui.available_width(), 22.],
                        crate::theme::field(binding)
                            .hint_text(crate::theme::hint(hint))
                            .char_limit(160),
                    )
                    .changed();
            });
        });
        let path = binding.trim();
        if let (Some(catalog), false) = (catalog, path.is_empty()) {
            let (text, problem) = binding_status(catalog, path, only_bool, &self.template);
            ui.horizontal(|ui| {
                ui.add_space(6.);
                let text = RichText::new(text).small();
                if problem {
                    ui.colored_label(theme::error(), text);
                } else {
                    ui.label(text.color(theme::muted()));
                }
            });
        }
        if browse {
            self.browse = Some(target);
            // Nothing to choose from yet: read the declarations rather than asking for a click.
            self.analysis_requested |= self.symbols.is_none();
        }
        changed
    }

    /// The window that lists the PLC variables and writes the chosen one to the binding.
    fn symbol_browser(&mut self, ctx: &egui::Context, design: &mut Design) -> bool {
        use crate::visu_symbols::Origin;
        let Some(target) = self.browse else {
            return false;
        };
        let (widget, row) = match target {
            Browse::Widget(widget) => (widget, None),
            Browse::Row(widget, row) => (widget, Some(row)),
        };
        let Some(widget) = design.widgets.get_mut(widget) else {
            self.browse = None;
            return false;
        };
        let only_bool = widget.preset.kind == Kind::AlarmList;
        let binding = match row {
            None => &mut widget.preset.binding,
            Some(row) => match widget.preset.rows.get_mut(row) {
                Some(row) => &mut row.binding,
                None => {
                    self.browse = None;
                    return false;
                }
            },
        };
        let first_instance = self.template.first();
        let catalog = self.symbols.as_ref().map(|(_, catalog)| catalog);
        let filter = &mut self.browse_filter;
        let analyze = &mut self.analysis_requested;
        let mut open = !ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut picked = None;
        egui::Window::new(crate::i18n::tr("PLC variables"))
            .id(egui::Id::unique("visu-symbol-browser"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([400., 480.])
            .default_pos(ctx.content_rect().center() - vec2(200., 260.))
            .show(ctx, |ui| {
                let Some(catalog) = catalog else {
                    ui.label(crate::i18n::tr("No variables yet. Build the program, or analyze its declarations."));
                    if ui.button(crate::i18n::tr("Analyze declarations")).clicked() {
                        *analyze = true;
                    }
                    return;
                };
                ui.horizontal(|ui| {
                    ui.strong(&catalog.device);
                    ui.label(
                        RichText::new(crate::i18n::format("{} variabler", &[&(catalog.len()).to_string()])).color(theme::muted()),
                    );
                });
                if catalog.origin == Origin::Declarations {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            theme::warning(),
                            crate::i18n::tr("Not built: these paths come from the declarations. Build the program to confirm them."),
                        );
                        if ui.small_button(crate::i18n::tr("Analyze again")).clicked() {
                            *analyze = true;
                        }
                    });
                }
                if catalog.is_empty() {
                    ui.weak(crate::i18n::tr("The program has no readable variables."));
                    return;
                }
                if only_bool {
                    ui.label(RichText::new(crate::i18n::tr("Alarms: BOOL variables only")).color(theme::muted()));
                }
                if let Some((name, _)) = first_instance {
                    ui.label(
                        RichText::new(crate::i18n::format(
                            "Template: pick the variable of {}; its parameter values become {parameters} for all instances.",
                            &[name.as_str()],
                        ))
                        .color(theme::muted()),
                    );
                }
                ui.add(
                    crate::theme::field(filter)
                        .hint_text(crate::theme::hint(crate::i18n::tr("Search variables…")))
                        .desired_width(f32::INFINITY),
                );
                ui.separator();
                let current = match first_instance {
                    Some((_, values)) => plc_studio::visu_template::fill(binding.trim(), values)
                        .unwrap_or_else(|_| binding.trim().to_owned()),
                    None => binding.trim().to_owned(),
                };
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    if filter.trim().is_empty() {
                        let tree = catalog.tree(only_bool);
                        if tree.count() == 0 {
                            ui.weak(crate::i18n::tr("No matching variables."));
                        }
                        symbol_tree(ui, "", &tree, &current, &mut picked);
                    } else {
                        let mut shown = 0;
                        for entry in catalog.matches(filter, only_bool).take(MAX_SYMBOL_MATCHES) {
                            symbol_leaf(ui, &entry.path, entry, &current, &mut picked);
                            shown += 1;
                        }
                        if shown == 0 {
                            ui.weak(crate::i18n::tr("No matching variables."));
                        } else if shown == MAX_SYMBOL_MATCHES {
                            ui.weak(crate::i18n::tr("More matches – refine the search."));
                        }
                    }
                });
            });
        let chosen = picked.is_some();
        let picked = picked.map(|path| match first_instance {
            Some((_, values)) => plc_studio::visu_template::generalize(&path, values),
            None => path,
        });
        let changed = match picked {
            Some(path) if *binding != path => {
                *binding = path;
                true
            }
            _ => false,
        };
        if !open || chosen {
            self.browse = None;
        }
        changed
    }

    fn inspector_fields(&mut self, ui: &mut egui::Ui, design: &mut Design) -> bool {
        let mut changed = false;
        let canvas = design.canvas;
        let (canvas_width, canvas_height) = canvas.dimensions();
        let Some(index) = self.selected.filter(|&index| index < design.widgets.len()) else {
            ui.weak(crate::i18n::tr("Select a component on the canvas or in Layers."));
            return false;
        };
        let properties_tab = self.inspector_tab == InspectorTab::Properties;
        let query = self.properties_filter.trim().to_lowercase();
        let searching = properties_tab && !query.is_empty();
        let matches = |terms: &[&str]| !searching || palette_matches(&query, terms);
        let kind = design.widgets[index].preset.kind;
        let rail_button = self.selected_rail_button(index, &design.widgets[index]);
        let widget_selected = rail_button.is_none();
        let panel_id = kind == Kind::Panel && matches(&["panel id", "panel identifier"]);
        let general = matches(&[
            "general",
            "title tittel name navn",
            "type kind",
            "visible visibility synlig skjul",
        ]) || (kind != Kind::Panel && matches(&["show in panel vis i panel"]))
            || (design.widgets[index].preset.default_sample().is_some()
                && matches(&["sample value eksempelverdi"]))
            || (kind == Kind::Image && matches(&["picture image fit bilde"]))
            || (matches!(kind, Kind::Button | Kind::ButtonRail)
                && matches(&[
                    "default button margin standardmarg",
                    "rail layout orientation retning",
                ]));
        let geometry = matches(&[
            "position size",
            "width bredde height høyde",
            "posisjon størrelse",
            "lock aspect ratio proporsjonslås",
            "lock layout lås plassering posisjon",
            "x",
            "y",
            "w",
            "h",
        ]);
        let has_buttons = rail_button.is_some()
            || (kind == Kind::Button && !design.widgets[index].preset.actions.is_empty());
        let appearance = has_buttons
            && matches(&[
                "appearance utseende",
                "button label etikett tekst",
                "tooltip hjelpetekst",
                "icon ikon lucide",
            ]);
        let layout = has_buttons
            && (matches(&[
                "button layout knappelayout",
                "margin margins marg venstre høyre topp bunn",
            ]) || (kind == Kind::ButtonRail
                && matches(&[
                    "align alignment justering",
                    "button position size bredde høyde",
                    "x",
                    "y",
                ])));
        if searching
            && !(panel_id || (widget_selected && (general || geometry)) || appearance || layout)
        {
            ui.weak(crate::i18n::tr("No matching properties."));
            return false;
        }
        if properties_tab && panel_id {
            if section_header(ui, "visu-panel-identity", crate::i18n::tr("Panel"), searching) {
                let current = &design.widgets[index].panel;
                if self
                    .panel_id_draft
                    .as_ref()
                    .is_none_or(|(owner, id, _)| *owner != index || id != current)
                {
                    self.panel_id_draft = Some((index, current.clone(), current.clone()));
                }
                let (_, original, draft) = self.panel_id_draft.as_mut().unwrap();
                let mut apply = false;
                property_row(ui, crate::i18n::tr("Panel ID"), |ui| {
                    let ready = draft.trim() != original.trim();
                    let width = ui.available_width() - 58.;
                    let field = ui.add_sized(
                        [width.max(60.), 22.],
                        crate::theme::field(draft).char_limit(64),
                    );
                    apply |= ready
                        && field.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    apply |= ui
                        .add_enabled(ready, egui::Button::new(crate::i18n::tr("Apply")))
                        .on_hover_text(crate::i18n::tr("Apply panel ID"))
                        .clicked();
                });
                if apply {
                    match design.rename_panel(index, draft) {
                        Ok(true) => {
                            self.active_panel = draft.trim().to_owned();
                            self.panel_id_draft = None;
                            self.message.clear();
                            changed = true;
                        }
                        Ok(false) => {}
                        Err(error) => self.message = error,
                    }
                }
                ui.add_space(6.);
            }
        } else {
            self.panel_id_draft = None;
        }
        let panels: Vec<String> = design.panel_keys().into_iter().map(str::to_owned).collect();
        let other_images = design.image_chars() - design.widgets[index].preset.image.len();
        let widget = &mut design.widgets[index];
        let actions_tab = self.inspector_tab == InspectorTab::Actions;
        let is_button = matches!(widget.preset.kind, Kind::Button | Kind::ButtonRail);
        if actions_tab && (!is_button || (kind == Kind::ButtonRail && widget_selected)) {
            ui.weak(crate::i18n::tr("Select a button to configure its action."));
            return false;
        }
        if actions_tab && panels.is_empty() {
            ui.weak(crate::i18n::tr("Set a Panel ID on a Panel to create a destination."));
        }
        if properties_tab
            && widget_selected
            && general
            && section_header(ui, "visu-widget-general", "General", searching)
        {
            let optional_title = matches!(widget.preset.kind, Kind::Button | Kind::ButtonRail);
            let edit_title = self.title_editor == Some(index);
            property_row(ui, crate::i18n::tr("Title"), |ui| {
                if optional_title && widget.preset.title.trim().is_empty() && !edit_title {
                    if ui.small_button(crate::i18n::tr("Add title")).clicked() {
                        self.title_editor = Some(index);
                    }
                    return;
                }
                let width = ui.available_width() - if optional_title { 32. } else { 0. };
                let field = ui.add_sized(
                    [width.max(60.), 22.],
                    crate::theme::field(&mut widget.preset.title).char_limit(80),
                );
                changed |= field.changed();
                if edit_title && !field.has_focus() && !field.lost_focus() {
                    field.request_focus();
                }
                self.title_editor = None;
                if optional_title && tool_button(ui, "x", crate::i18n::tr("Remove title"), true, false).clicked() {
                    widget.preset.title.clear();
                    self.title_editor = None;
                    changed = true;
                } else if optional_title
                    && (field.has_focus() || (edit_title && !field.lost_focus()))
                    && widget.preset.title.trim().is_empty()
                {
                    self.title_editor = Some(index);
                }
            });
            property_row(ui, crate::i18n::tr("Type"), |ui| {
                ui.label(crate::i18n::tr(widget.preset.kind.label()));
            });
            // What a component shows is the first a user looks for (0.999.389).
            if one_variable(widget.preset.kind) {
                changed |= self.binding_field(ui, &mut widget.preset.binding, Browse::Widget(index), false);
                if widget.preset.binding.trim().is_empty() {
                    crate::theme::note(ui, crate::i18n::tr("Choose a variable with …, and the component shows its value in the program."));
                }
            }
            if widget.preset.kind != Kind::Panel {
                property_row(ui, crate::i18n::tr("Visible"), |ui| {
                    let mut visible = !widget.hidden;
                    if ui.checkbox(&mut visible, "").changed() {
                        widget.hidden = !visible;
                        changed = true;
                    }
                });
            }
            if let Some(default) = widget.preset.default_sample() {
                property_row(ui, crate::i18n::tr("Sample value"), |ui| {
                    changed |= ui
                        .add_sized(
                            [ui.available_width(), 22.],
                            crate::theme::field(&mut widget.preset.sample)
                                .hint_text(crate::theme::hint(default))
                                .char_limit(MAX_SAMPLE_CHARS),
                        )
                        .changed();
                });
            }
            if widget.preset.kind == Kind::Image {
                property_row(ui, crate::i18n::tr("Picture"), |ui| {
                    let empty = widget.preset.image.is_empty();
                    if ui
                        .button(if empty { crate::i18n::tr("Choose…") } else { crate::i18n::tr("Replace…") })
                        .on_hover_text(crate::i18n::tr("PNG, JPEG or BMP. Large pictures are scaled down."))
                        .clicked()
                    {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Picture", &["png", "jpg", "jpeg", "bmp"])
                            .pick_file()
                        {
                            match ImageData::from_file(&path) {
                                Ok(image)
                                    if other_images + image.len() > MAX_DESIGN_IMAGE_CHARS =>
                                {
                                    self.message =
                                        crate::i18n::tr("Pictures in this design would exceed 6 MiB in total.")
                                            .into();
                                }
                                Ok(image) => {
                                    widget.preset.image = image;
                                    self.message.clear();
                                    changed = true;
                                }
                                Err(error) => self.message = error,
                            }
                        }
                    }
                    if !empty && tool_button(ui, "x", crate::i18n::tr("Remove picture"), true, false).clicked() {
                        widget.preset.image = ImageData::default();
                        changed = true;
                    }
                });
                property_row(ui, crate::i18n::tr("Fit"), |ui| {
                    egui::ComboBox::from_id_salt("visu-image-fit")
                        .selected_text(crate::i18n::tr(widget.preset.image_fit.label()))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for fit in ImageFit::ALL {
                                changed |= ui
                                    .selectable_value(&mut widget.preset.image_fit, fit, crate::i18n::tr(fit.label()))
                                    .changed();
                            }
                        });
                });
            }
            if widget.preset.kind != Kind::Panel {
                property_row(ui, crate::i18n::tr("Show in panel"), |ui| {
                    let width = ui.available_width();
                    if panel_picker(ui, "widget-panel", &mut widget.panel, &panels, true, width) {
                        if !widget.panel.trim().is_empty() {
                            self.active_panel = widget.panel.trim().to_owned();
                        }
                        changed = true;
                    }
                });
            }
            if widget.preset.kind == Kind::ButtonRail {
                property_row(ui, crate::i18n::tr("Rail layout"), |ui| {
                    let mut selected_layout = widget.preset.rail_layout;
                    egui::ComboBox::from_id_salt("rail-layout")
                        .selected_text(crate::i18n::tr(selected_layout.label()))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for layout in RailLayout::ALL {
                                ui.selectable_value(&mut selected_layout, layout, crate::i18n::tr(layout.label()));
                            }
                        });
                    changed |= set_rail_layout(widget, selected_layout);
                });
            }
            if !free_rail_fits(widget) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    crate::i18n::tr("Free placement needs more room. Buttons are stacked until they fit."),
                );
            }
            if matches!(widget.preset.kind, Kind::Button | Kind::ButtonRail) {
                property_row(ui, crate::i18n::tr("Default margin"), |ui| {
                    changed |= ui
                        .add_sized(
                            [ui.available_width(), 22.],
                            egui::DragValue::new(&mut widget.preset.button_margin)
                                .range(0..=24)
                                .suffix(" px"),
                        )
                        .on_hover_text(crate::i18n::tr("Default button margin"))
                        .changed();
                });
            }
            ui.add_space(6.);
        }
        if properties_tab
            && widget_selected
            && section_header(ui, "visu-widget-style", crate::i18n::tr("Style"), searching)
        {
            let button = matches!(widget.preset.kind, Kind::Button | Kind::ButtonRail);
            let style = widget.preset.style.get_or_insert_with(Default::default);
            changed |= style_color(ui, crate::i18n::tr("Background"), &mut style.background);
            changed |= style_color(ui, crate::i18n::tr("Border"), &mut style.border);
            property_row(ui, crate::i18n::tr("Border width"), |ui| {
                changed |= optional_size(ui, &mut style.border_width, 12);
            });
            property_row(ui, crate::i18n::tr("Corner radius"), |ui| {
                changed |= optional_size(ui, &mut style.radius, 60);
            });
            changed |= style_color(ui, crate::i18n::tr("Text"), &mut style.text);
            if button {
                changed |= style_color(ui, crate::i18n::tr("Button background"), &mut style.button_background);
                changed |= style_color(ui, crate::i18n::tr("Button text"), &mut style.button_text);
            }
            if *style == Default::default() {
                widget.preset.style = None;
            } else if ui.small_button(crate::i18n::tr("Use the theme")).clicked() {
                widget.preset.style = None;
                changed = true;
            }
            ui.add_space(6.);
        }
        if properties_tab
            && widget_selected
            && geometry
            && section_header(ui, "visu-widget-geometry", "Position & Size", searching)
        {
            property_row(ui, crate::i18n::tr("Lock position"), |ui| {
                changed |= ui
                    .checkbox(&mut widget.layout_locked, "")
                    .on_hover_text(crate::i18n::tr("Lock position and size"))
                    .changed();
            });
            ui.add_enabled_ui(!widget.layout_locked, |ui| {
                let (mut width, mut height) = (widget.width, widget.height);
                let (min_width, min_height) = widget.minimum_size();
                let (max_width, max_height) = (canvas_width - widget.x, canvas_height - widget.y);
                let (max_x, max_y) = (canvas_width - widget.width, canvas_height - widget.height);
                changed |= pair_row(
                    ui,
                    ("X", &mut widget.x, 0..=max_x),
                    ("Y", &mut widget.y, 0..=max_y),
                );
                changed |= pair_row(
                    ui,
                    ("W", &mut width, min_width..=max_width),
                    ("H", &mut height, min_height..=max_height),
                );
                if (width, height) != (widget.width, widget.height) {
                    widget.resize(width as i32, height as i32, canvas);
                }
                property_row(ui, crate::i18n::tr("Lock aspect ratio"), |ui| {
                    let mut locked = widget.locked_aspect.is_some();
                    if ui.checkbox(&mut locked, "").changed() {
                        widget.locked_aspect = locked.then_some([widget.width, widget.height]);
                        changed = true;
                    }
                });
            });
            ui.add_space(6.);
        }
        if (rail_button.is_some() || kind == Kind::Button)
            && (actions_tab || (properties_tab && (!searching || appearance || layout)))
        {
            let button = rail_button.unwrap_or(0);
            let existing_position = (button < widget.preset.actions.len()).then(|| {
                let rect = Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(widget.width as f32, widget.height as f32),
                );
                action_rect(widget, rect, button, 1.).min
            });
            let rail = widget.preset.kind == Kind::ButtonRail;
            let rail_layout = widget.preset.rail_layout;
            let default_margin = widget.preset.button_margin;
            let actions = &mut widget.preset.actions;
            let mut requested_position = None;
            if let Some(action) = actions.get_mut(button) {
                if actions_tab {
                    if section_header(ui, "visu-button-action", "On click", false) {
                        property_row(ui, crate::i18n::tr("Open panel"), |ui| {
                            let width = ui.available_width();
                            changed |= panel_picker(
                                ui,
                                "action-target",
                                &mut action.target,
                                &panels,
                                true,
                                width,
                            );
                        });
                        let target = action.target.trim();
                        if !target.is_empty() {
                            if panels.iter().any(|panel| panel == target) {
                                if ui.small_button(crate::i18n::tr("Edit target panel")).clicked() {
                                    let target = target.to_owned();
                                    self.selected = design.widgets.iter().position(|widget| {
                                        widget.preset.kind == Kind::Panel
                                            && widget.panel.trim() == target
                                    });
                                    self.active_panel = target;
                                    self.inspector_tab = InspectorTab::Properties;
                                    self.selected_button = None;
                                    self.context_button = None;
                                    return changed;
                                }
                            } else {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    crate::i18n::tr("Target panel is missing."),
                                );
                            }
                        }
                    }
                    if section_header(ui, "visu-button-command", crate::i18n::tr("Write to PLC"), false) {
                        let current = action.command.as_ref().map(|command| command.kind);
                        property_row(ui, crate::i18n::tr("Command"), |ui| {
                            let text = current.map_or(crate::i18n::tr("None"), |kind| crate::i18n::tr(kind.label()));
                            egui::ComboBox::from_id_salt("action-command")
                                .selected_text(text)
                                .width(ui.available_width())
                                .show_ui(ui, |ui| {
                                    if ui.selectable_label(current.is_none(), crate::i18n::tr("None")).clicked() {
                                        action.command = None;
                                        changed = true;
                                    }
                                    for kind in CommandKind::ALL {
                                        if ui
                                            .selectable_label(current == Some(kind), crate::i18n::tr(kind.label()))
                                            .clicked()
                                        {
                                            let mut command = action.command.take().unwrap_or_default();
                                            command.kind = kind;
                                            action.command = Some(command);
                                            changed = true;
                                        }
                                    }
                                });
                        });
                        if let Some(command) = &mut action.command {
                            property_row(ui, crate::i18n::tr("Variable"), |ui| {
                                changed |= ui
                                    .add_sized(
                                        [ui.available_width(), 22.],
                                        crate::theme::field(&mut command.path)
                                            .char_limit(160)
                                            .hint_text(crate::theme::hint("MainInstance.PUMP_START")),
                                    )
                                    .changed();
                            });
                            let path = command.path.trim();
                            if path.is_empty() {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    crate::i18n::tr("Choose the variable the button writes."),
                                );
                            } else if self
                                .symbols
                                .as_ref()
                                .is_some_and(|(_, catalog)| catalog.find(path).is_none())
                            {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    crate::i18n::tr("Not a variable of the last build."),
                                );
                            } else {
                                self.overwritten_warning(ui, path);
                            }
                            if command.kind == CommandKind::Value {
                                property_row(ui, crate::i18n::tr("Value"), |ui| {
                                    changed |= ui
                                        .add_sized(
                                            [ui.available_width(), 22.],
                                            crate::theme::field(&mut command.value)
                                                .char_limit(64)
                                                .hint_text(crate::theme::hint("21.5")),
                                        )
                                        .changed();
                                });
                            }
                            changed |= ui
                                .checkbox(&mut command.confirm, crate::i18n::tr("Ask the operator to confirm"))
                                .changed();
                            changed |= role_choice(ui, "visu-command-role", &mut command.level);
                            ui.weak(crate::i18n::tr(
                                "Written through the HMI gateway when it runs with --allow-writes. Inactive in the preview.",
                            ));
                        }
                    }
                    return changed;
                }
                if appearance && section_header(ui, "visu-button-appearance", crate::i18n::tr("Appearance"), searching)
                {
                    property_row(ui, crate::i18n::tr("Label"), |ui| {
                        changed |= ui
                            .add_sized(
                                [ui.available_width(), 22.],
                                crate::theme::field(&mut action.label).char_limit(64),
                            )
                            .changed();
                    });
                    property_row(ui, crate::i18n::tr("Tooltip"), |ui| {
                        changed |= ui
                            .add_sized(
                                [ui.available_width(), 22.],
                                crate::theme::field(&mut action.tooltip).char_limit(160),
                            )
                            .changed();
                    });
                    property_row(ui, crate::i18n::tr("Icon"), |ui| {
                        changed |= icon_picker(ui, &mut action.icon, &mut self.icon_filter);
                    });
                    ui.add_space(6.);
                }
                if layout && section_header(ui, "visu-button-layout", "Button layout", searching) {
                    if rail {
                        let old_alignment = action.alignment;
                        if rail_layout == RailLayout::Auto {
                            let choices = [
                                (ButtonAlignment::Center, crate::i18n::tr("Center")),
                                (ButtonAlignment::Top, crate::i18n::tr("Top")),
                                (ButtonAlignment::Bottom, crate::i18n::tr("Bottom")),
                                (ButtonAlignment::Left, crate::i18n::tr("Left")),
                                (ButtonAlignment::Right, crate::i18n::tr("Right")),
                                (ButtonAlignment::None, crate::i18n::tr("None")),
                            ];
                            let label = choices
                                .iter()
                                .find(|(value, _)| *value == old_alignment)
                                .map_or(crate::i18n::tr("Center"), |(_, label)| *label);
                            property_row(ui, crate::i18n::tr("Align"), |ui| {
                                egui::ComboBox::from_id_salt("rail-button-alignment")
                                    .selected_text(label)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for (value, label) in choices {
                                            changed |= ui
                                                .selectable_value(
                                                    &mut action.alignment,
                                                    value,
                                                    label,
                                                )
                                                .changed();
                                        }
                                    });
                            });
                        }
                        if rail_layout.button_is_free(action.alignment) {
                            if !self.hide_margin_guides {
                                ui.weak(crate::i18n::tr("Dashed outline shows button margins."));
                            }
                            let origin = existing_position.unwrap_or_default();
                            let mut position = ButtonPosition {
                                x: origin.x.round() as u32,
                                y: origin.y.round() as u32,
                            };
                            let moved = pair_row(
                                ui,
                                ("X", &mut position.x, 0..=widget.width),
                                ("Y", &mut position.y, 0..=widget.height),
                            );
                            if moved || old_alignment != action.alignment {
                                requested_position = Some(position);
                            }
                        }
                        property_row(ui, crate::i18n::tr("Button size"), |ui| {
                            let width = ((ui.available_width() - 32. - 3. * 4.) / 2.).max(36.);
                            ui.spacing_mut().item_spacing.x = 4.;
                            for (label, size, max) in [
                                ("W", &mut action.width, 1920),
                                ("H", &mut action.height, 1080),
                            ] {
                                ui.label(RichText::new(label).color(theme::muted()));
                                let mut value = size.unwrap_or_default();
                                if ui
                                    .add_sized(
                                        [width, 22.],
                                        egui::DragValue::new(&mut value)
                                            .range(0..=max)
                                            .custom_formatter(|value, _| {
                                                if value == 0. {
                                                    crate::i18n::tr("Automatic").into()
                                                } else {
                                                    format!("{value:.0}")
                                                }
                                            }),
                                    )
                                    .on_hover_text(crate::i18n::tr("Button size in px · 0 is automatic"))
                                    .changed()
                                {
                                    *size = (value > 0).then_some(value.max(16));
                                    changed = true;
                                }
                            }
                        });
                    }
                    let mut margins = action
                        .margins
                        .unwrap_or_else(|| ButtonMargins::uniform(default_margin));
                    let mut margins_changed = false;
                    for (label, (first, second)) in [
                        ("Margin L / R", (&mut margins.left, &mut margins.right)),
                        ("Margin T / B", (&mut margins.top, &mut margins.bottom)),
                    ] {
                        property_row(ui, crate::i18n::tr(label), |ui| {
                            let width = ((ui.available_width() - 4.) / 2.).max(36.);
                            ui.spacing_mut().item_spacing.x = 4.;
                            for value in [first, second] {
                                margins_changed |= ui
                                    .add_sized(
                                        [width, 22.],
                                        egui::DragValue::new(value).range(0..=24).suffix(" px"),
                                    )
                                    .changed();
                            }
                        });
                    }
                    if margins_changed {
                        action.margins = Some(margins);
                        changed = true;
                    }
                    if action.margins.is_some() && ui.small_button(crate::i18n::tr("Use default margins")).clicked()
                    {
                        action.margins = None;
                        changed = true;
                    }
                    ui.add_space(6.);
                }
            }
            if let Some(position) = requested_position {
                changed |= move_free_button(widget, button, position);
            }
            if actions_tab {
                ui.weak(crate::i18n::tr("Add a button from the canvas toolbar to configure its action."));
                return changed;
            }
            if rail_button.is_some() {
                return changed;
            }
        }
        if self.inspector_tab == InspectorTab::Bindings {
            let widget_index = index;
            if section_header(ui, "visu-widget-visibility", crate::i18n::tr("Visibility"), false) {
                property_row(ui, crate::i18n::tr("Visible when"), |ui| {
                    changed |= ui
                        .add_sized(
                            [ui.available_width(), 22.],
                            crate::theme::field(&mut widget.visible_when)
                                .char_limit(160)
                                .hint_text(crate::theme::hint(crate::i18n::tr("Always, or a BOOL"))),
                        )
                        .changed();
                });
                let path = widget.visible_when.trim();
                if !path.is_empty()
                    && self.symbols.as_ref().is_some_and(|(_, catalog)| catalog.find(path).is_none())
                {
                    ui.colored_label(ui.visuals().warn_fg_color, crate::i18n::tr("Not a variable of the last build."));
                }
                ui.weak(crate::i18n::tr(
                    "With live values the component is shown only while this signal is on; in the editor it is always shown.",
                ));
            }
            if widget.preset.kind == Kind::EnergyFlow {
                let mut separate = !widget.preset.rows.is_empty();
                if section_header(ui, "visu-energy-branches", crate::i18n::tr("Branches"), false) {
                    if ui
                        .checkbox(&mut separate, crate::i18n::tr("Bind each branch separately"))
                        .on_hover_text(crate::i18n::tr(
                            "One variable per branch, such as a REAL in kW. Positive PV, battery and grid feed the hub; a positive load draws from it.",
                        ))
                        .changed()
                    {
                        widget.preset.rows = if separate {
                            ENERGY_BRANCHES
                                .iter()
                                .map(|label| DataRow { label: (*label).into(), ..Default::default() })
                                .collect()
                        } else {
                            Vec::new()
                        };
                        changed = true;
                    }
                    if separate {
                        widget.preset.rows.resize_with(ENERGY_BRANCHES.len(), DataRow::default);
                        for (row_index, branch) in ENERGY_BRANCHES.iter().enumerate() {
                            ui.push_id(("visu-energy-branch", row_index), |ui| {
                                ui.strong(crate::i18n::tr(branch));
                                let row = &mut widget.preset.rows[row_index];
                                changed |= self.binding_field(
                                    ui,
                                    &mut row.binding,
                                    Browse::Row(widget_index, row_index),
                                    false,
                                );
                                property_row(ui, crate::i18n::tr("Unit"), |ui| {
                                    changed |= ui
                                        .add_sized(
                                            [ui.available_width(), 22.],
                                            crate::theme::field(&mut row.unit)
                                                .char_limit(16)
                                                .hint_text(crate::theme::hint("kW")),
                                        )
                                        .changed();
                                });
                                changed |= decimals_row(ui, &mut row.decimals);
                            });
                        }
                        return changed;
                    }
                }
                if separate {
                    return changed;
                }
            }
            if widget.preset.kind == Kind::Parameters {
                changed |= self.recipe_choice(ui, &mut widget.preset.plc_recipes);
                // The recipe rows are Studio's: kept first and out of the editor.
                let plc: Vec<DataRow> = widget.preset.rows.iter().filter(|r| r.plc).cloned().collect();
                let mut own: Vec<DataRow> = widget.preset.rows.iter().filter(|r| !r.plc).cloned().collect();
                if !plc.is_empty() {
                    ui.weak(crate::i18n::format("{} rows for the recipes come first; Studio keeps them in step with the Recipe Manager.", &[&plc.len().to_string()]));
                }
                changed |= self.parameter_rows(ui, widget_index, &mut own);
                let mut rows = plc;
                rows.extend(own);
                if rows != widget.preset.rows {
                    widget.preset.rows = rows;
                }
                return changed;
            }
            if widget.preset.kind == Kind::StatusList {
                let rows = &mut widget.preset.rows;
                if section_header(ui, "visu-status-lamps", crate::i18n::tr("Lamps"), false) {
                    if rows.is_empty() {
                        ui.weak(crate::i18n::tr(
                            "Add a lamp for each signal, such as a BOOL. Without lamps the list reads one text value, for example Pump=on | Heater=fault.",
                        ));
                    }
                    let mut remove = None;
                    for (index, row) in rows.iter_mut().enumerate() {
                        ui.push_id(("visu-status-lamp", index), |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(format!("{} {}", crate::i18n::tr("Lamp"), index + 1));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                                        remove = Some(index);
                                    }
                                });
                            });
                            property_row(ui, crate::i18n::tr("Name"), |ui| {
                                changed |= ui
                                    .add_sized(
                                        [ui.available_width(), 22.],
                                        crate::theme::field(&mut row.label).char_limit(64),
                                    )
                                    .changed();
                            });
                            changed |= self.binding_field(
                                ui,
                                &mut row.binding,
                                Browse::Row(widget_index, index),
                                false,
                            );
                            let colours = [
                                (Severity::Info, crate::i18n::tr("Green")),
                                (Severity::Medium, crate::i18n::tr("Yellow")),
                                (Severity::High, crate::i18n::tr("Red")),
                            ];
                            if row.severity == Severity::Low {
                                row.severity = Severity::Info;
                            }
                            property_row(ui, crate::i18n::tr("Colour when on"), |ui| {
                                let current = colours
                                    .iter()
                                    .find(|(severity, _)| *severity == row.severity)
                                    .map_or("", |(_, label)| *label);
                                egui::ComboBox::from_id_salt("lamp-colour")
                                    .selected_text(current)
                                    .width(ui.available_width())
                                    .show_ui(ui, |ui| {
                                        for (severity, label) in colours {
                                            changed |= ui
                                                .selectable_value(&mut row.severity, severity, label)
                                                .changed();
                                        }
                                    });
                            });
                            ui.separator();
                        });
                    }
                    if let Some(index) = remove {
                        rows.remove(index);
                        changed = true;
                    }
                    if ui
                        .add_enabled(rows.len() < MAX_DATA_ROWS, egui::Button::new(crate::i18n::tr("Add lamp")))
                        .clicked()
                    {
                        rows.push(DataRow {
                            label: crate::i18n::tr("Lamp").into(),
                            severity: Severity::Info,
                            ..Default::default()
                        });
                        changed = true;
                    }
                }
                if !widget.preset.rows.is_empty() {
                    return changed;
                }
            }
            if matches!(widget.preset.kind, Kind::Table | Kind::AlarmList) {
                let alarms = widget.preset.kind == Kind::AlarmList;
                if alarms {
                    // Studio 0.999.196: the PLC's alarm configuration in the list.
                    changed |= ui
                        .checkbox(&mut widget.preset.plc_alarms, crate::i18n::tr("Alarms from the PLC's alarm configuration"))
                        .on_hover_text(crate::i18n::tr("The list shows the alarms evaluated in the PLC program. The PLC owns their state: acknowledging writes Alarm_<Name>_Ack, which needs writes on the HMI gateway."))
                        .changed();
                    let from_plc = widget.preset.rows.iter().filter(|row| row.plc).count();
                    if widget.preset.plc_alarms {
                        ui.weak(if from_plc == 0 {
                            crate::i18n::tr("No PLC alarms yet: add them with Add object → Alarm configuration … under the PLC.").to_owned()
                        } else {
                            crate::i18n::format("{} alarms from the PLC, kept in step with its alarm configuration.", &[&from_plc.to_string()])
                        });
                    }
                }
                let rows = &mut widget.preset.rows;
                let title = if alarms { "Alarms" } else { "Rows" };
                if section_header(ui, "visu-widget-rows", title, false) {
                    if rows.iter().all(|row| row.plc) {
                        ui.weak(if alarms {
                            crate::i18n::tr("Add an alarm and bind it to a BOOL signal. It is listed while the signal is on.")
                        } else {
                            crate::i18n::tr("Add a row for each signal value to show.")
                        });
                    }
                    let mut remove = None;
                    for (index, row) in rows.iter_mut().enumerate() {
                        // PLC alarms come from the alarm configuration, not from here.
                        if row.plc {
                            continue;
                        }
                        ui.push_id(("visu-data-row", index), |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(format!(
                                    "{} {}",
                                    if alarms { crate::i18n::tr("Alarm") } else { crate::i18n::tr("Row") },
                                    index + 1
                                ));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                                            remove = Some(index);
                                        }
                                    },
                                );
                            });
                            property_row(ui, if alarms { crate::i18n::tr("Message") } else { crate::i18n::tr("Name") }, |ui| {
                                changed |= ui
                                    .add_sized(
                                        [ui.available_width(), 22.],
                                        crate::theme::field(&mut row.label).char_limit(64),
                                    )
                                    .changed();
                            });
                            changed |= self.binding_field(
                                ui,
                                &mut row.binding,
                                Browse::Row(widget_index, index),
                                alarms,
                            );
                            if alarms {
                                property_row(ui, crate::i18n::tr("Severity"), |ui| {
                                    egui::ComboBox::from_id_salt("severity")
                                        .selected_text(crate::i18n::tr(row.severity.label()))
                                        .width(ui.available_width())
                                        .show_ui(ui, |ui| {
                                            for severity in Severity::ALL {
                                                changed |= ui
                                                    .selectable_value(
                                                        &mut row.severity,
                                                        severity,
                                                        severity.label(),
                                                    )
                                                    .changed();
                                            }
                                        });
                                });
                            } else {
                                property_row(ui, crate::i18n::tr("Unit"), |ui| {
                                    changed |= ui
                                        .add_sized(
                                            [ui.available_width(), 22.],
                                            crate::theme::field(&mut row.unit)
                                                .char_limit(16),
                                        )
                                        .changed();
                                });
                                changed |= decimals_row(ui, &mut row.decimals);
                            }
                            ui.separator();
                        });
                    }
                    if let Some(index) = remove {
                        rows.remove(index);
                        changed = true;
                    }
                    if ui
                        .add_enabled(
                            rows.iter().filter(|row| !row.plc).count() < MAX_DATA_ROWS,
                            egui::Button::new(if alarms { crate::i18n::tr("Add alarm") } else { "Add row" }),
                        )
                        .clicked()
                    {
                        rows.push(DataRow {
                            label: if alarms { "New alarm" } else { crate::i18n::tr("Value") }.into(),
                            ..Default::default()
                        });
                        changed = true;
                    }
                }
                return changed;
            }
            if !widget.preset.kind.bindable() {
                ui.weak(crate::i18n::tr("This component has no supported signal binding."));
                return false;
            }
            if section_header(ui, "visu-widget-binding", "Signal", false) {
                changed |= self.binding_field(
                    ui,
                    &mut widget.preset.binding,
                    Browse::Widget(widget_index),
                    false,
                );
            }
            if widget.preset.kind == Kind::Numeric {
                property_row(ui, crate::i18n::tr("Unit"), |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        egui::ComboBox::from_id_salt("visu-unit-presets")
                            .selected_text("")
                            .width(26.)
                            .show_ui(ui, |ui| {
                                for unit in COMMON_UNITS {
                                    if ui.selectable_label(widget.preset.unit == *unit, *unit).clicked() {
                                        widget.preset.unit = (*unit).to_owned();
                                        changed = true;
                                    }
                                }
                            })
                            .response
                            .on_hover_text(crate::i18n::tr("Common units"));
                        changed |= ui
                            .add_sized(
                                [ui.available_width(), 22.],
                                crate::theme::field(&mut widget.preset.unit)
                                    .char_limit(16)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("None, e.g. °C"))),
                            )
                            .changed();
                    });
                });
                changed |= decimals_row(ui, &mut widget.preset.decimals);
            }
            if widget.preset.kind == Kind::Pipe && section_header(ui, "visu-pipe-course", crate::i18n::tr("Course"), false) {
                if widget.preset.points.len() < 2 {
                    if ui.button(crate::i18n::tr("Make a bend")).clicked() {
                        widget.bend_pipe(canvas);
                        changed = true;
                    }
                    ui.weak(crate::i18n::tr("A straight pipe follows its shape. A bend gives it points you drag on the canvas."));
                } else {
                    let mut remove = None;
                    let count = widget.preset.points.len();
                    let (width, height) = (widget.width, widget.height);
                    for (point_index, point) in widget.preset.points.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}", point_index + 1));
                            changed |= ui.add(egui::DragValue::new(&mut point[0]).range(0..=width).prefix("X ")).changed();
                            changed |= ui.add(egui::DragValue::new(&mut point[1]).range(0..=height).prefix("Y ")).changed();
                            if count > 2 && tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                                remove = Some(point_index);
                            }
                        });
                    }
                    if let Some(point_index) = remove {
                        widget.preset.points.remove(point_index);
                        changed = true;
                    }
                    ui.weak(crate::i18n::tr("Drag an end onto a pump, valve, tank, fan, damper or another pipe to attach it."));
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(count < plc_studio::visu_design::MAX_PIPE_POINTS, egui::Button::new(crate::i18n::tr("Add a point")))
                            .clicked()
                        {
                            // Halfway along the last stretch.
                            let [a, b] = [widget.preset.points[count - 2], widget.preset.points[count - 1]];
                            widget.preset.points.insert(count - 1, [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]);
                            changed = true;
                        }
                        if ui.button(crate::i18n::tr("Straight pipe")).clicked() {
                            widget.preset.points.clear();
                            changed = true;
                        }
                    });
                    ui.weak(crate::i18n::tr("The flow runs from the first point to the last when the value is positive."));
                }
            }
            if widget.preset.kind == Kind::Pipe {
                changed |= ui
                    .checkbox(&mut widget.preset.duct, crate::i18n::tr("Ventilation duct (wide, square ends)"))
                    .changed();
                changed |= ui
                    .checkbox(&mut widget.preset.reverse_flow, crate::i18n::tr("Reverse the flow direction"))
                    .on_hover_text(crate::i18n::tr("A positive value flows from the last point to the first. A pipe without a binding takes its flow from the pump or fan it is attached to."))
                    .changed();
                property_row(ui, crate::i18n::tr("Full flow at"), |ui| {
                    changed |= ui
                        .add_sized(
                            [ui.available_width(), 22.],
                            crate::theme::field(&mut widget.preset.flow_scale)
                                .char_limit(32)
                                .hint_text(crate::theme::hint(crate::i18n::tr("Steady speed, or e.g. 100"))),
                        )
                        .changed();
                });
                ui.weak(crate::i18n::tr(
                    "The flow moves faster or slower with the value; at this value it moves at full speed. The sign gives the direction.",
                ));
            }
            if widget.preset.kind.takes_limits()
                && section_header(ui, "visu-widget-limits", crate::i18n::tr("Limits"), false)
            {
                let limits = widget.preset.limits.get_or_insert_with(Limits::default);
                for (label, limit) in limits.fields() {
                    property_row(ui, crate::i18n::tr(label), |ui| {
                        changed |= ui
                            .add_sized(
                                [ui.available_width(), 22.],
                                crate::theme::field(limit)
                                    .char_limit(32)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("No limit"))),
                            )
                            .changed();
                    });
                }
                if !limits.valid() {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        crate::i18n::tr("The limits must be numbers."),
                    );
                }
                ui.weak(crate::i18n::tr(
                    "Beyond a warning limit the value shows yellow, beyond an alarm limit red.",
                ));
                if *limits == Limits::default() {
                    widget.preset.limits = None;
                }
            }
            if widget.preset.kind == Kind::Numeric
                && section_header(ui, "visu-widget-input", crate::i18n::tr("Operator input"), false)
            {
                let mut enabled = widget.preset.input.is_some();
                if ui
                    .checkbox(&mut enabled, crate::i18n::tr("The operator can set the value"))
                    .changed()
                {
                    widget.preset.input = enabled.then(Input::default);
                    changed = true;
                }
                if let Some(input) = &mut widget.preset.input {
                    for (label, limit) in [("Min", &mut input.min), ("Max", &mut input.max)] {
                        property_row(ui, crate::i18n::tr(label), |ui| {
                            changed |= ui
                                .add_sized(
                                    [ui.available_width(), 22.],
                                    crate::theme::field(limit)
                                        .char_limit(32)
                                        .hint_text(crate::theme::hint(crate::i18n::tr("No limit"))),
                                )
                                .changed();
                        });
                    }
                    if !input.valid() {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            crate::i18n::tr("The limits must be numbers, and Min not above Max."),
                        );
                    }
                    changed |= ui
                        .checkbox(&mut input.keypad, crate::i18n::tr("Numeric keypad (touch panels)"))
                        .changed();
                    changed |= ui
                        .checkbox(&mut input.slider, crate::i18n::tr("Slider between Min and Max"))
                        .changed();
                    changed |= role_choice(ui, "visu-input-role", &mut input.level);
                    if input.slider {
                        property_row(ui, crate::i18n::tr("Step"), |ui| {
                            changed |= ui
                                .add_sized(
                                    [ui.available_width(), 22.],
                                    crate::theme::field(&mut input.step)
                                        .char_limit(32)
                                        .hint_text(crate::theme::hint(crate::i18n::tr("Free, or e.g. 0.5"))),
                                )
                                .changed();
                        });
                        if input.slider_range().is_none() {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                crate::i18n::tr("A slider needs Min below Max, and no choices or password."),
                            );
                        }
                    }
                    changed |= ui
                        .checkbox(&mut input.password, crate::i18n::tr("Password or PIN (typed as ●●●●, never shown)"))
                        .on_hover_text(crate::i18n::tr(
                            "The value is never shown or sent to an HMI, and logs show ●●●●. Bind an integer variable that the program checks; leading zeros are lost.",
                        ))
                        .changed();
                    property_row(ui, crate::i18n::tr("Allowed characters"), |ui| {
                        changed |= ui
                            .add_sized(
                                [ui.available_width(), 22.],
                                crate::theme::field(&mut input.allowed)
                                    .char_limit(32)
                                    .hint_text(crate::theme::hint(crate::i18n::tr("Any number, e.g. 0123456789"))),
                            )
                            .changed();
                    });
                    ui.label(crate::i18n::tr("Choices"));
                    let mut remove = None;
                    for (index, option) in input.options.iter_mut().enumerate() {
                        ui.push_id(("visu-input-option", index), |ui| {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(crate::theme::field(&mut option.label).char_limit(32).desired_width(122.).hint_text(crate::theme::hint("Auto")))
                                    .changed();
                                ui.label("=");
                                changed |= ui
                                    .add(crate::theme::field(&mut option.value).char_limit(32).desired_width(72.).hint_text(crate::theme::hint("0")))
                                    .changed();
                                if tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                                    remove = Some(index);
                                }
                            });
                        });
                    }
                    if let Some(index) = remove {
                        input.options.remove(index);
                        changed = true;
                    }
                    if ui
                        .add_enabled(
                            input.options.len() < plc_studio::visu_design::MAX_INPUT_OPTIONS,
                            egui::Button::new(crate::i18n::tr("Add choice")),
                        )
                        .clicked()
                    {
                        let value = input.options.len().to_string();
                        input.options.push(plc_studio::visu_design::InputOption { label: String::new(), value });
                        changed = true;
                    }
                    if !input.options.is_empty() {
                        ui.weak(crate::i18n::tr(
                            "The operator picks a choice instead of typing, and the value shows as its name, for example Auto for 0.",
                        ));
                    }
                    self.overwritten_warning(ui, &widget.preset.binding);
                    ui.weak(crate::i18n::tr(
                        "The operator clicks the value to type a new one. The HMI gateway writes it when it runs with --allow-writes and the value is within the limits.",
                    ));
                }
            }
            return changed;
        }
        widget.move_by(0, 0, canvas);
        widget.clamp_points();
        changed
    }
}

impl Designer {
    /// The rows of a parameter list: type, name, variable and what the type needs.
    /// The parameter list's choice of recipes on the PLC to load and save (Studio 0.999.242).
    fn recipe_choice(&mut self, ui: &mut egui::Ui, chosen: &mut String) -> bool {
        let tr = crate::i18n::tr;
        if self.recipe_names.is_empty() && chosen.is_empty() {
            return false;
        }
        let before = chosen.clone();
        property_row(ui, tr("Recipes"), |ui| {
            let shown = if chosen.is_empty() { tr("None").to_owned() } else { chosen.clone() };
            egui::ComboBox::from_id_salt("parameter-recipes")
                .selected_text(shown)
                .width(ui.available_width())
                .show_ui(ui, |ui| {
                    ui.selectable_value(chosen, String::new(), tr("None"));
                    for name in &self.recipe_names {
                        ui.selectable_value(chosen, name.clone(), name);
                    }
                })
                .response
                .on_hover_text(tr("Rows to load and save the recipes of this definition on the PLC: the operator picks a recipe by name. Only definitions marked «On the PLC» are offered."));
        });
        if !chosen.is_empty() && !self.recipe_names.iter().any(|n| n.eq_ignore_ascii_case(chosen)) {
            ui.colored_label(crate::theme::warning(), tr("No recipe definition by that name is on the PLC; the rows are left out."));
        }
        *chosen != before
    }

    fn parameter_rows(&mut self, ui: &mut egui::Ui, widget_index: usize, rows: &mut Vec<DataRow>) -> bool {
        use plc_studio::visu_design::{ParameterKind, MAX_PARAMETER_ROWS};
        let mut changed = false;
        if !section_header(ui, "visu-parameter-rows", crate::i18n::tr("Parameters"), false) {
            return false;
        }
        if rows.is_empty() {
            ui.weak(crate::i18n::tr(
                "Add a row for each parameter: a heading, a value to show, a number or time the operator sets, an on/off switch, or a button such as Learn.",
            ));
        }
        let mut remove = None;
        let mut raise = None;
        for (index, row) in rows.iter_mut().enumerate() {
            ui.push_id(("visu-parameter-row", index), |ui| {
                ui.horizontal(|ui| {
                    ui.strong(format!("{} {}", crate::i18n::tr("Row"), index + 1));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                            remove = Some(index);
                        }
                        if tool_button(ui, "arrow-up", crate::i18n::tr("Move Up"), index > 0, false).clicked() {
                            raise = Some(index);
                        }
                    });
                });
                property_row(ui, crate::i18n::tr("Type"), |ui| {
                    let before = row.kind;
                    egui::ComboBox::from_id_salt("parameter-kind")
                        .selected_text(crate::i18n::tr(row.kind.label()))
                        .width(ui.available_width())
                        .show_ui(ui, |ui| {
                            for kind in ParameterKind::ALL {
                                ui.selectable_value(&mut row.kind, kind, crate::i18n::tr(kind.label()));
                            }
                        });
                    if row.kind != before {
                        // What the new type needs, and nothing the old one had.
                        row.input = match row.kind {
                            ParameterKind::Number => Some(Input::default()),
                            ParameterKind::Time => Some(Input { time: true, ..Input::default() }),
                            _ => None,
                        };
                        row.confirm &= row.kind == ParameterKind::Switch;
                        if row.kind == ParameterKind::Heading {
                            row.binding.clear();
                        }
                        row.unit.clear();
                        row.decimals = None;
                        changed = true;
                    }
                });
                property_row(ui, crate::i18n::tr("Name"), |ui| {
                    changed |= ui
                        .add_sized([ui.available_width(), 22.], crate::theme::field(&mut row.label).char_limit(64))
                        .changed();
                });
                if row.kind != ParameterKind::Heading {
                    changed |= self.binding_field(ui, &mut row.binding, Browse::Row(widget_index, index), false);
                }
                match row.kind {
                    ParameterKind::Value | ParameterKind::Number => {
                        property_row(ui, crate::i18n::tr("Unit"), |ui| {
                            changed |= ui
                                .add_sized([ui.available_width(), 22.], crate::theme::field(&mut row.unit).char_limit(16))
                                .changed();
                        });
                        changed |= decimals_row(ui, &mut row.decimals);
                    }
                    ParameterKind::Button => {
                        property_row(ui, crate::i18n::tr("Button text"), |ui| {
                            changed |= ui
                                .add_sized(
                                    [ui.available_width(), 22.],
                                    crate::theme::field(&mut row.unit).char_limit(16).hint_text(crate::theme::hint(crate::i18n::tr("Press"))),
                                )
                                .changed();
                        });
                        ui.weak(crate::i18n::tr("Writes TRUE while held and FALSE when released, for example to Execute of FB_MPBUS_ADDRESS."));
                    }
                    ParameterKind::Switch => {
                        changed |= ui.checkbox(&mut row.confirm, crate::i18n::tr("Ask before switching")).changed();
                    }
                    ParameterKind::Time | ParameterKind::Heading => {}
                }
                match row.kind {
                    ParameterKind::Switch | ParameterKind::Button => {
                        changed |= role_choice(ui, ("visu-row-role", index), &mut row.level);
                    }
                    ParameterKind::Number | ParameterKind::Time => {
                        if let Some(input) = &mut row.input {
                            changed |= role_choice(ui, ("visu-row-role", index), &mut input.level);
                        }
                    }
                    _ => {}
                }
                if let Some(input) = &mut row.input {
                    let hint = if input.time { crate::i18n::tr("No limit, e.g. 5s") } else { crate::i18n::tr("No limit") };
                    for (label, limit) in [("Min", &mut input.min), ("Max", &mut input.max)] {
                        property_row(ui, crate::i18n::tr(label), |ui| {
                            changed |= ui
                                .add_sized([ui.available_width(), 22.], crate::theme::field(limit).char_limit(32).hint_text(crate::theme::hint(hint)))
                                .changed();
                        });
                    }
                    if !input.valid() {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            if input.time {
                                crate::i18n::tr("The limits must be times such as 5s or T#2m, and Min not above Max.")
                            } else {
                                crate::i18n::tr("The limits must be numbers, and Min not above Max.")
                            },
                        );
                    }
                    if !input.time {
                        changed |= ui.checkbox(&mut input.keypad, crate::i18n::tr("Numeric keypad (touch panels)")).changed();
                        let mut remove_choice = None;
                        for (choice, option) in input.options.iter_mut().enumerate() {
                            ui.push_id(("parameter-choice", choice), |ui| {
                                ui.horizontal(|ui| {
                                    changed |= ui
                                        .add(crate::theme::field(&mut option.label).char_limit(32).desired_width(122.).hint_text(crate::theme::hint("Auto")))
                                        .changed();
                                    ui.label("=");
                                    changed |= ui
                                        .add(crate::theme::field(&mut option.value).char_limit(32).desired_width(72.).hint_text(crate::theme::hint("0")))
                                        .changed();
                                    if tool_button(ui, "x", crate::i18n::tr("Remove"), true, false).clicked() {
                                        remove_choice = Some(choice);
                                    }
                                });
                            });
                        }
                        if let Some(choice) = remove_choice {
                            input.options.remove(choice);
                            changed = true;
                        }
                        if ui
                            .add_enabled(
                                input.options.len() < plc_studio::visu_design::MAX_INPUT_OPTIONS,
                                egui::Button::new(crate::i18n::tr("Add choice")),
                            )
                            .clicked()
                        {
                            let value = input.options.len().to_string();
                            input.options.push(plc_studio::visu_design::InputOption { label: String::new(), value });
                            changed = true;
                        }
                    }
                }
                if row.kind != ParameterKind::Heading && row.kind != ParameterKind::Value {
                    self.overwritten_warning(ui, &row.binding);
                }
                ui.separator();
            });
        }
        if let Some(index) = remove {
            rows.remove(index);
            changed = true;
        }
        if let Some(index) = raise {
            rows.swap(index - 1, index);
            changed = true;
        }
        if ui
            .add_enabled(rows.len() < MAX_PARAMETER_ROWS, egui::Button::new(crate::i18n::tr("Add row")))
            .clicked()
        {
            rows.push(DataRow {
                label: crate::i18n::tr("Parameter").into(),
                kind: ParameterKind::Number,
                input: Some(Input::default()),
                ..Default::default()
            });
            changed = true;
        }
        ui.weak(crate::i18n::tr(
            "The operator taps a row to set it. The HMI gateway writes only with --allow-writes, and numbers and times only within the limits.",
        ));
        changed
    }
}

// egui only accepts a lock filter for a widget that already had focus in the previous
// frame. Until then, arrow keys move egui focus away from the canvas instead.
fn focus_canvas(ui: &egui::Ui, id: egui::Id) {
    ui.memory_mut(|memory| {
        if !memory.has_focus(id) {
            memory.request_focus(id);
        }
        memory.set_focus_lock_filter(
            id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
                ..Default::default()
            },
        )
    });
}

fn side_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::panel())
        .stroke(Stroke::new(1.0_f32, theme::border()))
        .corner_radius(4)
        .inner_margin(SIDE_MARGIN as i8)
}

fn bar_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::toolbar())
        .stroke(Stroke::new(1.0_f32, theme::border()))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(6, 4))
}

fn notice(ui: &mut egui::Ui, icon: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(4.);
    egui::Frame::new()
        .fill(theme::header())
        .stroke(Stroke::new(1.0_f32, theme::border()))
        .corner_radius(4)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(16., 22.), egui::Sense::hover());
                plc_studio::visu_lucide::paint(ui.painter(), rect.shrink(1.), icon, theme::accent());
                add(ui);
            });
        });
}

fn save_export(message: &mut String, name: &str, data: impl FnOnce() -> Result<String, String>) {
    if let Some(path) = rfd::FileDialog::new().set_file_name(name).save_file() {
        *message = match data()
            .and_then(|data| std::fs::write(&path, data).map_err(|error| error.to_string()))
        {
            Ok(()) => format!("Saved {}", path.display()),
            Err(error) => error,
        };
    }
}

fn tool_button(
    ui: &mut egui::Ui,
    icon: &str,
    label: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(28., 26.), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label)
        });
        let fill = if selected {
            theme::selection()
        } else if response.hovered() {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            Color32::TRANSPARENT
        };
        ui.painter().rect_filled(rect, 4., fill);
        if selected {
            ui.painter().rect_stroke(
                rect,
                4.,
                Stroke::new(1.0_f32, theme::accent()),
                egui::StrokeKind::Inside,
            );
        }
        let color = if selected {
            theme::accent()
        } else if response.hovered() {
            theme::text()
        } else {
            theme::muted()
        };
        plc_studio::visu_lucide::paint(ui.painter(), rect.shrink(6.), icon, color);
        response
    })
    .inner
    .on_hover_text(label)
    .on_disabled_hover_text(label)
}

fn icon_text_button(ui: &mut egui::Ui, icon: &str, text: &str, selected: bool) -> egui::Response {
    let font = egui::FontId::proportional(13.5);
    let text_width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), theme::text())
        .size()
        .x;
    let (rect, response) =
        ui.allocate_exact_size(vec2(text_width + 40., 26.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, text)
    });
    let visuals = ui.visuals();
    let (fill, stroke, color) = if selected {
        (theme::selection(), theme::accent(), theme::accent())
    } else if response.hovered() {
        (visuals.widgets.hovered.weak_bg_fill, theme::border(), theme::text())
    } else {
        (visuals.widgets.inactive.weak_bg_fill, theme::border(), theme::text())
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 4., fill);
    painter.rect_stroke(rect, 4., Stroke::new(1.0_f32, stroke), egui::StrokeKind::Inside);
    let icon_rect = Rect::from_center_size(rect.left_center() + vec2(16., 0.), vec2(14., 14.));
    let icon_color = if selected { theme::accent() } else { theme::success() };
    plc_studio::visu_lucide::paint(painter, icon_rect, icon, icon_color);
    painter.text(
        rect.left_center() + vec2(30., 0.),
        egui::Align2::LEFT_CENTER,
        text,
        font,
        color,
    );
    response
}

fn tab_strip<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, tabs: &[(T, &str)]) -> bool {
    let mut changed = false;
    let tab_width = (ui.available_width() / tabs.len() as f32).floor();
    let top = ui.cursor().top();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.;
        for &(tab, label) in tabs {
            let label = crate::i18n::tr(label);
            let selected = *value == tab;
            let (rect, response) = ui.allocate_exact_size(vec2(tab_width, 28.), egui::Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, selected, label)
            });
            let fill = if selected {
                theme::selection()
            } else if response.hovered() {
                theme::toolbar()
            } else {
                Color32::TRANSPARENT
            };
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                egui::CornerRadius { nw: 3, ne: 3, sw: 0, se: 0 },
                fill,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(13.5),
                if selected { theme::accent() } else { theme::text() },
            );
            if selected {
                painter.hline(rect.x_range(), rect.bottom() - 1., Stroke::new(2.0_f32, theme::accent()));
            }
            if response.clicked() && !selected {
                *value = tab;
                changed = true;
            }
        }
    });
    let line = ui.min_rect().x_range();
    ui.painter().hline(line, top + 28., Stroke::new(1.0_f32, theme::border()));
    changed
}

fn search_field(ui: &mut egui::Ui, value: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        let clear = !value.is_empty();
        // The magnifier beside the field, not painted over it (Studio 0.999.275: it covered the
        // first letters of a long hint).
        let (icon, _) = ui.allocate_exact_size(vec2(16., 24.), egui::Sense::hover());
        plc_studio::visu_lucide::paint(ui.painter(), Rect::from_center_size(icon.center(), vec2(14., 14.)), "search", theme::muted());
        let width = ui.available_width() - if clear { 32. } else { 0. };
        let response = ui.add_sized(
            [width.max(60.), 24.],
            crate::theme::field(value)
                .hint_text(crate::theme::hint(hint))
                .char_limit(80)
                .align(egui::Align2::LEFT_CENTER)
                .margin(egui::Margin { left: 6, right: 4, top: 3, bottom: 3 }),
        );
        let mut changed = response.changed();
        if clear && tool_button(ui, "x", crate::i18n::tr("Clear search"), true, false).clicked() {
            value.clear();
            changed = true;
        }
        changed
    })
    .inner
}

const MAX_SYMBOL_MATCHES: usize = 200;

/// What the latest build or declarations say about a binding: a short text and whether it is
/// a problem. A template path is checked with the values of every instance.
fn binding_status(
    catalog: &crate::visu_symbols::Catalog,
    path: &str,
    only_bool: bool,
    instances: &[(String, std::collections::BTreeMap<String, String>)],
) -> (String, bool) {
    use crate::visu_symbols::Origin;
    let source = match catalog.origin {
        Origin::Build => crate::i18n::tr("in the latest build"),
        Origin::Declarations => crate::i18n::tr("declared, not built yet"),
    };
    let check = |path: &str| match catalog.find(path) {
        Some(entry) if only_bool && entry.datatype != "BOOL" => {
            Err(crate::i18n::format("{} – alarms need a BOOL signal", &[&entry.datatype]))
        }
        Some(entry) => Ok(entry.datatype.clone()),
        None => Err(match catalog.origin {
            Origin::Build => crate::i18n::tr("not in the latest build").to_owned(),
            Origin::Declarations => crate::i18n::tr("not found in the declarations").to_owned(),
        }),
    };
    if plc_studio::visu_template::parameters_in(path).is_empty() {
        return match check(path) {
            Ok(datatype) => (format!("{datatype} · {source}"), false),
            Err(error) => (capitalized(&error), true),
        };
    }
    if instances.is_empty() {
        return (crate::i18n::tr("Template path – add instances to check it").to_owned(), false);
    }
    let mut types = std::collections::BTreeSet::new();
    let mut problems = Vec::new();
    for (name, values) in instances {
        match plc_studio::visu_template::fill(path, values).and_then(|filled| {
            check(&filled).map_err(|error| format!("{filled} {error}"))
        }) {
            Ok(datatype) => {
                types.insert(datatype);
            }
            Err(error) => problems.push(format!("{name}: {error}")),
        }
    }
    match problems.as_slice() {
        [] => (
            crate::i18n::format(
                "{} · {} for all {} instances",
                &[&types.into_iter().collect::<Vec<_>>().join("/"), source, &instances.len().to_string()],
            ),
            false,
        ),
        [only] => (only.clone(), true),
        [first, rest @ ..] => (crate::i18n::format("{} (and {} more)", &[first, &rest.len().to_string()]), true),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

fn symbol_tree(
    ui: &mut egui::Ui,
    prefix: &str,
    node: &crate::visu_symbols::Node<'_>,
    current: &str,
    picked: &mut Option<String>,
) {
    for (name, child) in &node.children {
        let path = if prefix.is_empty() {
            (*name).to_owned()
        } else {
            format!("{prefix}.{name}")
        };
        let contains_current = current.len() > path.len()
            && current.as_bytes()[path.len()] == b'.'
            && current[..path.len()].eq_ignore_ascii_case(&path);
        egui::CollapsingHeader::new(format!("{}  ({})", crate::spelling::shown(name), child.count()))
            .id_salt(("visu-symbol-node", &path))
            .default_open(prefix.is_empty() || contains_current)
            .show(ui, |ui| symbol_tree(ui, &path, child, current, picked));
    }
    for entry in &node.leaves {
        let name = entry.path.rsplit('.').next().unwrap_or(&entry.path);
        symbol_leaf(ui, name, entry, current, picked);
    }
}

fn symbol_leaf(
    ui: &mut egui::Ui,
    name: &str,
    entry: &crate::visu_symbols::Entry,
    current: &str,
    picked: &mut Option<String>,
) {
    let selected = entry.path.eq_ignore_ascii_case(current);
    let mut text = egui::text::LayoutJob::default();
    text.append(&crate::spelling::shown(name), 0., egui::TextFormat::simple(egui::FontId::proportional(13.), theme::text()));
    text.append(
        &entry.datatype,
        10.,
        egui::TextFormat::simple(egui::FontId::proportional(11.), theme::muted()),
    );
    if ui
        .selectable_label(selected, text)
        .on_hover_text(&entry.path)
        .clicked()
    {
        *picked = Some(entry.path.clone());
    }
}

fn section_header(ui: &mut egui::Ui, id: &str, title: &str, force_open: bool) -> bool {
    let title = crate::i18n::tr(title);
    let id = ui.make_persistent_id(id);
    let mut state =
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 26.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::DisclosureTriangle, true, title)
    });
    if response.clicked() && !force_open {
        state.toggle(ui);
    }
    let open = force_open || state.is_open();
    state.store(ui.ctx());
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        3.,
        if response.hovered() {
            ui.visuals().widgets.hovered.weak_bg_fill
        } else {
            theme::toolbar()
        },
    );
    let chevron = Rect::from_center_size(rect.left_center() + vec2(12., 0.), vec2(14., 14.));
    plc_studio::visu_lucide::paint(
        painter,
        chevron,
        if open { "chevron-down" } else { "chevron-right" },
        theme::muted(),
    );
    painter.text(
        rect.left_center() + vec2(26., 0.),
        egui::Align2::LEFT_CENTER,
        title,
        egui::FontId::proportional(13.5),
        theme::text(),
    );
    if open {
        ui.add_space(2.);
    }
    open
}

/// The visualization's operator login: on or off, the role writes need, the automatic logout
/// and whether acknowledging needs a login. Gives whether anything changed.
fn login_settings(ui: &mut egui::Ui, login: &mut Option<LoginPolicy>, panels: &[String]) -> bool {
    let mut changed = false;
    let mut on = login.is_some();
    if ui.checkbox(&mut on, crate::i18n::tr("Operators log in to write")).changed() {
        *login = on.then(LoginPolicy::default);
        changed = true;
    }
    ui.weak(crate::i18n::tr(
        "Operators log in on the panel with a user of the runtime; the gateway checks the name, the password and the user's role. Without login, writes need only the gateway's access token.",
    ));
    let Some(policy) = login else { return changed };
    property_row(ui, crate::i18n::tr("Role"), |ui| {
        egui::ComboBox::from_id_salt("visu-login-role")
            .selected_text(crate::runtime_users::level_text(policy.level))
            .show_ui(ui, |ui| {
                for role in Role::ALL {
                    changed |= ui
                        .selectable_value(&mut policy.level, role, crate::runtime_users::level_text(role))
                        .changed();
                }
            });
    });
    property_row(ui, crate::i18n::tr("Log out after"), |ui| {
        let mut minutes = policy.logout_after_s as f64 / 60.;
        let response = ui.add(
            egui::DragValue::new(&mut minutes)
                .range(0.0..=1440.)
                .speed(0.5)
                .max_decimals(1)
                .suffix(" min"),
        );
        if response.changed() {
            let seconds = (minutes * 60.).round() as u32;
            policy.logout_after_s = if seconds == 0 { 0 } else { seconds.clamp(*LoginPolicy::LOGOUT_RANGE.start(), *LoginPolicy::LOGOUT_RANGE.end()) };
            changed = true;
        }
        response.on_hover_text(crate::i18n::tr("Without a write or an acknowledgement for this long, the operator is logged out. 0: until the operator logs out."));
    });
    changed |= ui
        .checkbox(&mut policy.acknowledge, crate::i18n::tr("Acknowledging alarms needs a login too"))
        .changed();
    changed |= ui
        .checkbox(&mut policy.pin, crate::i18n::tr("Operators may log in with a PIN"))
        .on_hover_text(crate::i18n::tr("A keypad on the panel takes the PIN an administrator gave the user under Users and roles (runtime v0.76.0 or later)."))
        .changed();
    ui.weak(crate::i18n::tr("A button, value or row may name its own role under Role."));
    if !panels.is_empty() {
        ui.separator();
        ui.label(crate::i18n::tr("Who sees each page"));
        let shown = |role: Option<Role>| match role {
            None => crate::i18n::tr("Everyone"),
            Some(role) => crate::runtime_users::level_text(role),
        };
        egui::Grid::new("visu-login-pages").num_columns(2).show(ui, |ui| {
            for panel in panels {
                ui.label(panel);
                let mut role = policy.pages.get(panel).copied();
                egui::ComboBox::from_id_salt(("visu-login-page", panel))
                    .selected_text(shown(role))
                    .show_ui(ui, |ui| {
                        for option in std::iter::once(None).chain(Role::ALL.map(Some)) {
                            if ui.selectable_value(&mut role, option, shown(option)).changed() {
                                match role {
                                    Some(role) => policy.pages.insert(panel.clone(), role),
                                    None => policy.pages.remove(panel),
                                };
                                changed = true;
                            }
                        }
                    });
                ui.end_row();
            }
        });
        ui.weak(crate::i18n::tr("The gateway sends a page's values only to logins with its role; widgets on every page stay open."));
    }
    // Pages that are gone keep no role.
    let before = policy.pages.len();
    policy.pages.retain(|page, _| panels.contains(page));
    changed |= policy.pages.len() != before;
    changed
}

/// The role one write needs: the visualization's (none) or its own.
fn role_choice(ui: &mut egui::Ui, id: impl egui::AsIdSalt, role: &mut Option<Role>) -> bool {
    let mut changed = false;
    let shown = |role: Option<Role>| match role {
        None => crate::i18n::tr("As the visualization"),
        Some(role) => crate::runtime_users::level_text(role),
    };
    property_row(ui, crate::i18n::tr("Role"), |ui| {
        egui::ComboBox::from_id_salt(id)
            .selected_text(shown(*role))
            .show_ui(ui, |ui| {
                for option in std::iter::once(None).chain(Role::ALL.map(Some)) {
                    changed |= ui.selectable_value(role, option, shown(option)).changed();
                }
            })
            .response
            .on_hover_text(crate::i18n::tr("The role the operator needs for this write when the visualization has operator login."));
    });
    changed
}

/// Rounding of the shown value: off, or a number of decimals.
fn decimals_row(ui: &mut egui::Ui, decimals: &mut Option<u8>) -> bool {
    let mut changed = false;
    property_row(ui, crate::i18n::tr("Decimals"), |ui| {
        let mut fixed = decimals.is_some();
        if ui.checkbox(&mut fixed, "").on_hover_text(crate::i18n::tr("Round the value to a fixed number of decimals")).changed() {
            *decimals = fixed.then_some(1);
            changed = true;
        }
        if let Some(decimals) = decimals.as_mut() {
            changed |= ui.add(egui::DragValue::new(decimals).range(0..=6)).changed();
        } else {
            ui.weak(crate::i18n::tr("As the PLC gives it"));
        }
    });
    changed
}

fn property_row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        let width = (ui.available_width() * 0.4).clamp(72., 124.);
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_width(width);
                ui.add_space(6.);
                ui.add(egui::Label::new(RichText::new(label).color(theme::muted())).truncate());
            },
        );
        add(ui)
    })
    .inner
}

fn pair_row(
    ui: &mut egui::Ui,
    first: (&str, &mut u32, std::ops::RangeInclusive<u32>),
    second: (&str, &mut u32, std::ops::RangeInclusive<u32>),
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        ui.add_space(6.);
        let width = ((ui.available_width() - 2. * 16. - 3. * 4. - 8.) / 2.).max(40.);
        for (index, (label, value, range)) in [first, second].into_iter().enumerate() {
            if index == 1 {
                ui.add_space(8.);
            }
            ui.add_sized(
                [12., 22.],
                egui::Label::new(RichText::new(label).color(theme::muted())),
            );
            changed |= ui
                .add_sized([width, 22.], egui::DragValue::new(value).range(range))
                .changed();
        }
    });
    changed
}

fn tile_grid(ui: &mut egui::Ui, count: usize, mut tile: impl FnMut(&mut egui::Ui, usize, egui::Vec2)) {
    const SPACING: f32 = 4.;
    let width = ui.available_width();
    let columns = (((width + SPACING) / (50. + SPACING)).floor() as usize).max(1);
    let tile_width = ((width - SPACING * (columns - 1) as f32) / columns as f32).floor();
    let slots = (0..count).collect::<Vec<_>>();
    for row in slots.chunks(columns) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            for &slot in row {
                tile(ui, slot, vec2(tile_width, 54.));
            }
        });
    }
}

fn palette_tile(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    icon: &str,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    let hovered = enabled && response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        4.,
        if hovered {
            theme::selection()
        } else {
            theme::toolbar()
        },
    );
    painter.rect_stroke(
        rect,
        4.,
        Stroke::new(1.0_f32, if hovered { theme::accent() } else { theme::border() }),
        egui::StrokeKind::Inside,
    );
    let color = if !enabled {
        theme::muted().gamma_multiply(0.6)
    } else if hovered {
        theme::accent()
    } else {
        theme::text()
    };
    let icon_rect = Rect::from_center_size(rect.center_top() + vec2(0., 19.), vec2(20., 20.));
    plc_studio::visu_lucide::paint(painter, icon_rect, icon, color);
    // The label in a smaller size when it is wider than the tile (Studio 0.999.275: German and
    // French names were cut on both sides).
    let room = rect.width() - 6.;
    let mut size = 11.;
    while size > 8.5
        && painter.layout_no_wrap(label.to_owned(), egui::FontId::proportional(size), color).size().x > room
    {
        size -= 0.5;
    }
    painter.with_clip_rect(rect.shrink(2.)).text(
        rect.center_bottom() - vec2(0., 11.),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(size),
        if enabled { theme::text() } else { color },
    );
    response
}

fn icon_picker(ui: &mut egui::Ui, icon: &mut Option<String>, filter: &mut String) -> bool {
    let mut changed = false;
    let (rect, _) = ui.allocate_exact_size(vec2(20., 22.), egui::Sense::hover());
    if let Some(name) = icon.as_deref() {
        plc_studio::visu_lucide::paint(ui.painter(), rect.shrink(2.), name, theme::text());
    }
    let icon_name = icon.as_deref().map(plc_studio::visu_lucide::canonical_name);
    egui::ComboBox::from_id_salt("button-icon")
        .selected_text(icon_name.unwrap_or(crate::i18n::tr("None")))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(ui.available_width())
        .show_ui(ui, |ui| {
            ui.add(
                crate::theme::field(filter)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Search icons…")))
                    .desired_width(172.),
            );
            if ui.selectable_label(icon.is_none(), crate::i18n::tr("None")).clicked() {
                changed |= icon.take().is_some();
                egui::Popup::close_all(ui.ctx());
            }
            let results: Vec<_> = plc_studio::visu_lucide::search(filter).collect();
            let current = icon.as_deref().map(plc_studio::visu_lucide::canonical_name);
            let mut selected = None;
            egui::ScrollArea::vertical()
                .max_height(260.)
                .show_rows(ui, 20., results.len(), |ui, rows| {
                    for name in &results[rows] {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(18., 18.), egui::Sense::hover());
                            plc_studio::visu_lucide::paint(
                                ui.painter(),
                                rect,
                                name,
                                ui.visuals().text_color(),
                            );
                            if ui.selectable_label(current == Some(*name), *name).clicked() {
                                selected = Some(*name);
                            }
                        });
                    }
                });
            if let Some(name) = selected {
                *icon = Some(name.to_owned());
                changed = true;
                egui::Popup::close_all(ui.ctx());
            }
            if results.is_empty() {
                ui.weak(crate::i18n::tr("No matching icons"));
            }
        });
    changed
}

/// Whether the component shows one variable, rather than rows or nothing.
fn one_variable(kind: Kind) -> bool {
    kind.bindable()
        && !matches!(
            kind,
            Kind::Table | Kind::AlarmList | Kind::Parameters | Kind::StatusList | Kind::EnergyFlow
        )
}

/// A new component with its name in the user's language: what it says is the user's own text.
fn new_component(kind: Kind) -> Preset {
    let mut preset = Preset::builtin(kind);
    preset.title = crate::i18n::tr(&preset.title).to_owned();
    for action in &mut preset.actions {
        action.label = crate::i18n::tr(&action.label).to_owned();
    }
    preset
}

fn panel_picker(
    ui: &mut egui::Ui,
    id: &str,
    value: &mut String,
    panels: &[String],
    allow_empty: bool,
    width: f32,
) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .selected_text(if value.is_empty() {
            "—"
        } else {
            value.as_str()
        })
        .width(width)
        .show_ui(ui, |ui| {
            if allow_empty {
                changed |= ui.selectable_value(value, String::new(), "—").changed();
            }
            for panel in panels {
                changed |= ui.selectable_value(value, panel.clone(), panel).changed();
            }
        });
    changed
}

pub(crate) fn component_icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "type",
        Kind::Panel => "app-window",
        Kind::Button => "square-mouse-pointer",
        Kind::ButtonRail => "panel-left",
        Kind::Numeric => "hash",
        Kind::Status => "circle-dot",
        Kind::Toolpath => "route",
        Kind::VirtualControls => "gamepad-2",
        Kind::Trend => "chart-spline",
        Kind::Gauge => "gauge",
        Kind::Climate => "thermometer",
        Kind::Lighting => "lightbulb",
        Kind::Rectangle => "square",
        Kind::Ellipse => "circle",
        Kind::Line => "minus",
        Kind::Pipe => "pipette",
        Kind::Tank => "cylinder",
        Kind::Pump => "circle-play",
        Kind::Valve => "toggle-left",
        Kind::Motor => "cog",
        Kind::Fan => "fan",
        Kind::Damper => "air-vent",
        Kind::Bar => "chart-column",
        Kind::Progress => "loader",
        Kind::Battery => "battery-medium",
        Kind::Kpi => "activity",
        Kind::PvArray => "solar-panel",
        Kind::Inverter => "zap",
        Kind::Grid => "utility-pole",
        Kind::PowerMeter => "plug-zap",
        Kind::Irradiance => "sun",
        Kind::Weather => "cloud-sun",
        Kind::EnergyFlow => "workflow",
        Kind::HvacZone => "snowflake",
        Kind::Setpoint => "sliders-horizontal",
        Kind::AirQuality => "wind",
        Kind::Dro => "move-3d",
        Kind::Jog => "move",
        Kind::Knob => "circle-gauge",
        Kind::AlarmList => "bell",
        Kind::Table => "table",
        Kind::BarChart => "chart-bar",
        Kind::DonutChart => "chart-pie",
        Kind::Image => "image",
        Kind::StatusList => "list-checks",
        Kind::Parameters => "sliders-horizontal",
    }
}

fn component_short_label(kind: Kind) -> &'static str {
    match kind {
        Kind::ButtonRail => "Rail",
        Kind::Button => "Trykknapp",
        Kind::Line => "Strek",
        Kind::Parameters => "Parameters",
        Kind::Gauge => "Instrument",
        Kind::Numeric => "Numeric",
        Kind::Status => "Indicator",
        Kind::VirtualControls => "Controls",
        Kind::Bar => crate::i18n::tr("Level"),
        Kind::Progress => "Progress",
        Kind::Grid => "Mains",
        Kind::PowerMeter => "Meter",
        Kind::EnergyFlow => "Flow",
        Kind::HvacZone => "Zone",
        Kind::AirQuality => "Air",
        Kind::Dro => "DRO",
        Kind::Jog => "Jog",
        Kind::Knob => "Override",
        Kind::AlarmList => "Alarms",
        Kind::BarChart => "Bars",
        Kind::DonutChart => "Donut",
        Kind::StatusList => "Status list",
        _ => kind.label(),
    }
}

fn component_keywords(kind: Kind) -> &'static str {
    match kind {
        Kind::Text => "label heading",
        Kind::Panel => "page screen container",
        Kind::Button => "command action",
        Kind::ButtonRail => "menu navigation tabs",
        Kind::Numeric => "value number display",
        Kind::Status => "led lamp state",
        Kind::Toolpath => "cnc gcode",
        Kind::VirtualControls => "cnc jog operator",
        Kind::Trend => "solar pv chart history",
        Kind::Gauge => "solar pv meter level",
        Kind::Climate => "temperature co2 hvac",
        Kind::Lighting => "light dimmer",
        Kind::Rectangle => "shape box frame background",
        Kind::Ellipse => "shape circle round",
        Kind::Line => "shape divider separator",
        Kind::Pipe => "process flow line duct",
        Kind::Tank => "process vessel level silo",
        Kind::Pump => "process motor flow",
        Kind::Valve => "process open close actuator",
        Kind::Motor => "process drive electric",
        Kind::Fan => "hvac ventilation blower",
        Kind::Damper => "hvac air duct flap",
        Kind::Bar => "level fill vertical horizontal",
        Kind::Progress => "percent completion bar",
        Kind::Battery => "energy storage soc charge",
        Kind::Kpi => "key value card summary",
        Kind::PvArray => "solar pv production",
        Kind::Inverter => "solar power conversion",
        Kind::Grid => "energy import export utility",
        Kind::PowerMeter => "energy load consumption kw",
        Kind::Irradiance => "solar sun radiation",
        Kind::Weather => "temperature wind outdoor",
        Kind::EnergyFlow => "solar battery grid load diagram",
        Kind::HvacZone => "room temperature cooling heating",
        Kind::Setpoint => "adjust plus minus temperature",
        Kind::AirQuality => "co2 ventilation indoor",
        Kind::Dro => "cnc axis position coordinates",
        Kind::Jog => "cnc axis move manual",
        Kind::Knob => "cnc feed spindle override rotary",
        Kind::AlarmList => "events warnings faults",
        Kind::Table => "grid list values tags",
        Kind::BarChart => "column histogram",
        Kind::DonutChart => "pie ratio share",
        Kind::Image => "picture photo logo png jpeg bilde",
        Kind::StatusList => "lamps leds states overview",
        Kind::Parameters => "settings setpoints service learn parametere innstillinger",
    }
}
fn paint_rulers(ui: &egui::Ui, outer: Rect, board: Rect, width: u32, height: u32, scale: f32) {
    let painter = ui.painter_at(outer);
    painter.rect_filled(outer, 0., theme::toolbar());
    let stroke = Stroke::new(1.0_f32, theme::border());
    let font = egui::FontId::monospace(9.);
    for value in (0..=width).step_by(GRID as usize) {
        let x = board.left() + value as f32 * scale;
        let major = value % 100 == 0;
        painter.line_segment(
            [
                pos2(x, board.top()),
                pos2(x, board.top() - if major { 8. } else { 4. }),
            ],
            stroke,
        );
        if major {
            painter.text(
                pos2(x + 2., outer.top()),
                egui::Align2::LEFT_TOP,
                value.to_string(),
                font.clone(),
                theme::muted(),
            );
        }
    }
    for value in (0..=height).step_by(GRID as usize) {
        let y = board.top() + value as f32 * scale;
        let major = value % 100 == 0;
        painter.line_segment(
            [
                pos2(board.left(), y),
                pos2(board.left() - if major { 7. } else { 4. }, y),
            ],
            stroke,
        );
        if major {
            painter.text(
                pos2(outer.left() + 1., y + 2.),
                egui::Align2::LEFT_TOP,
                value.to_string(),
                font.clone(),
                theme::muted(),
            );
        }
    }
}

fn canvas_arrow_delta(input: &mut egui::InputState) -> (i32, i32) {
    let modifiers = input.modifiers;
    if modifiers.alt || modifiers.ctrl || modifiers.command {
        return (0, 0);
    }
    let step = if modifiers.shift { 10 } else { 1 };
    let mut count = |key| input.count_and_consume_key(modifiers, key) as i32;
    (
        (count(egui::Key::ArrowRight) - count(egui::Key::ArrowLeft)) * step,
        (count(egui::Key::ArrowDown) - count(egui::Key::ArrowUp)) * step,
    )
}

fn snap(coordinate: i32) -> i32 {
    let grid = GRID as i32;
    (coordinate + grid / 2).div_euclid(grid) * grid
}

fn matching_layer_buttons<'a>(
    query: &'a str,
    widget: &'a Widget,
    parent: [&'a str; 3],
) -> impl Iterator<Item = usize> + 'a {
    widget
        .preset
        .actions
        .iter()
        .enumerate()
        .filter_map(move |(index, action)| {
            let icon = action.icon.as_deref().unwrap_or_default();
            let canonical_icon = plc_studio::visu_lucide::canonical_name(icon);
            let fields = [
                action.label.as_str(),
                icon,
                canonical_icon,
                action.target.as_str(),
            ];
            let button_match = query
                .split_whitespace()
                .any(|word| palette_matches(word, &fields));
            let [title, kind, panel] = parent;
            (button_match
                && palette_matches(
                    query,
                    &[
                        title, kind, panel, fields[0], fields[1], fields[2], fields[3],
                    ],
                ))
            .then_some(index)
        })
}

fn palette_matches(query: &str, fields: &[&str]) -> bool {
    query.split_whitespace().all(|word| {
        fields
            .iter()
            .any(|field| field.to_lowercase().contains(word))
    })
}

impl crate::Studio {
    /// Gives the designer the variables of the active device (or the only one): the latest
    /// build if there is one, otherwise the last declaration analysis of that device.
    fn offer_visu_symbols(&mut self, designer: &mut Designer, ctx: &egui::Context) {
        use crate::visu_symbols::Catalog;
        if designer.take_analysis_request() {
            match self.device_analysis_source() {
                Ok(source) => {
                    self.device_semantic_owner = self.active_device;
                    self.device_semantic.request(source, ctx);
                }
                Err(error) => designer.notify(error),
            }
        }
        let device = self
            .active_device
            .and_then(|id| self.instances.iter().find(|device| device.id == id))
            .or_else(|| self.instances.first().filter(|_| self.instances.len() == 1));
        let Some(device) = device else {
            designer.set_symbols(None, || unreachable!());
            return;
        };
        // The latest build is authoritative while it is the program's build. A program changed
        // since (a new Ladder or FBD program in the task, new variables) is offered from its
        // declarations until it is built again, so new variables can be bound at once.
        let current = if self.active_device == Some(device.id) {
            self.configured_build_source().ok()
        } else {
            None
        };
        let build_current = device
            .runtime
            .built_source()
            .is_some_and(|built| current.as_deref().is_none_or(|now| now == built));
        if build_current {
            if let Some((program, variables)) = device.runtime.built_variables() {
                let key = format!("build:{}:{program}", device.id);
                designer.set_symbols(Some(key), || Catalog::from_build(&device.name, variables));
                return;
            }
        }
        // The build no longer matches: analyze the current declarations on our own (again
        // whenever they change), so what is offered follows the program.
        if device.runtime.built_source().is_some() && !self.device_semantic.busy {
            if let Ok(source) = self.device_analysis_source() {
                if self.device_semantic.result_source != source || self.device_semantic_owner != Some(device.id) {
                    self.device_semantic_owner = Some(device.id);
                    self.device_semantic.request(source, ctx);
                }
            }
        }
        let report = (self.device_semantic_owner == Some(device.id))
            .then_some(self.device_semantic.result.as_ref())
            .flatten()
            .and_then(|result| result.as_ref().ok());
        let Some(report) = report else {
            // Until then, the old build rather than nothing.
            match device.runtime.built_variables() {
                Some((program, variables)) => {
                    let key = format!("build:{}:{program}", device.id);
                    designer.set_symbols(Some(key), || Catalog::from_build(&device.name, variables));
                }
                None => designer.set_symbols(None, || unreachable!()),
            }
            return;
        };
        let key = format!("declarations:{}:{}", device.id, self.device_semantic.revision);
        let calls = device.runtime.task.entries();
        let (objects, main) = (&self.objects, &self.source);
        designer.set_symbols(Some(key), || {
            Catalog::from_declarations(&device.name, report, &calls, objects, main)
        });
    }

    /// The designer of visualization `index`. Each visualization keeps its own selection
    /// and undo history while the project is open.
    /// A menu of the ribbon's Visu tab for the settings of the visualization.
    pub(super) fn visu_settings_menu(&mut self, ui: &mut egui::Ui, index: usize, tool: Tool) {
        let Some(visualization) = self
            .project_info
            .as_mut()
            .and_then(|info| info.visualizations.get_mut(index))
        else {
            return;
        };
        let before = visualization.design.clone();
        self.visu_designers
            .entry(visualization.id.clone())
            .or_default()
            .settings_menu(ui, tool, &mut visualization.design);
        if visualization.design != before {
            self.project_dirty = true;
            self.dirty_checked = None;
        }
    }

    pub(super) fn visu_designer_ui(&mut self, ui: &mut egui::Ui, index: usize) {
        let Some(id) = self.visualization_list().get(index).map(|v| v.id.clone()) else {
            ui.weak(crate::i18n::tr("Visualiseringen finnes ikke lenger."));
            return;
        };
        self.template_bar(ui, index);
        let mut designer = self.visu_designers.remove(&id).unwrap_or_default();
        designer.tools_id = Some(tools_id(&id));
        let recipe_names = self.hmi_recipe_names();
        self.offer_visu_symbols(&mut designer, ui.ctx());
        designer.set_template(
            self.visualization_list()[index]
                .instances
                .iter()
                .map(|instance| (instance.name.clone(), instance.values.clone()))
                .collect(),
        );
        // The ST programs, so the designer can warn about writes the program overwrites.
        let mut sources: Vec<&str> = vec![self.source.as_str(), self.local_main.as_str()];
        sources.extend(self.instances.iter().map(|device| device.main.as_str()));
        sources.extend(
            self.objects
                .iter()
                .filter(|object| object.language == crate::objects::Language::St)
                .map(|object| object.source.as_str()),
        );
        designer.set_assigned(&sources);
        designer.recipe_names = recipe_names;
        designer.connected = self.current_runtime().connected();
        let paths = designer.live_paths(&self.visualization_list()[index].design);
        let live = paths.map(|paths| {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            self.current_runtime_mut().visu_live(&paths)
        });
        // The PLC's alarm history, read while the preview shows it (0.999.200).
        let live = live.map(|mut live| {
            let alarms = plc_studio::visu_alarms::plc_alarms_of(&self.visualization_list()[index].design);
            let shown = designer.history_shown();
            live.plc_history = self.current_runtime_mut().visu_alarm_history(&alarms, shown, ui.ctx());
            live
        });
        designer.set_live(live);
        let visualization = &mut self.project_info.as_mut().unwrap().visualizations[index];
        let mut design = std::mem::take(&mut visualization.design);
        let changed = egui::ScrollArea::vertical()
            .show(ui, |ui| designer.show(ui, &mut design))
            .inner;
        // Alarms in the live preview become marks in the PLC's recordings (0.999.144).
        let leave_plc = self.current_runtime().marks_plc_alarms();
        let notes = designer.take_alarm_notes(leave_plc);
        if !notes.is_empty() {
            self.current_runtime_mut().note_alarms(notes);
        }
        self.project_info.as_mut().unwrap().visualizations[index].design = design;
        // The "not connected" prompt: connect with the saved connection, or open its page.
        match designer.take_connect_request() {
            // A panel busy with something else (a check, a read) takes the request when it is
            // free; Connect would otherwise be dropped and the prompt spin for ever.
            Some(ConnectRequest::Now) if !self.current_runtime().connected() && self.current_runtime().busy() => {
                designer.retry_connect();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
            }
            Some(ConnectRequest::Now) if !self.current_runtime().connected() => {
                self.current_runtime_mut().quick_connect();
            }
            Some(ConnectRequest::Settings) => self.open(crate::Tab::Connection),
            _ => {}
        }
        // Preview commands go out one at a time through Studio's runtime connection.
        if let Some(result) = self.current_runtime_mut().take_visu_write_result() {
            designer.write_feedback(result);
        }
        if self.current_runtime().visu_write_ready() {
            if let Some((path, value, secret)) = designer.pop_write() {
                if let Err(error) = self.current_runtime_mut().visu_write(&path, &value, secret) {
                    designer.write_feedback(Err(error));
                }
            }
        }
        self.visu_designers.insert(id, designer);
        if changed {
            self.project_dirty = true;
            self.dirty_checked = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Studio 0.999.144: the live preview tracks the alarm lists' alarms as the HMI gateway
    /// does, acknowledges them, and hands the changes on as notes; alarms already on when the
    /// preview goes live are listed but not noted.
    #[test]
    fn the_live_preview_tracks_alarms_and_notes_their_changes() {
        use plc_studio::visu_design::{DataRow, Kind, Preset, Widget};
        use plc_studio::visu_signals::Signal;
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![
            DataRow { label: "Tank high".into(), binding: "Tank.High".into(), ..Default::default() },
            DataRow { label: "Pump fault".into(), binding: "Pump.Fault".into(), ..Default::default() },
        ];
        design.widgets.push(list);
        let values = |high: &str, fault: &str| -> Signals {
            Signals::from([("Tank.High".into(), Signal::Text(high.into())), ("Pump.Fault".into(), Signal::Text(fault.into()))])
        };
        let history = LiveHistory::default();
        let mut designer = Designer::default();
        let read = |designer: &mut Designer, signals: &Signals| {
            designer.track_alarms(&design, &LiveWithHistory { values: signals, history: &history, alarms: None, plc_history: None });
        };
        // Already on when live values start: listed, not noted.
        read(&mut designer, &values("TRUE", "FALSE"));
        assert_eq!(designer.alarms.unacknowledged(), 1);
        assert!(designer.take_alarm_notes(false).is_empty());
        // A new one, one going back, and an acknowledgement.
        read(&mut designer, &values("FALSE", "TRUE"));
        assert_eq!(designer.take_alarm_notes(false), [("raised: Pump fault (Pump.Fault)".to_owned(), true), ("cleared: Tank high (Tank.High)".to_owned(), false)]);
        let keys = design.widgets[0].preset.rows.iter().map(plc_studio::visu_alarms::key).collect();
        designer.acknowledge_alarms(&keys);
        let notes = designer.take_alarm_notes(false);
        assert!(notes.iter().all(|(text, raised)| text.starts_with("acknowledged by Studio: ") && !raised), "{notes:?}");
        assert_eq!(notes.len(), 2);
        assert_eq!(designer.alarms.unacknowledged(), 0);
        // The preview's alarm list sees them.
        let live = LiveWithHistory { values: &values("FALSE", "TRUE"), history: &history, alarms: Some(&designer.alarms), plc_history: None };
        let entry = live.alarm(&design.widgets[0].preset.rows[1]).unwrap();
        assert_eq!(entry.status, plc_studio::visu_alarms::AlarmStatus::Acknowledged);
    }

    #[test]
    fn a_connect_request_can_wait_for_a_busy_panel() {
        let mut designer = Designer::default();
        assert_eq!(designer.take_connect_request(), None);
        designer.retry_connect();
        assert_eq!(designer.take_connect_request(), Some(ConnectRequest::Now));
        assert_eq!(designer.take_connect_request(), None, "taken once");
    }

    #[test]
    fn the_variable_stands_on_a_tag_at_the_selected_component_only() {
        fn texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Vec(all) => all.iter().for_each(|s| texts(s, out)),
                egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
                _ => {}
            }
        }
        let ctx = egui::Context::default();
        let mut designer = Designer::default();
        let mut design = Design::default();
        for (index, binding) in ["Main.First", "Main.Second"].into_iter().enumerate() {
            let mut preset = Preset::builtin(Kind::Numeric);
            preset.binding = binding.into();
            design.widgets.push(Widget::new(preset, index, design.canvas));
        }
        let mut shown = |designer: &mut Designer| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1600., 900.))),
                ..Default::default()
            };
            let output = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let ruler = vec2(0., 0.);
                    designer.canvas_board(ui, &mut design, 1., ruler, Colors::HMI, Vec::new());
                });
            });
            let mut out = Vec::new();
            output.shapes.iter().for_each(|s| texts(&s.shape, &mut out));
            (out.iter().any(|t| t == "Main.First"), out.iter().any(|t| t == "Main.Second"))
        };
        assert_eq!(shown(&mut designer), (false, false));
        designer.selected = Some(1);
        assert_eq!(shown(&mut designer), (false, true));
    }

    #[test]
    fn the_ribbon_duplicates_and_removes_the_selected_component() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("designer-tools");
        let mut designer = Designer {
            selected: Some(0),
            ..Default::default()
        };
        let mut design = Design::default();
        design
            .widgets
            .push(Widget::new(Preset::builtin(Kind::Text), 0, design.canvas));
        let mut frame = |events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600., 300.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let mut tools = Tools::begin(ui, id);
                        designer.canvas_commands(ui, &mut design, &mut tools);
                        tools.end(ui, id);
                    });
                },
            )
        };
        for tool in [Tool::Duplicate, Tool::Delete] {
            crate::diagram_tools::ask(&ctx, id, tool);
            frame(vec![]);
            frame(vec![]);
        }
        assert_eq!(design.widgets.len(), 1);
        assert_eq!(design.widgets[0].x, 20);
        assert_eq!(designer.selected, None);
    }

    /// Studio 0.999.200: with live values from a runtime that keeps an alarm history, an alarm
    /// list with PLC alarms has History in the preview, and a click shows the history.
    #[test]
    fn the_live_preview_shows_the_plc_alarm_history_on_history() {
        use plc_studio::visu_alarms::{HistoryEvent, PlcHistory};
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.plc_alarms = true;
        list.preset.rows = vec![DataRow {
            label: "Tank high".into(),
            binding: "Main.Alarm_TankHigh_Active".into(),
            plc: true,
            ..Default::default()
        }];
        design.widgets.push(list);
        let mut designer = Designer { preview: true, live_wanted: true, ..Default::default() };
        let history = PlcHistory {
            available: true,
            events: vec![HistoryEvent {
                seq: 1,
                time_ms: 1_765_101_600_000,
                binding: "Main.Alarm_TankHigh_Active".into(),
                alarm: "TankHigh".into(),
                event: "raised".into(),
                severity: None,
                message: "PLC text".into(),
            }],
            ..Default::default()
        };
        let live = |history: Option<PlcHistory>| LiveData {
            values: Signals::from([("Main.Alarm_TankHigh_Active".into(), plc_studio::visu_signals::Signal::Text("FALSE".into()))]),
            status: String::new(),
            current: true,
            connected: true,
            message: String::new(),
            plc_history: history,
        };
        let ctx = egui::Context::default();
        let mut frame = |designer: &mut Designer, events: Vec<egui::Event>| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1400., 900.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| designer.show(ui, &mut design));
                    });
                },
            )
        };
        let text = |output: &egui::FullOutput, label: &str| {
            output.shapes.iter().find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.job.text == label => Some(text.pos + text.galley.size() / 2.),
                _ => None,
            })
        };
        // Without a history from the runtime: no button.
        designer.set_live(Some(live(None)));
        frame(&mut designer, vec![]);
        let output = frame(&mut designer, vec![]);
        assert!(text(&output, "History").is_none());
        assert!(text(&output, "No active alarms").is_some());
        designer.set_live(Some(live(Some(history))));
        let output = frame(&mut designer, vec![]);
        let button = text(&output, "History").expect("History button");
        assert!(!designer.history_shown());
        frame(&mut designer, vec![egui::Event::PointerMoved(button), egui::Event::PointerButton { pos: button, pressed: true, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE }]);
        frame(&mut designer, vec![egui::Event::PointerButton { pos: button, pressed: false, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE }]);
        assert!(designer.history_shown());
        let output = frame(&mut designer, vec![]);
        // The row's message, not the PLC's text, and the event.
        assert!(text(&output, "Tank high").is_some());
        assert!(text(&output, "Raised").is_some());
        assert!(text(&output, "PLC text").is_none());
    }

    #[test]
    fn rail_inspector_shows_only_properties_of_the_selected_item() {
        let mut design = Design::default();
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 0, design.canvas);
        rail.preset.actions.push(PanelAction {
            label: "Overview".into(),
            ..Default::default()
        });
        design.widgets.push(rail);
        let ctx = egui::Context::default();
        let mut designer = Designer {
            selected: Some(0),
            ..Default::default()
        };
        for selected_button in [None, Some((0, 0))] {
            designer.selected_button = selected_button;
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600., 650.))),
                ..Default::default()
            };
            let output = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    designer.inspector(ui, &mut design);
                });
            });
            let has = |label: &str| {
                output.shapes.iter().any(|clipped| {
                matches!(&clipped.shape, egui::Shape::Text(text) if text.galley.job.text == label)
            })
            };
            assert_eq!(has("General"), selected_button.is_none());
            assert_eq!(has("Position & Size"), selected_button.is_none());
            assert_eq!(has("Appearance"), selected_button.is_some());
            assert!(!has("Component commands"));
            assert!(!has("Button commands"));
            assert!(!has("Remove component"));
            assert!(!has("Remove button"));
        }
    }

    #[test]
    fn layers_scope_distinguishes_active_visible_and_global_components() {
        let active = "Overview";
        let panels = ["", "Overview", "Details"];
        let filtered = |scope: LayersScope| {
            panels
                .into_iter()
                .filter(|panel| scope.includes(panel, active))
                .collect::<Vec<_>>()
        };
        assert_eq!(filtered(LayersScope::All), panels);
        assert_eq!(filtered(LayersScope::ActivePanel), ["Overview"]);
        assert_eq!(filtered(LayersScope::Visible), ["", "Overview"]);
        assert_eq!(filtered(LayersScope::Global), [""]);
        assert!(!LayersScope::ActivePanel.includes("", ""));
    }

    #[test]
    fn layers_search_keeps_multiple_matches_with_shared_rail_context() {
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 0, Canvas::default());
        rail.preset.actions = ["Overview", "Overview", "Settings"]
            .into_iter()
            .map(|label| PanelAction {
                label: label.into(),
                ..Default::default()
            })
            .collect();
        let parent = ["Navigation", "Button Rail", "Global"];
        assert_eq!(
            matching_layer_buttons("global overview", &rail, parent).collect::<Vec<_>>(),
            vec![0, 1]
        );
        assert_eq!(
            matching_layer_buttons("settings", &rail, parent).collect::<Vec<_>>(),
            vec![2]
        );
        assert_eq!(matching_layer_buttons("global", &rail, parent).count(), 0);
    }

    #[test]
    fn canvas_arrows_move_selection_without_stealing_text_input() {
        let ctx = egui::Context::default();
        let mut designer = Designer::default();
        let mut design = Design::default();
        let mut preset = Preset::builtin(Kind::Text);
        preset.title = "Keyboard test component".into();
        design.widgets.push(Widget::new(preset, 0, design.canvas));
        let frame = |designer: &mut Designer, design: &mut Design, events, modifiers| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 650.))),
                    events: procerion_ui::preview::held(modifiers, events),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| designer.show(ui, design));
                    });
                },
            )
        };
        let text_center = |output: &egui::FullOutput, label: &str| {
            output
                .shapes
                .iter()
                .find_map(|clipped| {
                    if let egui::Shape::Text(text) = &clipped.shape {
                        let center = text.pos + text.galley.size() / 2.;
                        (text.galley.job.text == label && clipped.clip_rect.contains(center))
                            .then_some(center)
                    } else {
                        None
                    }
                })
                .expect(label)
        };
        let click_event = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        let arrow = |key, modifiers| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };
        let none = egui::Modifiers::NONE;
        frame(&mut designer, &mut design, vec![], none);
        let output = frame(&mut designer, &mut design, vec![], none);
        let component = text_center(&output, "Keyboard test component");
        frame(
            &mut designer,
            &mut design,
            vec![
                egui::Event::PointerMoved(component),
                click_event(component, true),
            ],
            none,
        );
        let output = frame(
            &mut designer,
            &mut design,
            vec![click_event(component, false)],
            none,
        );
        assert_eq!(designer.selected, Some(0));
        assert_eq!(design.widgets[0].x, 20);
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::ArrowRight, none)],
            none,
        );
        assert_eq!(design.widgets[0].x, 21);
        let shift = egui::Modifiers::SHIFT;
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::ArrowDown, shift)],
            shift,
        );
        assert_eq!(design.widgets[0].y, 30);
        design.widgets[0].layout_locked = true;
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::ArrowRight, none)],
            none,
        );
        assert_eq!(design.widgets[0].x, 21);
        design.widgets[0].layout_locked = false;

        let search = text_center(&output, "Search properties…");
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(search), click_event(search, true)],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![click_event(search, false)],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![
                egui::Event::Text("icon".into()),
                arrow(egui::Key::ArrowLeft, none),
            ],
            none,
        );
        assert_eq!(designer.properties_filter, "icon");
        assert_eq!((design.widgets[0].x, design.widgets[0].y), (21, 30));
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::Delete, none)],
            none,
        );
        assert_eq!(design.widgets.len(), 1);
        frame(
            &mut designer,
            &mut design,
            vec![
                egui::Event::PointerMoved(component),
                click_event(component, true),
            ],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![click_event(component, false)],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::Escape, none)],
            none,
        );
        assert_eq!(designer.selected, None);
        frame(
            &mut designer,
            &mut design,
            vec![click_event(component, true)],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![click_event(component, false)],
            none,
        );
        assert_eq!(designer.selected, Some(0));
        let background = component + vec2(320., 160.);
        frame(
            &mut designer,
            &mut design,
            vec![
                egui::Event::PointerMoved(background),
                click_event(background, true),
            ],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![click_event(background, false)],
            none,
        );
        assert_eq!(designer.selected, None);
        assert_eq!((design.widgets[0].x, design.widgets[0].y), (21, 30));
        frame(
            &mut designer,
            &mut design,
            vec![
                egui::Event::PointerMoved(component),
                click_event(component, true),
            ],
            none,
        );
        frame(
            &mut designer,
            &mut design,
            vec![click_event(component, false)],
            none,
        );
        assert_eq!(designer.selected, Some(0));
        frame(
            &mut designer,
            &mut design,
            vec![arrow(egui::Key::Delete, none)],
            none,
        );
        assert!(design.widgets.is_empty());
        assert_eq!(designer.selected, None);
    }

    #[test]
    fn palette_offers_every_component_once_with_known_icons() {
        let mut listed: Vec<Kind> = PALETTE_GROUPS
            .iter()
            .flat_map(|(_, kinds)| kinds.iter().copied())
            .collect();
        assert_eq!(listed.len(), Kind::ALL.len());
        listed.sort_by_key(|kind| Kind::ALL.iter().position(|all| all == kind));
        listed.dedup();
        assert_eq!(listed, Kind::ALL);
        for kind in Kind::ALL {
            assert!(plc_studio::visu_lucide::contains(component_icon(kind)), "{kind:?}");
            for icon in plc_studio::visu_widgets::icons(kind) {
                assert!(plc_studio::visu_lucide::contains(icon), "{kind:?} {icon}");
            }
            let widget = Widget::new(Preset::builtin(kind), 0, Canvas::Standard);
            let (min_width, min_height) = widget.minimum_size();
            assert!(widget.width >= min_width && widget.height >= min_height);
        }
    }

    #[test]
    fn side_inspector_gives_properties_a_visible_scroll_viewport() {
        let ctx = egui::Context::default();
        let mut designer = Designer {
            selected: Some(0),
            ..Default::default()
        };
        let mut design = Design::default();
        design
            .widgets
            .push(Widget::new(Preset::builtin(Kind::Button), 0, design.canvas));
        let mut visible = false;
        for _ in 0..3 {
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 670.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| designer.show(ui, &mut design));
                    });
                },
            );
            visible = output.shapes.iter().any(|clipped| {
                if let egui::Shape::Text(text) = &clipped.shape {
                    text.galley.job.text == "Lock aspect ratio"
                        && clipped
                            .clip_rect
                            .contains_rect(Rect::from_min_size(text.pos, text.galley.size()))
                } else {
                    false
                }
            });
        }
        assert!(
            visible,
            "The position controls should be visible below General"
        );
    }

    #[test]
    fn rail_drag_can_be_cancelled_or_snapped_and_undone() {
        let ctx = egui::Context::default();
        let mut designer = Designer::default();
        let mut design = Design::default();
        let mut rail = Widget::new(Preset::builtin(Kind::ButtonRail), 0, design.canvas);
        rail.preset.rail_layout = RailLayout::Free;
        rail.preset.actions.push(PanelAction {
            label: "Drag test button".into(),
            position: Some(ButtonPosition { x: 20, y: 50 }),
            ..Default::default()
        });
        rail.preset.actions.push(PanelAction {
            position: Some(ButtonPosition { x: 160, y: 105 }),
            ..Default::default()
        });
        design.widgets.push(rail);
        let original = design.clone();
        let frame = |designer: &mut Designer, design: &mut Design, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 650.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| designer.show(ui, design));
                    });
                },
            )
        };
        frame(&mut designer, &mut design, vec![]);
        let output = frame(&mut designer, &mut design, vec![]);
        let start = output
            .shapes
            .iter()
            .find_map(|item| match &item.shape {
                egui::Shape::Text(text) if text.galley.job.text == "Drag test button" => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap();
        let pointer = |pos, pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(start), pointer(start, true)],
        );
        let end = start + vec2(45., 20.);
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(end)],
        );
        assert!(designer.moving_button.is_some());
        assert_ne!(design, original);
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(design, original);
        assert_eq!(designer.selected_button, Some((0, 0)));
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(end + vec2(12., 0.))],
        );
        frame(
            &mut designer,
            &mut design,
            vec![pointer(end + vec2(12., 0.), false)],
        );
        assert_eq!(design, original);
        assert!(!designer.history.undo(&mut design));
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(start), pointer(start, true)],
        );
        frame(&mut designer, &mut design, vec![pointer(start, false)]);
        assert_eq!(designer.selected_button, Some((0, 0)));
        let escape = || egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&mut designer, &mut design, vec![escape()]);
        assert_eq!(designer.selected, Some(0));
        assert_eq!(designer.selected_button, None);
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert_eq!(designer.selected_button, Some((0, 0)));
        for (key, expected) in [
            (egui::Key::PageDown, 1),
            (egui::Key::PageDown, 1),
            (egui::Key::PageUp, 0),
        ] {
            frame(
                &mut designer,
                &mut design,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
            assert_eq!(designer.selected_button, Some((0, expected)));
        }
        assert_eq!(design, original);
        frame(&mut designer, &mut design, vec![escape()]);
        assert_eq!(designer.selected_button, None);

        frame(&mut designer, &mut design, vec![escape()]);
        assert_eq!(designer.selected, None);

        designer.snap_to_grid = true;
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(start), pointer(start, true)],
        );
        frame(
            &mut designer,
            &mut design,
            vec![egui::Event::PointerMoved(end)],
        );
        assert!(designer.moving_button.is_some());
        frame(&mut designer, &mut design, vec![pointer(end, false)]);
        frame(&mut designer, &mut design, vec![]);
        let rail = &design.widgets[0];
        let position = rail.preset.actions[0].position.unwrap();
        assert_eq!((rail.x + position.x) % GRID, 0);
        assert_eq!((rail.y + position.y) % GRID, 0);
        assert_ne!(design, original);
        assert!(designer.history.undo(&mut design));
        assert_eq!(design, original);
        assert!(!designer.history.undo(&mut design));
    }

    #[test]
    fn cancelled_drag_restores_design_without_recording_undo() {
        let mut design = Design::default();
        let mut history = History::default();
        design.widgets.push(Widget::new(
            Preset::builtin(Kind::ButtonRail),
            0,
            design.canvas,
        ));
        let original = design.clone();
        design.widgets[0].x += 20;
        history.update(original.clone(), &design, true);
        assert!(history.cancel_drag(&mut design));
        assert_eq!(design, original);
        assert!(!history.undo(&mut design));
    }

    #[test]
    fn undo_groups_drag_frames_and_new_edit_clears_redo() {
        let mut history = History::default();
        let mut design = Design::default();
        let empty = design.clone();
        design.widgets.push(Widget::new(
            Preset::builtin(Kind::Gauge),
            0,
            Canvas::Standard,
        ));
        let initial = design.clone();
        history.update(empty.clone(), &design, false);

        for _ in 0..3 {
            let before = design.clone();
            design.widgets[0].move_by(5, 0, Canvas::Standard);
            history.update(before, &design, true);
        }
        let moved = design.clone();
        history.update(moved.clone(), &design, false);
        assert!(history.undo(&mut design));
        assert_eq!(design, initial);
        assert!(history.redo(&mut design));
        assert_eq!(design, moved);
        assert!(history.undo(&mut design));
        design.widgets[0].preset.title = "Power".into();
        history.update(initial, &design, false);
        assert!(!history.redo(&mut design));
        assert!(history.undo(&mut design));
        assert!(history.undo(&mut design));
        assert_eq!(design, empty);
    }

    #[test]
    fn template_bindings_are_checked_for_every_instance() {
        use plc_studio::watch_data::Variable;
        let variable = |path: &str, kind: &str| Variable {
            address: None,
            array: 0,
            element: 0,
            path: path.into(),
            kind: kind.into(),
            size: 1,
        };
        let catalog = crate::visu_symbols::Catalog::from_build(
            "PLC_1",
            &[
                variable("MAININSTANCE.ZONE1.TEMP", "REAL"),
                variable("MAININSTANCE.ZONE2.TEMP", "REAL"),
                variable("MAININSTANCE.ZONE1.HIGH", "BOOL"),
            ],
        );
        let zone = |name: &str, value: &str| {
            (name.to_owned(), [("zone".to_owned(), value.to_owned())].into())
        };
        let two = [zone("Sone 1", "ZONE1"), zone("Sone 2", "ZONE2")];
        let path = "MAININSTANCE.{zone}.TEMP";
        assert_eq!(
            binding_status(&catalog, path, false, &two),
            ("REAL · in the latest build for all 2 instances".into(), false)
        );
        let (text, problem) = binding_status(&catalog, "MAININSTANCE.{zone}.HIGH", true, &two);
        assert!(problem && text.starts_with("Sone 2: MAININSTANCE.ZONE2.HIGH not in"), "{text}");
        assert!(!binding_status(&catalog, path, false, &[]).1);
        assert_eq!(
            binding_status(&catalog, "MAININSTANCE.ZONE1.TEMP", true, &[]),
            ("REAL – alarms need a BOOL signal".into(), true)
        );
    }
}
