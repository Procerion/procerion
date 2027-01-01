#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui::{self, vec2, Rect, RichText};
use plc_studio::{
    hmi_gateway::{login_refusal, needed_role},
    hmi_link::{gateway_has_history, gateway_has_login, gateway_has_pin, CommandAction, GatewayLink, LinkEvent},
    visu_alarms::{local_clock, AlarmEntry, AlarmTracker, PlcHistory},
    visu_design::{role_label, Command, CommandKind, DataRow, Design, Input, Role, Target},
    visu_history::History,
    visu_life::{self, LifeState, LifeWatch},
    visu_native::{
        acknowledge_rect, action_index_at, button_help, history_rect, paint_widget, panel_action,
        parameter_row_at,
        Colors,
        SignalSource,
        WidgetSignal,
    },
    visu_signals::{read_signals, Signal, Signals},
};
use procerion_i18n::{self as i18n, tr};
use procerion_ui as ui;
use std::path::{Path, PathBuf};

fn read_design(path: &Path) -> Result<Design, String> {
    let design = Design::read_json(path)?;
    if design.target != Target::NativeRust {
        return Err(tr("Export the design using Native Rust in Logic Studio.").into());
    }
    Ok(design)
}

/// Why the edge is still without a gateway: only a gateway can prove that the program runs.
const NO_GATEWAY_LIFE: &str = "Only an HMI gateway can show that the PLC's program runs.";

const REFRESH_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

#[derive(Default)]
struct SnapshotRefresh {
    enabled: bool,
    last_read: Option<std::time::Instant>,
    pending: Option<std::sync::mpsc::Receiver<Result<Signals, String>>>,
}

impl SnapshotRefresh {
    fn reset(&mut self) {
        self.pending = None;
        self.last_read = None;
    }

    fn update(&mut self, path: &Path, ctx: &egui::Context) -> Option<Result<Signals, String>> {
        if !self.enabled {
            return None;
        }
        if let Some(receiver) = &self.pending {
            match receiver.try_recv() {
                Ok(result) => {
                    self.pending = None;
                    ctx.request_repaint();
                    return Some(result);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    ctx.request_repaint();
                    return Some(Err(tr("Signal snapshot reader stopped.").into()));
                }
            }
        }
        let remaining = self.last_read.map_or(std::time::Duration::ZERO, |last| {
            REFRESH_INTERVAL.saturating_sub(last.elapsed())
        });
        if remaining.is_zero() {
            let (sender, receiver) = std::sync::mpsc::sync_channel(1);
            let ctx = ctx.clone();
            let path = path.to_owned();
            self.last_read = Some(std::time::Instant::now());
            match std::thread::Builder::new()
                .name("visu-snapshot".into())
                .spawn(move || {
                    let _ = sender.send(read_signals(&path));
                    ctx.request_repaint();
                }) {
                Ok(_) => self.pending = Some(receiver),
                Err(error) => return Some(Err(error.to_string())),
            }
        } else {
            ctx.request_repaint_after(remaining);
        }
        None
    }
}

#[derive(Default)]
struct Player {
    screen: Option<(PathBuf, Design)>,
    active_panel: String,
    error: Option<String>,
    signal_path: Option<PathBuf>,
    signals: Option<Signals>,
    signal_error: Option<String>,
    refresh: SnapshotRefresh,
    alarms: AlarmTracker,
    gateway: Option<GatewayLink>,
    gateway_status: String,
    gateway_dialog: bool,
    gateway_url: String,
    gateway_token: String,
    /// Whether the next connection loads the design from the gateway.
    gateway_design: bool,
    /// The CA a `wss://` gateway is checked against (`--ca` or `PROCERION_HMI_CA`; the
    /// runtime's `ca.pem` for a gateway on the PLC). Empty: the public roots.
    gateway_ca_file: String,
    /// Recent values, so a Trend bound to a single variable draws a curve.
    history: History,
    /// Whether the connected gateway runs command buttons.
    writes: bool,
    next_command: u32,
    /// A command waiting for the operator to confirm it.
    confirm: Option<Command>,
    /// The momentary button held down: widget, button and its command.
    held: Option<(usize, usize, Command)>,
    /// The outcome of the latest command, and whether it failed.
    command_status: Option<(String, bool)>,
    /// The value the operator is typing: path, title, limits and text.
    entry: Option<(String, String, Input, String)>,
    /// The PLC's alarm history, from a gateway that serves it.
    plc_history: Option<PlcHistory>,
    /// Whether the PLC's program proves that it runs: the edge around the board.
    life: LifeWatch,
    /// The clock the edge breathes by.
    life_clock: Option<std::time::Instant>,
    /// Whether the connected gateway logs operators in (0.999.273 or later).
    login_capable: bool,
    /// The operator logged in on this panel, with the role.
    session: Option<(String, Role)>,
    /// The login dialog while it is open.
    login: Option<LoginDialog>,
    /// Whether the gateway takes a PIN and notes activity (0.999.274 or later).
    pin_capable: bool,
    /// When the gateway last heard that the operator is at the panel.
    noted_activity: Option<std::time::Instant>,
}

/// What the operator types to log in, and what the gateway said.
#[derive(Default)]
struct LoginDialog {
    name: String,
    password: String,
    /// With a PIN on the keypad instead of a name and password.
    pin: bool,
    message: String,
    /// Sent; the answer has not come yet.
    waiting: bool,
}

/// The action a command button sends when clicked; a momentary one sends press and release.
fn click_action(kind: CommandKind) -> CommandAction {
    match kind {
        CommandKind::Set => CommandAction::Set,
        CommandKind::Reset => CommandAction::Reset,
        CommandKind::Toggle => CommandAction::Toggle,
        CommandKind::Momentary => CommandAction::Press,
        CommandKind::Value => CommandAction::Value,
    }
}

impl Player {
    fn open(&mut self, path: PathBuf) {
        match read_design(&path) {
            Ok(design) => {
                self.active_panel = design.initial_panel().to_owned();
                self.screen = Some((path, design));
                self.error = None;
                if self.gateway.is_none() {
                    self.alarms.clear();
                    self.track_alarms(&local_clock());
                }
            }
            Err(error) => self.error = Some(i18n::format("Could not open design: {}", &[&error])),
        }
    }

    /// Shows a design, staying on the current panel if the new design has it too.
    fn show_design(&mut self, origin: PathBuf, design: Design) {
        if !design.panel_keys().contains(&self.active_panel.as_str()) {
            self.active_panel = design.initial_panel().to_owned();
        }
        self.screen = Some((origin, design));
        self.error = None;
    }

    fn use_sample_data(&mut self) {
        self.signal_path = None;
        self.signals = None;
        self.signal_error = None;
        self.refresh = SnapshotRefresh::default();
        self.alarms.clear();
        self.gateway = None;
        self.gateway_status.clear();
        self.history.clear();
        self.writes = false;
        self.held = None;
        self.confirm = None;
        self.plc_history = None;
        self.life = LifeWatch::without(tr(NO_GATEWAY_LIFE));
        self.login_capable = false;
        self.pin_capable = false;
        self.session = None;
        self.login = None;
    }

    /// Whether operators may log in with a PIN here.
    fn takes_pin(&self) -> bool {
        self.pin_capable && self.screen.as_ref().is_some_and(|(_, design)| design.login.as_ref().is_some_and(|login| login.pin))
    }

    /// The role the operator is logged in with.
    fn role(&self) -> Option<Role> {
        self.session.as_ref().map(|(_, role)| *role)
    }

    /// Tells the gateway now and then that someone touches the panel, so the login lasts.
    fn note_activity(&mut self, ctx: &egui::Context) {
        if self.session.is_none() || !self.pin_capable {
            return;
        }
        let touched = ctx.input(|input| {
            input.pointer.any_pressed()
                || input.events.iter().any(|event| matches!(event, egui::Event::Key { pressed: true, .. } | egui::Event::Touch { .. }))
        });
        let now = std::time::Instant::now();
        if touched && self.noted_activity.is_none_or(|noted| now - noted >= plc_studio::visu_native::ACTIVITY_NOTE) {
            if let Some(link) = &self.gateway {
                link.active();
                self.noted_activity = Some(now);
            }
        }
    }

    /// Whether the panel's design has operator login.
    fn has_login(&self) -> bool {
        self.screen.as_ref().is_some_and(|(_, design)| design.login.is_some())
    }

    /// Opens the login dialog with why the operator should log in.
    fn ask_login(&mut self, message: String) {
        if !self.login_capable {
            self.command_status = Some((
                format!("{message} {}", tr("This gateway cannot log operators in (procerion-hmi-gateway 0.999.273 or later can).")),
                true,
            ));
            return;
        }
        let name = self.session.as_ref().map(|(user, _)| user.clone()).unwrap_or_default();
        let pin = self.takes_pin();
        self.login = Some(LoginDialog { name, message, pin, ..Default::default() });
    }

    /// Sends a command button's write through the gateway, or says why it cannot.
    fn send_command(&mut self, command: &Command, action: CommandAction) {
        if !command.complete() {
            self.command_status = Some((tr("This button has no variable to write.").into(), true));
            return;
        }
        self.send(&command.path, action, &command.value);
    }

    fn send(&mut self, path: &str, action: CommandAction, value: &str) {
        if self.gateway.is_none() {
            self.command_status = Some((
                tr("Commands are sent only through an HMI gateway; sample data and snapshots are read-only.").into(),
                true,
            ));
            return;
        }
        if !self.writes {
            self.command_status = Some((
                tr("This gateway is read-only. Start it with --allow-writes to use command buttons.").into(),
                true,
            ));
            return;
        }
        let needed = self.screen.as_ref().and_then(|(_, design)| needed_role(design, path, action));
        let session = self.session.as_ref().map(|(user, role)| (user.as_str(), *role));
        if let Some(refusal) = login_refusal(needed, session, &i18n::format("write {}", &[path.trim()])) {
            self.ask_login(refusal);
            return;
        }
        let Some(link) = &self.gateway else { return };
        self.next_command = self.next_command.wrapping_add(1);
        link.command(self.next_command, path, action, value);
    }

    fn connect_gateway(
        &mut self,
        url: &str,
        token: Option<String>,
        design: bool,
        ctx: &egui::Context,
    ) {
        self.use_sample_data();
        let ctx = ctx.clone();
        let client = format!("procerion-visu {}", env!("CARGO_PKG_VERSION"));
        let notify = move || ctx.request_repaint();
        let ca_file = self.gateway_ca_file.trim();
        let ca_pem = match ca_file.is_empty() || !url.trim().starts_with("wss://") {
            true => None,
            false => match std::fs::read_to_string(ca_file) {
                Ok(text) => Some(text),
                Err(error) => {
                    self.gateway = None;
                    self.gateway_status = i18n::format("Could not read the CA certificate {}: {}", &[ca_file, &error.to_string()]);
                    return;
                }
            },
        };
        self.gateway = Some(GatewayLink::connect_with(url, token, &client, design, ca_pem, notify));
        self.signals = Some(Signals::new());
        self.gateway_status = tr("Connecting…").into();
        self.life = LifeWatch::default();
    }

    fn poll_gateway(&mut self) {
        let Some(link) = &self.gateway else { return };
        let gateway_url = link.url.clone();
        for event in link.poll() {
            match event {
                LinkEvent::Connected { server, source, writes } => {
                    self.gateway_status = i18n::format("Gateway · {}", &[&source]);
                    self.login_capable = gateway_has_login(&server);
                    self.pin_capable = gateway_has_pin(&server);
                    self.noted_activity = None;
                    self.session = None;
                    self.signal_error = None;
                    self.writes = writes;
                    self.plc_history = gateway_has_history(&server).then(PlcHistory::default);
                    if visu_life::gateway_has_life(&server) {
                        self.life = LifeWatch::default();
                        if let Some(link) = &self.gateway {
                            link.life();
                        }
                    } else {
                        self.life = LifeWatch::without(
                            tr("The gateway sends no signs of life (gateway 0.999.248 or later)."),
                        );
                    }
                }
                LinkEvent::History { available, full, events, message } => {
                    if let Some(history) = &mut self.plc_history {
                        history.apply(available, full, events, message);
                    }
                }
                LinkEvent::Life { seq, scans, age_ms, limit_ms, message } => {
                    let now = std::time::Instant::now();
                    self.life.receive(now, seq, scans, age_ms, limit_ms, &message);
                }
                LinkEvent::Session { user, role, message } => {
                    self.session = user.zip(role);
                    match (&self.session, &mut self.login) {
                        (Some(_), _) => {
                            self.login = None;
                            self.command_status = None;
                        }
                        (None, Some(dialog)) if dialog.waiting => {
                            dialog.waiting = false;
                            dialog.password.clear();
                            dialog.message = message;
                        }
                        (None, _) if !message.is_empty() => self.command_status = Some((message, true)),
                        (None, _) => {}
                    }
                }
                LinkEvent::CommandResult { ok, message, .. } => {
                    self.command_status = Some((message, !ok));
                }
                LinkEvent::Values { full, values } => {
                    let signals = self.signals.get_or_insert_with(Signals::new);
                    if full {
                        signals.clear();
                    }
                    for (path, value) in values {
                        match value {
                            Some(value) => {
                                signals.insert(path, value);
                            }
                            None => {
                                signals.remove(&path);
                            }
                        }
                    }
                }
                LinkEvent::Design(design) => {
                    let url = PathBuf::from(gateway_url.clone());
                    self.show_design(url, *design);
                }
                LinkEvent::Alarms(entries, _) => self.alarms.replace(entries),
                LinkEvent::Status { online, message } => {
                    self.signal_error =
                        (!online).then(|| i18n::format("The gateway cannot read the PLC: {}", &[&message]));
                }
                LinkEvent::Disconnected(error) => {
                    let url = gateway_url.clone();
                    self.use_sample_data();
                    self.gateway_url = url;
                    self.life.lost(&error);
                    self.signal_error = Some(error);
                    return;
                }
            }
        }
    }

    /// Shows the PLC's alarm history in the alarm lists, or the current alarms again. The
    /// first time the gateway is asked for it; it sends each new event after that.
    fn toggle_history(&mut self) {
        let (Some(history), Some(link)) = (&mut self.plc_history, &self.gateway) else { return };
        history.shown = !history.shown;
        if history.shown {
            link.history(history.after());
        }
    }

    fn acknowledge(&mut self) {
        if self.gateway.is_some() {
            let needed = self.screen.as_ref().and_then(|(_, design)| design.acknowledge_level());
            let session = self.session.as_ref().map(|(user, role)| (user.as_str(), *role));
            if let Some(refusal) = login_refusal(needed, session, tr("acknowledge alarms")) {
                self.ask_login(refusal);
                return;
            }
        }
        match &self.gateway {
            Some(link) => link.acknowledge(),
            None => self.alarms.acknowledge_all(),
        }
    }

    /// The operator's login dialog.
    fn login_ui(&mut self, ctx: &egui::Context) {
        let takes_pin = self.takes_pin();
        let Some(dialog) = &mut self.login else { return };
        let mut send = false;
        let mut cancel = false;
        let closed = ui::dialog(ctx, tr("Operator login"), 320., |ui| {
            if !dialog.message.is_empty() {
                ui.label(&dialog.message);
            }
            if takes_pin {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut dialog.pin, true, "PIN");
                    ui.selectable_value(&mut dialog.pin, false, tr("Name and password"));
                });
                ui.add_space(4.);
            }
            let mut entered = false;
            let ready = if dialog.pin && takes_pin {
                let shown: String = "*".repeat(dialog.password.chars().count());
                ui.label(RichText::new(if shown.is_empty() { " ".to_owned() } else { shown }).size(22.).monospace());
                plc_studio::visu_native::keypad(ui, &mut dialog.password, &plc_studio::visu_native::pin_input());
                dialog.password.retain(|c| c.is_ascii_digit());
                dialog.password.truncate(plc_runtime_client::users::MAX_PIN);
                entered |= ui.input(|i| i.key_pressed(egui::Key::Enter));
                dialog.password.len() >= plc_runtime_client::users::MIN_PIN
            } else {
                ui::column(ui, tr("Username"));
                let name = ui.add(ui::field(&mut dialog.name).desired_width(f32::INFINITY));
                if dialog.name.is_empty() && !name.has_focus() {
                    name.request_focus();
                }
                ui::column(ui, tr("Password"));
                let password = ui.add(ui::field(&mut dialog.password).password(true).desired_width(f32::INFINITY));
                entered |= password.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                !dialog.name.trim().is_empty()
            };
            ui::dialog_buttons(ui, |ui| {
                let pressed = ui::primary(ui, ready && !dialog.waiting, tr("Log in")).clicked();
                send = ready && (pressed || entered);
                cancel = ui.button(tr("Cancel")).clicked();
                if dialog.waiting {
                    ui::note(ui, tr("Checking…"));
                }
            });
        });
        let pin = dialog.pin && takes_pin;
        if send && !dialog.waiting && (pin || !dialog.name.trim().is_empty()) {
            if let Some(link) = &self.gateway {
                if pin {
                    link.login_pin(&dialog.password);
                } else {
                    link.login(&dialog.name, &dialog.password);
                }
                dialog.waiting = true;
                dialog.message.clear();
            }
        }
        if closed || cancel {
            self.login = None;
        }
    }

    fn open_signals(&mut self, path: PathBuf) {
        self.gateway = None;
        self.gateway_status.clear();
        self.history.clear();
        let result = read_signals(&path);
        self.refresh.reset();
        self.refresh.last_read = Some(std::time::Instant::now());
        self.signal_path = Some(path);
        self.apply_signals(result);
    }

    fn apply_signals(&mut self, result: Result<Signals, String>) {
        match result {
            Ok(signals) => {
                self.signals = Some(signals);
                self.signal_error = None;
                self.track_alarms(&local_clock());
            }
            Err(error) => {
                self.signals = None;
                self.signal_error = Some(i18n::format("Could not read signal snapshot: {}", &[&error]));
            }
        }
    }

    fn track_alarms(&mut self, now: &str) {
        if self.signal_path.is_none() || self.gateway.is_some() {
            return;
        }
        let mut alarms = std::mem::take(&mut self.alarms);
        if let Some((_, design)) = &self.screen {
            alarms.update(design, &*self, now);
        }
        self.alarms = alarms;
    }

    fn signal_value(&self, binding: &str) -> WidgetSignal<'_> {
        let binding = binding.trim();
        if !self.live() || binding.is_empty() {
            return WidgetSignal::Sample;
        }
        self.signals
            .as_ref()
            .and_then(|signals| signals.get(binding))
            .map_or(WidgetSignal::Missing, Signal::as_widget)
    }
}

impl SignalSource for Player {
    fn signal(&self, binding: &str) -> WidgetSignal<'_> {
        self.signal_value(binding)
    }

    fn live(&self) -> bool {
        self.signal_path.is_some() || self.gateway.is_some()
    }

    fn alarm(&self, row: &DataRow) -> Option<&AlarmEntry> {
        self.alarms.entry(row)
    }

    fn history(&self, binding: &str) -> Option<&[f64]> {
        self.live().then(|| self.history.get(binding)).flatten()
    }

    fn plc_history(&self) -> Option<&PlcHistory> {
        self.plc_history.as_ref()
    }
}

impl eframe::App for Player {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl Player {
    fn frame(&mut self, ui: &mut egui::Ui) {
        if let Some(path) = &self.signal_path {
            if let Some(result) = self.refresh.update(path, ui) {
                self.apply_signals(result);
            }
        }
        self.poll_gateway();
        self.note_activity(ui);
        // Esc closes a dialog first, and leaves the full screen when none is open.
        let dialog = self.gateway_dialog || self.login.is_some() || self.entry.is_some() || self.confirm.is_some();
        if !dialog && fullscreen(ui) && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            ui.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
        }
        self.confirm_ui(ui);
        self.entry_ui(ui);
        self.login_ui(ui);
        // Values arrive only when they change; sample on a clock so a Trend keeps moving.
        if self.live() {
            if let Some(signals) = &self.signals {
                self.history.sample(signals, std::time::Instant::now());
            }
            ui.request_repaint_after(std::time::Duration::from_millis(250));
        }
        self.gateway_ui(ui);
        self.toolbar_ui(ui);
        self.status_ui(ui);
        let page = egui::Frame::new().fill(ui::editor()).inner_margin(8.);
        egui::CentralPanel::default().frame(page).show(ui, |ui| {
            let Some((_, design)) = &self.screen else {
                self.empty_ui(ui);
                return;
            };
            let available = ui.available_rect_before_wrap();
            let (width, height) = design.canvas.dimensions();
            let scale = (available.width() / width as f32).min(available.height() / height as f32);
            if scale <= 0. {
                return;
            }
            let board = Rect::from_center_size(
                available.center(),
                vec2(width as f32, height as f32) * scale,
            );
            plc_studio::visu_native::set_decimal_comma(design.decimal_comma);
            let painter = ui.painter_at(board);
            let colors = Colors::HMI;
            painter.rect_filled(board, 6., colors.editor);
            let panels = design.panel_keys();
            let mut next_panel = None;
            let mut acknowledge = false;
            let mut toggle_history = false;
            let mut press = None;
            let mut clicked_command: Option<Command> = None;
            let mut entry = None;
            let shown = design.with_attached_flows();
            // A page for some logins only: its widgets stay away until the operator logs in.
            let locked = (!design.sees_page(&self.active_panel, self.role()))
                .then(|| design.page_role(&self.active_panel))
                .flatten();
            for (index, widget) in design.widgets.iter().enumerate() {
                if !widget.visible_in(&self.active_panel) || !widget.shown_with(&*self) {
                    continue;
                }
                if locked.is_some() && !widget.panel.trim().is_empty() {
                    continue;
                }
                let rect = Rect::from_min_size(
                    board.min + vec2(widget.x as f32, widget.y as f32) * scale,
                    vec2(widget.width as f32, widget.height as f32) * scale,
                );
                let response = ui.interact(
                    rect,
                    ui.scope_id().with(("visu-player-widget", index)),
                    egui::Sense::click_and_drag(),
                );
                button_help(widget, rect, scale, &response);
                let button = response
                    .interact_pointer_pos()
                    .and_then(|pointer| action_index_at(widget, rect, scale, pointer));
                // A row of a parameter list counts as a button after the widget's own ones.
                let row = response
                    .interact_pointer_pos()
                    .and_then(|pointer| parameter_row_at(widget, rect, scale, pointer));
                let command = button
                    .and_then(|button| {
                        widget.preset.actions[button].command.clone().map(|command| (button, command))
                    })
                    .or_else(|| {
                        row.and_then(|row| {
                            widget.preset.rows[row]
                                .parameter_command()
                                .map(|command| (widget.preset.actions.len() + row, command))
                        })
                    });
                if let Some((button, command)) = &command {
                    if command.kind == CommandKind::Momentary
                        && response.is_pointer_button_down_on()
                        && self.held.is_none()
                    {
                        press = Some((index, *button, command.clone()));
                    }
                }
                if response.clicked() {
                    if let Some((_, command)) = command.filter(|(_, c)| c.kind != CommandKind::Momentary) {
                        clicked_command = Some(command);
                    }
                    if let Some((path, input)) = row.and_then(|row| widget.preset.rows[row].parameter_input()) {
                        let current = match self.signal_value(path) {
                            WidgetSignal::Text(text) => plc_studio::visu_native::parameter_text(
                                &DataRow { unit: String::new(), ..widget.preset.rows[row.unwrap_or_default()].clone() },
                                text,
                            ),
                            _ => String::new(),
                        };
                        entry = Some((path.to_owned(), widget.preset.rows[row.unwrap_or_default()].label.clone(), input.clone(), current));
                    }
                    if let Some(input) = &widget.preset.input {
                        let path = widget.preset.binding.trim();
                        if !path.is_empty() {
                            let current = match self.signal_value(path) {
                                WidgetSignal::Text(text) => {
                                    plc_studio::visu_native::shown_number(text).into_owned()
                                }
                                _ => String::new(),
                            };
                            // A secret starts empty: the value is never shown.
                            let current = if input.password { String::new() } else { current };
                            entry = Some((path.to_owned(), widget.preset.title.clone(), input.clone(), current));
                        }
                    }
                    let pointer = response.interact_pointer_pos();
                    toggle_history |= self.plc_history.is_some()
                        && pointer.is_some_and(|pointer| {
                            history_rect(widget, rect, scale).is_some_and(|button| button.contains(pointer))
                        });
                    acknowledge |= pointer.is_some_and(|pointer| {
                        acknowledge_rect(widget, rect, scale)
                            .is_some_and(|button| button.contains(pointer))
                    });
                    next_panel = pointer
                        .and_then(|pointer| panel_action(widget, rect, scale, pointer))
                        .filter(|target| panels.contains(target))
                        .map(str::to_owned);
                }
                paint_widget(
                    &painter.with_clip_rect(rect.intersect(board)),
                    rect,
                    &shown.widgets[index],
                    false,
                    scale,
                    colors,
                    &*self,
                    &self.active_panel,
                );
            }
            if let Some(needed) = locked {
                let rect = plc_studio::visu_native::paint_locked_page(&painter, board, needed, colors);
                let response = ui.interact(rect, ui.scope_id().with("visu-locked-page"), egui::Sense::click());
                if response.clicked() && self.gateway.is_some() {
                    self.ask_login(String::new());
                }
            }
            if let Some(panel) = next_panel {
                self.active_panel = panel;
                ui.ctx().request_repaint();
            }
            if let Some((index, button, command)) = press {
                self.send_command(&command, CommandAction::Press);
                self.held = Some((index, button, command));
            }
            // A momentary button is released wherever the pointer goes.
            if self.held.is_some() && !ui.ctx().input(|input| input.pointer.any_down()) {
                if let Some((_, _, command)) = self.held.take() {
                    self.send_command(&command, CommandAction::Release);
                }
            }
            if entry.is_some() {
                self.entry = entry;
            }
            if let Some(command) = clicked_command {
                if command.confirm {
                    self.confirm = Some(command);
                } else {
                    self.send_command(&command, click_action(command.kind));
                }
            }
            if acknowledge {
                self.acknowledge();
                ui.ctx().request_repaint();
            }
            if toggle_history {
                self.toggle_history();
                ui.ctx().request_repaint();
            }
            let now = std::time::Instant::now();
            let state = self.life.state(now);
            let elapsed = now - *self.life_clock.get_or_insert(now);
            let reduced = visu_life::reduced_motion();
            visu_life::paint(&ui.painter_at(board), board, &state, elapsed, reduced);
            if state.is_alive() && !reduced {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
            }
            if let Some(deadline) = self.life.deadline().filter(|deadline| *deadline > now) {
                ui.ctx().request_repaint_after(deadline - now);
            }
        });
    }
}

impl Player {
    /// What the window shows until a design is open.
    fn empty_ui(&mut self, ui: &mut egui::Ui) {
        if self.gateway.is_some() {
            let text = tr("The gateway sends the screen when it has answered.");
            ui::empty(ui, ui::pictures::screen, tr("Waiting for the screen …"), text, None);
            return;
        }
        let connect = ui::empty(
            ui,
            ui::pictures::screen,
            tr("No screen is open"),
            tr("Connect to the HMI gateway on the PLC, or open a design exported from Logic Studio as Native Rust."),
            Some(tr("Connect to gateway …")),
        );
        if connect {
            self.ask_gateway();
        }
        ui.vertical_centered(|ui| {
            if ui.button(tr("Open design …")).clicked() {
                self.pick_design();
            }
        });
    }

    fn pick_design(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Visu design", &["json"]).pick_file() {
            self.open(path);
        }
    }

    fn pick_signals(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("Signal snapshot", &["json"]).pick_file() {
            self.open_signals(path);
        }
    }

    fn ask_gateway(&mut self) {
        self.gateway_dialog = true;
        self.gateway_design = self.screen.is_none();
    }

    /// The dialog that asks for the gateway's address, token and CA.
    fn gateway_ui(&mut self, ctx: &egui::Context) {
        if !self.gateway_dialog {
            return;
        }
        let mut connect = false;
        let mut cancel = false;
        let closed = ui::dialog(ctx, tr("Connect to HMI gateway"), 460., |ui| {
            let wide = f32::INFINITY;
            ui::column(ui, tr("Gateway address"));
            let hint = ui::hint("ws://127.0.0.1:8790");
            let address = ui.add(ui::field(&mut self.gateway_url).hint_text(hint).desired_width(wide));
            ui::note(ui, tr("Add the HMI id when the gateway serves several: ws://plc:8790/sone-2"));
            ui::note(ui, tr("A gateway on a Procerion runtime from v0.72.0 uses wss://."));
            ui.add_space(4.);
            ui::column(ui, tr("Access token (if the gateway requires one)"));
            let token = ui.add(ui::field(&mut self.gateway_token).password(true).desired_width(wide));
            ui.add_space(4.);
            ui::column(ui, tr("CA certificate for wss:// (the runtime's ca.pem; empty: public CAs)"));
            ui.add(ui::field(&mut self.gateway_ca_file).hint_text(ui::hint("ca.pem")).desired_width(wide));
            ui.add_space(4.);
            ui.checkbox(&mut self.gateway_design, tr("Load the design from the gateway"))
                .on_hover_text(tr("Needs procerion-hmi-gateway 0.975.0 or later."));
            let entered = (address.lost_focus() || token.lost_focus()) && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui::dialog_buttons(ui, |ui| {
                connect = ui::primary(ui, true, tr("Connect")).clicked() || entered;
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if connect {
            let url = match self.gateway_url.trim() {
                "" => "ws://127.0.0.1:8790".to_owned(),
                url => url.to_owned(),
            };
            let token = std::mem::take(&mut self.gateway_token);
            let design = self.gateway_design;
            self.connect_gateway(&url, (!token.trim().is_empty()).then_some(token), design, ctx);
            self.gateway_url = url;
        }
        self.gateway_dialog = !(connect || cancel || closed);
    }

    /// The commands at the top: what is open to the left, the operator to the right.
    fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        let bar = egui::Frame::new().fill(ui::panel()).inner_margin(egui::Margin::symmetric(10, 5));
        egui::Panel::top("visu-player-toolbar").frame(bar).show(ui, |ui| {
            ui.horizontal(|ui| {
                procerion_ui::menu::button(ui, tr("Open"), |ui| self.open_menu(ui));
                if self.gateway.is_some() {
                    if ui.button(tr("Disconnect")).clicked() {
                        self.use_sample_data();
                    }
                } else if ui.button(tr("Connect to gateway …")).clicked() {
                    self.ask_gateway();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let full = fullscreen(ui);
                    if ui.button(if full { tr("Exit fullscreen") } else { tr("Fullscreen") }).clicked() {
                        ui.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!full));
                    }
                    if self.gateway.is_some() && self.has_login() {
                        self.session_ui(ui);
                    }
                    let pending = self.alarms.unacknowledged();
                    if pending > 0 {
                        let label = i18n::format("Acknowledge alarms ({})", &[&pending.to_string()]);
                        let button = egui::Button::new(RichText::new(label).color(ui::error()))
                            .stroke(egui::Stroke::new(1_f32, ui::error()));
                        if ui.add(button).clicked() {
                            self.acknowledge();
                        }
                    }
                    // The name takes what the buttons leave.
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if let Some((path, _)) = &self.screen {
                            let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                            ui.add_space(6.);
                            ui.add(egui::Label::new(RichText::new(name).strong()).truncate())
                                .on_hover_text(path.display().to_string());
                        }
                    });
                });
            });
            let messages = [self.error.clone(), self.signal_error.clone()];
            for (at, text) in messages.iter().enumerate() {
                let Some(text) = text else { continue };
                if ui::message(ui, ui::error(), text, Some(tr("Close"))) {
                    match at {
                        0 => self.error = None,
                        _ => self.signal_error = None,
                    }
                }
            }
        });
    }

    fn open_menu(&mut self, ui: &mut egui::Ui) {
        if ui.button(tr("Open design …")).clicked() {
            procerion_ui::menu::close(ui);
            self.pick_design();
        }
        if ui.button(tr("Open signal snapshot …")).clicked() {
            procerion_ui::menu::close(ui);
            self.pick_signals();
        }
        let Some(path) = self.signal_path.clone() else { return };
        ui.separator();
        if ui.checkbox(&mut self.refresh.enabled, tr("Reload the snapshot by itself")).changed() {
            self.refresh.reset();
            ui.ctx().request_repaint();
        }
        if ui.button(tr("Reload snapshot")).clicked() {
            procerion_ui::menu::close(ui);
            self.open_signals(path);
        }
        if ui.button(tr("Use sample data")).clicked() {
            procerion_ui::menu::close(ui);
            self.use_sample_data();
        }
    }

    /// Who is logged in, from the right end of the toolbar.
    fn session_ui(&mut self, ui: &mut egui::Ui) {
        match self.session.clone() {
            Some((user, role)) => {
                if ui.button(tr("Log out")).clicked() {
                    if let Some(link) = &self.gateway {
                        link.logout();
                    }
                }
                ui.label(format!("{user} · {}", tr(role_label(role))));
            }
            None => {
                if ui.button(tr("Log in …")).clicked() {
                    self.ask_login(String::new());
                }
            }
        }
    }

    /// Where the values come from and whether the program runs, and what the last command did.
    fn status_ui(&self, ui: &mut egui::Ui) {
        let bar = egui::Frame::new().fill(ui::panel()).inner_margin(egui::Margin::symmetric(10, 2));
        egui::Panel::bottom("visu-player-status").frame(bar).show(ui, |ui| {
            let mut color = ui::muted();
            let source = if self.gateway.is_some() {
                let program = match self.life.state(std::time::Instant::now()) {
                    LifeState::Breathe { .. } => {
                        color = visu_life::ALIVE;
                        tr("Program runs").to_owned()
                    }
                    LifeState::Still { reason } => tr(&reason).to_owned(),
                };
                format!("{} · {program}", self.gateway_status)
            } else if let Some(path) = &self.signal_path {
                let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
                match self.signals {
                    Some(_) => i18n::format("Snapshot · {}", &[&name]),
                    None => tr("Snapshot unavailable").to_owned(),
                }
            } else if self.gateway_status.is_empty() {
                tr("Sample data").to_owned()
            } else {
                self.gateway_status.clone()
            };
            let (command, failed) = match &self.command_status {
                Some((message, failed)) => (message.as_str(), *failed),
                None if self.writes => (tr("Command buttons write to the PLC"), false),
                None => (tr("Command buttons inactive"), false),
            };
            let line = |ui: &mut egui::Ui, text: &str, color| {
                let label = egui::Label::new(RichText::new(text).size(12.5).color(color)).truncate();
                ui.add(label).on_hover_text(text);
            };
            ui.horizontal(|ui| {
                let half = vec2(ui.available_width() / 2., ui.spacing().interact_size.y);
                ui.allocate_ui_with_layout(half, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.set_width(half.x);
                    ui::dot(ui, color);
                    line(ui, &source, ui::muted());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    line(ui, command, if failed { ui::error() } else { ui::muted() });
                });
            });
        });
    }

    /// Lets the operator type a new value for a widget with operator input.
    fn entry_ui(&mut self, ctx: &egui::Context) {
        let Some((path, title, input, mut text)) = self.entry.take() else { return };
        let mut decision = None;
        let checked = input.check(&text);
        let closed = ui::dialog(ctx, tr("Set value"), 300., |ui| {
            if !title.trim().is_empty() {
                ui.label(&title);
            }
            ui::note(ui, &path);
            let range = input.range_text();
            if !range.is_empty() {
                ui::note(ui, i18n::format("Allowed: {}", &[&range]));
            }
            ui.add_space(4.);
            if input.options.is_empty() {
                let field = ui.add(ui::field(&mut text).password(input.password).desired_width(f32::INFINITY));
                field.request_focus();
                if input.keypad {
                    plc_studio::visu_native::keypad(ui, &mut text, &input);
                }
                plc_studio::visu_native::input_slider(ui, &mut text, &input);
                if let Err(error) = &checked {
                    if !text.trim().is_empty() {
                        ui.colored_label(ui::error(), error);
                    }
                }
                if checked.is_ok() && field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    decision = Some(true);
                }
            } else if let Some(value) = plc_studio::visu_native::option_buttons(ui, &input, &text) {
                // Choices: one click writes the value.
                text = value;
                decision = Some(true);
            }
            ui.add_space(4.);
            ui::note(ui, tr("This changes the running plant."));
            ui::dialog_buttons(ui, |ui| {
                if input.options.is_empty() && ui::primary(ui, checked.is_ok(), tr("Skriv")).clicked() {
                    decision = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    decision = Some(false);
                }
            });
        });
        if closed && decision.is_none() {
            decision = Some(false);
        }
        match (decision, input.check(&text)) {
            (Some(true), Ok(value)) => self.send(&path, CommandAction::Input, &value),
            (Some(_), _) => {}
            (None, _) => self.entry = Some((path, title, input, text)),
        }
    }

    /// Asks the operator to confirm a command marked for confirmation.
    fn confirm_ui(&mut self, ctx: &egui::Context) {
        let Some(command) = self.confirm.clone() else { return };
        let what = match command.kind {
            CommandKind::Set => "TRUE".to_owned(),
            CommandKind::Reset => "FALSE".to_owned(),
            CommandKind::Toggle => tr("the opposite value").to_owned(),
            CommandKind::Momentary => "TRUE".to_owned(),
            CommandKind::Value => command.value.clone(),
        };
        let mut decision = None;
        let closed = ui::dialog(ctx, tr("Confirm command"), 340., |ui| {
            ui.label(i18n::format("Write {} to {}?", &[&what, &command.path]));
            ui::note(ui, tr("This changes the running plant."));
            ui::dialog_buttons(ui, |ui| {
                if ui::primary(ui, true, tr("Skriv")).clicked() {
                    decision = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    decision = Some(false);
                }
            });
        });
        if closed && decision.is_none() {
            decision = Some(false);
        }
        match decision {
            Some(true) => {
                self.confirm = None;
                self.send_command(&command, click_action(command.kind));
            }
            Some(false) => self.confirm = None,
            None => {}
        }
    }
}

fn fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().fullscreen.unwrap_or(false))
}

/// Studio's dark look in the HMI's own colours, so the frame and the screen are one.
fn palette() -> ui::Palette {
    let hmi = Colors::HMI;
    ui::Palette {
        toolbar: hmi.toolbar,
        panel: hmi.toolbar,
        editor: hmi.editor,
        accent: hmi.accent,
        muted: hmi.muted,
        text: hmi.text,
        border: hmi.border,
        on_accent: hmi.editor,
        ..ui::Palette::DARK
    }
}

/// The CA file for a `wss://` gateway: `--ca <file>` (or `--ca=<file>`), else
/// `PROCERION_HMI_CA`; the other arguments in their order.
fn ca_argument(args: Vec<std::ffi::OsString>) -> (String, Vec<std::ffi::OsString>) {
    let mut ca = std::env::var("PROCERION_HMI_CA").unwrap_or_default();
    let mut rest = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--ca") => ca = args.next().and_then(|v| v.into_string().ok()).unwrap_or_default(),
            Some(value) if value.starts_with("--ca=") => ca = value["--ca=".len()..].to_owned(),
            _ => rest.push(arg),
        }
    }
    (ca.trim().to_owned(), rest)
}

/// The language rows are shown in: `--language de` (or `--language=de`), else
/// `PROCERION_LANGUAGE`; the other arguments in their order.
fn language_argument(args: Vec<std::ffi::OsString>) -> (String, Vec<std::ffi::OsString>) {
    let mut language = std::env::var("PROCERION_LANGUAGE").unwrap_or_default();
    let mut rest = Vec::new();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--language") => language = args.next().and_then(|v| v.into_string().ok()).unwrap_or_default(),
            Some(value) if value.starts_with("--language=") => language = value["--language=".len()..].to_owned(),
            _ => rest.push(arg),
        }
    }
    (language.trim().to_owned(), rest)
}

fn main() -> eframe::Result<()> {
    let (language, args) = language_argument(std::env::args_os().skip(1).collect());
    i18n::install(&[include_str!("../translations.tsv")]);
    // Without a language of its own, the one chosen in the Studio of the same folder.
    if language.is_empty() || !i18n::set_code(&language) {
        i18n::set_language_file(plc_studio::state::path("language"));
        i18n::load_language_file();
    }
    plc_studio::visu_native::set_language(&language);
    let (ca, args) = ca_argument(args);
    let mut player = Player { life: LifeWatch::without(tr(NO_GATEWAY_LIFE)), ..Player::default() };
    player.gateway_ca_file = ca;
    let mut args = args.into_iter().peekable();
    let mut gateway = None;
    // `procerion-visu ws://plc:8790/sone-2` loads the design from the gateway.
    match args.peek().and_then(|first| first.to_str()) {
        Some(url) if url.starts_with("ws://") || url.starts_with("wss://") => {
            gateway = Some(url.to_owned());
            player.gateway_design = true;
            args.next();
        }
        _ => {
            if let Some(path) = args.next() {
                player.open(PathBuf::from(path));
            }
        }
    }
    if let Some(source) = args.next().filter(|_| gateway.is_none()) {
        match source.to_str().filter(|source| source.starts_with("ws://") || source.starts_with("wss://")) {
            Some(url) => gateway = Some(url.to_owned()),
            None => player.open_signals(PathBuf::from(source)),
        }
    }
    eframe::run_native(
        "Procerion Visu Player",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_icon(ui::icon()).with_inner_size([1024., 720.]).with_min_inner_size([560., 360.]),
            ..Default::default()
        },
        Box::new(move |creation| {
            // The HMI is dark whatever Windows is set to, as its web page.
            ui::font(&creation.egui_ctx);
            ui::fix(&creation.egui_ctx, palette());
            if let Some(url) = gateway {
                let token = std::env::var("PROCERION_HMI_TOKEN").ok();
                let design = player.gateway_design;
                player.connect_gateway(&url, token, design, &creation.egui_ctx);
                player.gateway_url = url;
            }
            Ok(Box::new(player))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_studio::visu_design::{Canvas, Kind, Preset, Widget};

    #[test]
    fn the_language_argument_is_taken_out_of_the_arguments() {
        let args = |list: &[&str]| list.iter().map(std::ffi::OsString::from).collect::<Vec<_>>();
        let (language, rest) = language_argument(args(&["--language", "de", "ws://plc:8790/sone-1"]));
        assert_eq!(language, "de");
        assert_eq!(rest, args(&["ws://plc:8790/sone-1"]));
        let (language, rest) = language_argument(args(&["design.json", "--language=fr", "values.json"]));
        assert_eq!(language, "fr");
        assert_eq!(rest, args(&["design.json", "values.json"]));
        let (ca, rest) = ca_argument(args(&["wss://plc:8790/sone-1", "--ca", "ca.pem"]));
        assert_eq!(ca, "ca.pem");
        assert_eq!(rest, args(&["wss://plc:8790/sone-1"]));
    }

    #[test]
    fn auto_reload_reads_a_changed_snapshot_on_worker() {
        let path = std::env::temp_dir().join(format!(
            "procerion-visu-refresh-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, r#"{"PV.PowerKw":1}"#).unwrap();
        let mut player = Player::default();
        player.open_signals(path.clone());
        std::fs::write(&path, r#"{"PV.PowerKw":2}"#).unwrap();
        let ctx = egui::Context::default();
        assert!(player.refresh.update(&path, &ctx).is_none());
        assert!(player.refresh.pending.is_none());
        player.refresh.enabled = true;
        player.refresh.reset();
        assert!(player.refresh.update(&path, &ctx).is_none());
        let updated = player
            .refresh
            .pending
            .as_ref()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(2))
            .unwrap();
        std::fs::remove_file(path).unwrap();
        player.apply_signals(updated);
        assert_eq!(player.signal_value("PV.PowerKw"), WidgetSignal::Text("2"));
    }

    #[test]
    fn snapshot_uses_bound_signals_and_clears_values_when_reload_fails() {
        let path = std::env::temp_dir().join(format!(
            "procerion-visu-signals-{}.json",
            std::process::id()
        ));
        std::fs::write(
            &path,
            r#"{"PV.PowerKw":128.5,"Room.Light":true,"PV.History":[1,3,2]}"#,
        )
        .unwrap();
        let mut player = Player::default();
        assert_eq!(player.signal_value("PV.PowerKw"), WidgetSignal::Sample);
        player.open_signals(path.clone());
        assert_eq!(
            player.signal_value("PV.PowerKw"),
            WidgetSignal::Text("128.5")
        );
        assert_eq!(player.signal_value("Room.Light"), WidgetSignal::Text("On"));
        assert_eq!(
            player.signal_value("PV.History"),
            WidgetSignal::Series(&[1., 3., 2.])
        );
        assert_eq!(player.signal_value("Unknown"), WidgetSignal::Missing);
        assert_eq!(player.signal_value(""), WidgetSignal::Sample);
        std::fs::write(&path, "{").unwrap();
        player.open_signals(path.clone());
        std::fs::remove_file(path).unwrap();
        assert!(player.signal_error.is_some());
        assert_eq!(player.signal_value("PV.PowerKw"), WidgetSignal::Missing);
    }

    #[test]
    fn opens_native_export_and_keeps_it_when_the_next_file_is_invalid() {
        let path =
            std::env::temp_dir().join(format!("procerion-visu-player-{}.json", std::process::id()));
        let design = Design {
            target: Target::NativeRust,
            widgets: vec![Widget::new(
                Preset::builtin(Kind::Toolpath),
                0,
                Canvas::Standard,
            )],
            ..Default::default()
        };
        std::fs::write(&path, design.export().unwrap()).unwrap();
        let mut player = Player::default();
        player.open(path.clone());
        assert_eq!(player.screen.as_ref().unwrap().1, design);
        std::fs::write(&path, "{").unwrap();
        player.open(path.clone());
        std::fs::remove_file(path).unwrap();
        assert!(player.error.is_some());
        assert_eq!(player.screen.unwrap().1, design);
    }

    #[test]
    fn snapshot_alarms_keep_their_time_until_acknowledged_and_reset_on_new_design() {
        let path =
            std::env::temp_dir().join(format!("procerion-visu-alarms-{}.json", std::process::id()));
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, Canvas::Standard);
        list.preset.rows = vec![DataRow {
            label: "Tank high".into(),
            binding: "Tank.High".into(),
            ..Default::default()
        }];
        let row = list.preset.rows[0].clone();
        let mut player = Player {
            screen: Some((
                PathBuf::new(),
                Design {
                    target: Target::NativeRust,
                    widgets: vec![list],
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        std::fs::write(&path, r#"{"Tank.High":true}"#).unwrap();
        player.open_signals(path.clone());
        let since = player.alarm(&row).unwrap().since.clone();
        assert_eq!(player.alarms.unacknowledged(), 1);
        player.alarms.acknowledge_all();
        std::fs::write(&path, "{").unwrap();
        player.open_signals(path.clone());
        assert_eq!(player.alarm(&row).unwrap().since, since);
        std::fs::write(&path, r#"{"Tank.High":false}"#).unwrap();
        player.open_signals(path.clone());
        std::fs::remove_file(path).unwrap();
        assert!(player.alarm(&row).is_none());
    }

    /// The empty window offers the gateway; Esc closes the dialog again.
    #[test]
    fn the_empty_window_asks_for_the_gateway() {
        let ctx = egui::Context::default();
        ui::fix(&ctx, palette());
        let mut player = Player::default();
        let mut frame = |events: Vec<egui::Event>| {
            let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(900., 600.)));
            let output = procerion_ui::preview::run(&ctx, egui::RawInput { screen_rect, events, ..Default::default() }, |ctx| player.frame(ctx));
            // The one in the toolbar comes first, or last, by the order of the panels.
            let button = output.shapes.iter().filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == "Connect to gateway …" => Some(text.pos + text.galley.size() / 2.),
                _ => None,
            });
            (button.max_by(|a, b| a.y.total_cmp(&b.y)), player.gateway_dialog)
        };
        frame(vec![]);
        let pos = frame(vec![]).0.expect("the button of the empty page");
        assert!(pos.y > 150., "{pos:?}");
        let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(vec![egui::Event::PointerMoved(pos), button(true)]);
        assert!(frame(vec![button(false)]).1);
        assert!(frame(vec![]).1);
        let key = egui::Event::Key { key: egui::Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() };
        assert!(!frame(vec![key]).1);
    }

    /// The window with and without a screen, and its dialogs:
    /// `PROCERION_UI_PREVIEW=folder cargo test --bin procerion-visu previews -- --ignored`.
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_previews_of_the_window() {
        use procerion_ui::preview;
        let out = preview::folder().expect("PROCERION_UI_PREVIEW");
        i18n::install(&[include_str!("../translations.tsv")]);
        i18n::set_code(&std::env::var("PROCERION_LANGUAGE").unwrap_or_default());
        let kinds = [Kind::Gauge, Kind::Trend, Kind::Tank, Kind::Pump, Kind::AlarmList, Kind::Numeric];
        let widgets = kinds.into_iter().enumerate().map(|(at, kind)| {
            let mut widget = Widget::new(Preset::builtin(kind), at, Canvas::Standard);
            (widget.x, widget.y) = (40 + (at % 3) as u32 * 310, 40 + (at / 3) as u32 * 280);
            widget
        });
        let mut design = Design { target: Target::NativeRust, widgets: widgets.collect(), ..Default::default() };
        design.login = Some(plc_studio::visu_design::LoginPolicy { pin: true, ..Default::default() });
        let input = Input { min: "0".into(), max: "100".into(), keypad: true, ..Default::default() };
        let command = Command { path: "Main.Start".into(), confirm: true, ..Default::default() };
        for name in ["empty", "screen", "connect", "login", "value", "confirm", "narrow"] {
            let mut player = Player { life: LifeWatch::without(tr(NO_GATEWAY_LIFE)), ..Player::default() };
            if name != "empty" {
                player.screen = Some((PathBuf::from("C:/HMI/pump-station.json"), design.clone()));
            }
            match name {
                "connect" => player.ask_gateway(),
                "login" => {
                    player.pin_capable = true;
                    player.login = Some(LoginDialog { name: "kari".into(), ..Default::default() });
                }
                "value" => player.entry = Some(("Main.Setpoint".into(), "Setpoint".into(), input.clone(), "120".into())),
                "confirm" => player.confirm = Some(command.clone()),
                "narrow" => {
                    player.signal_error = Some(i18n::format("Could not reach the gateway: {}", &["os error 10060"]));
                    player.command_status = Some((tr("This button has no variable to write.").into(), true));
                }
                _ => {}
            }
            let ctx = egui::Context::default();
            ui::fix(&ctx, palette());
            let size = if name == "narrow" { vec2(600., 460.) } else { vec2(1024., 720.) };
            let svg = preview::render(&ctx, size, |ctx| player.frame(ctx));
            std::fs::write(out.join(format!("visu-{name}.svg")), svg).unwrap();
        }
    }
}
