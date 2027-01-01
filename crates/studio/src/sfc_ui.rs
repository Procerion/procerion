//! The SFC editor (Studio 0.999.125, phase 2 in 0.999.127): the chart as a diagram, steps in
//! rows by their distance from the initial step with branches side by side and jumps back
//! written "→ Step" as in CODESYS, or as a column; a properties panel for the selected step or
//! transition; the chart's problems above. Undo and redo; active steps light up online.
use crate::diagram_tools::{Tool, Tools};
use crate::sfc::{Action, Chart, Qualifier, Target};
use eframe::egui::{self, Align2, FontId, Pos2, Rect, Sense, Stroke, Vec2};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Selection {
    Step(u32),
    Transition(u32),
}

const STEP: Vec2 = Vec2::new(150., 34.);
const BAR: Vec2 = Vec2::new(40., 4.);
const LEFT: f32 = 24.;

/// Changes to undo and redo; a burst of edits (typing) within a second is one step.
#[derive(Clone, Default)]
struct History {
    undo: Vec<Chart>,
    redo: Vec<Chart>,
    last: Option<std::time::Instant>,
}

const HISTORY: usize = 100;

impl History {
    /// After a frame: `before` can be undone when the chart changed, once per burst of edits.
    fn remember(&mut self, before: Chart, chart: &Chart, now: std::time::Instant) {
        if *chart == before {
            return;
        }
        if self.last.is_none_or(|at| now.duration_since(at) > std::time::Duration::from_secs(1)) {
            self.undo.push(before);
            if self.undo.len() > HISTORY {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last = Some(now);
    }

    fn undo(&mut self, chart: &mut Chart) -> bool {
        let Some(previous) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(chart, previous));
        self.last = None;
        true
    }

    fn redo(&mut self, chart: &mut Chart) -> bool {
        let Some(next) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(chart, next));
        self.last = None;
        true
    }
}

/// A change made in the diagram by dragging, applied after it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Edit {
    /// A step dragged to a new place: its offset from the layout.
    Move(u32, [i32; 2]),
    /// A new transition, dragged from the first step's handle to the second step.
    Connect(u32, u32),
}

/// A step being dragged: which, its offset when the drag started, and how far it has gone.
type Drag = (u32, [i32; 2], Vec2);

/// Offsets snap to this grid.
const GRID: f32 = 10.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum View {
    #[default]
    Diagram,
    Column,
}

/// Shows the editor. `declarations` gives the BOOL variables to pick from.
/// The body of the macro step at `path` (macro step ids from the top), or None when one of
/// them is gone.
fn body_at<'a>(chart: &'a mut Chart, path: &[u32]) -> Option<&'a mut Chart> {
    match path.split_first() {
        None => Some(chart),
        Some((first, rest)) => body_at(chart.steps.iter_mut().find(|s| s.id == *first)?.body.as_mut()?, rest),
    }
}

/// The names of the macro steps along `path`.
fn path_names(chart: &Chart, path: &[u32]) -> Vec<String> {
    let mut names = Vec::new();
    let mut current = chart;
    for id in path {
        let Some(step) = current.step(*id) else { break };
        names.push(step.name.clone());
        let Some(body) = &step.body else { break };
        current = body;
    }
    names
}

pub fn show(ui: &mut egui::Ui, chart: &mut Chart, declarations: &str, editable: bool, id: egui::Id) {
    let path_id = id.with("sfc-path");
    let mut path = ui.ctx().data_mut(|d| d.get_temp::<Vec<u32>>(path_id)).unwrap_or_default();
    while body_at(chart, &path).is_none() {
        path.pop();
    }
    let selection_id = id.with(("sfc-selection", path.clone()));
    let history_id = id.with("sfc-history");
    let view_id = id.with("sfc-view");
    let mut selection = ui.ctx().data_mut(|d| d.get_temp::<Option<Selection>>(selection_id)).flatten();
    let mut history = ui.ctx().data_mut(|d| d.get_temp::<History>(history_id)).unwrap_or_default();
    let mut view = ui.ctx().data_mut(|d| d.get_temp::<View>(view_id)).unwrap_or_default();
    let before = chart.clone();
    let mut restored = false;
    let mut open = None;
    // A selection whose item is gone.
    if let Some(current) = body_at(chart, &path) {
        selection = selection.filter(|s| match s {
            Selection::Step(step) => current.step(*step).is_some(),
            Selection::Transition(t) => current.transitions.iter().any(|x| x.id == *t),
        });
    }
    // The other tools are in the ribbon's SFC tab.
    let mut tools = Tools::begin(ui.ctx(), id);
    let mut leave = false;
    let help_id = id.with("sfc-help");
    let mut help = ui.data(|d| d.get_temp::<bool>(help_id)).unwrap_or(false);
    ui.horizontal(|ui| {
        crate::theme::flat(ui);
        // Ctrl+Z / Ctrl+Y only while no text field has the keys.
        let free = editable && ui.memory(|m| m.focused().is_none());
        let (undo_key, redo_key) = if free {
            ui.input_mut(|i| {
                (
                    i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Z)),
                    i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Y))
                        || i.consume_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND | egui::Modifiers::SHIFT, egui::Key::Z)),
                )
            })
        } else {
            (false, false)
        };
        let can_undo = editable && !history.undo.is_empty();
        if crate::icons::tool(ui, can_undo, "undo", "Undo (Ctrl+Z)").clicked() | tools.offer(Tool::Undo, can_undo) | undo_key {
            restored |= history.undo(chart);
        }
        let can_redo = editable && !history.redo.is_empty();
        if crate::icons::tool(ui, can_redo, "redo", "Redo (Ctrl+Y)").clicked() | tools.offer(Tool::Redo, can_redo) | redo_key {
            restored |= history.redo(chart);
        }
        // Inside a macro step: where, and the way back.
        if !path.is_empty() {
            ui.separator();
            if ui.link(crate::i18n::tr("Chart")).clicked() {
                path.clear();
            }
            for (depth, name) in path_names(chart, &path).iter().enumerate() {
                ui.label("›");
                if ui.link(name).on_hover_text(crate::i18n::tr("Macro step")).clicked() {
                    path.truncate(depth + 1);
                }
            }
        }
        // How the chart is read and edited: behind the button, not under the chart.
        help_button(ui, &mut help);
        if crate::online_values::active(ui.ctx()) {
            ui.separator();
            ui.label(egui::RichText::new(crate::i18n::tr("● Online: active steps are green")).small().color(crate::theme::success()));
        }
    });
    for (tool, choice) in [(Tool::DiagramView, View::Diagram), (Tool::ColumnView, View::Column)] {
        if tools.offer_state(tool, true, view == choice) {
            view = choice;
        }
    }
    let taken = chart.all_names();
    if let Some(current) = body_at(chart, &path) {
        let selected_step = match selection {
            Some(Selection::Step(step)) => current.step(step),
            _ => None,
        };
        if tools.offer(Tool::OpenMacro, selected_step.is_some_and(|s| s.body.is_some())) {
            open = selected_step.map(|s| s.id);
        }
        edit_tools(&mut tools, current, &mut selection, editable, &taken);
    }
    leave |= tools.offer(Tool::LeaveMacro, !path.is_empty());
    tools.end(ui.ctx(), id);
    ui.data_mut(|d| d.insert_temp(help_id, help));
    if help {
        help_text(ui);
    }
    ui.separator();
    let problems = chart.problems(declarations);
    if !problems.is_empty() {
        egui::ScrollArea::vertical().id_salt(id.with("sfc-problems")).max_height(60.).show(ui, |ui| {
            for problem in &problems {
                ui.colored_label(crate::theme::warning(), format!("⚠ {problem}"));
            }
        });
        ui.separator();
    }
    let height = (ui.available_height() - 8.).max(200.);
    let taken = chart.all_names();
    let inside = !path.is_empty();
    let Some(current) = body_at(chart, &path) else { return };
    let mut edit = None;
    // The keys, while no text field has them and no menu is open.
    let mut back = leave;
    if !ui.ctx().egui_wants_keyboard_input() && !egui::Popup::is_any_open(ui.ctx()) {
        match keyboard(ui, current, &mut selection, editable, &taken, inside) {
            Some(Jump::Open(step)) => open = Some(step),
            Some(Jump::Back) => back = true,
            None => {}
        }
    }
    // Beside the diagram when the pane has room for both, else under it (0.999.276: in a
    // narrow pane the properties ran past its right edge).
    let side_by_side = ui.available_width() >= 640.;
    let full = ui.available_width();
    // With nothing selected there is only the reset condition to show, so the chart gets the room.
    let below = if selection.is_none() { if inside { 28. } else { 58. } } else { height * 0.4 };
    let chart_height = if side_by_side { height } else { (height - below - 14.).max(180.) };
    let (chart_size, properties_size) = if side_by_side {
        (egui::vec2(full - 380., height), egui::vec2(360., height))
    } else {
        (egui::vec2(full, chart_height), egui::vec2(full, if selection.is_none() { below } else { (height - chart_height).max(140.) }))
    };
    let layout = if side_by_side { egui::Layout::left_to_right(egui::Align::Min) } else { egui::Layout::top_down(egui::Align::Min) };
    ui.with_layout(layout, |ui| {
        ui.allocate_ui_with_layout(chart_size, egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::Frame::new().fill(crate::theme::editor()).stroke(Stroke::new(1_f32, crate::theme::border())).corner_radius(4).show(ui, |ui| {
                ui.set_min_size(chart_size - egui::vec2(4., 4.));
                egui::ScrollArea::both().id_salt(id.with("sfc-canvas")).auto_shrink([false, false]).show(ui, |ui| match view {
                    View::Diagram => diagram(ui, current, &mut selection, &mut open, &mut edit, inside),
                    View::Column => canvas(ui, current, &mut selection, &mut open, inside),
                });
            });
        });
        ui.separator();
        ui.allocate_ui_with_layout(properties_size, egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical().id_salt(id.with("sfc-properties")).auto_shrink([false, false]).show(ui, |ui| {
                properties(ui, current, &mut selection, declarations, &Context { editable, taken: &taken, inside }, &mut open);
            });
        });
    });
    if let Some(edit) = edit.filter(|_| editable) {
        match edit {
            Edit::Move(id, offset) => {
                if let Some(step) = current.steps.iter_mut().find(|s| s.id == id) {
                    step.offset = (offset != [0, 0]).then_some(offset);
                }
            }
            Edit::Connect(from, to) => {
                let transition = current.add_transition(from, to);
                selection = Some(Selection::Transition(transition));
            }
        }
    }
    if !restored {
        history.remember(before, chart, std::time::Instant::now());
    }
    if let Some(step) = open {
        path.push(step);
    } else if back {
        // Out of the macro step, with it selected.
        let left = path.pop();
        ui.ctx().data_mut(|d| d.insert_temp(id.with(("sfc-selection", path.clone())), left.map(Selection::Step)));
    }
    ui.ctx().data_mut(|d| {
        d.insert_temp(path_id, path);
        d.insert_temp(selection_id, selection);
        d.insert_temp(history_id, history);
        d.insert_temp(view_id, view);
    });
}

/// The note under a step without transitions out: inside a macro step it is the final step.
fn stays(inside: bool) -> &'static str {
    if inside {
        "(final step: the macro step is left from here)"
    } else {
        "(no transition: the step stays active)"
    }
}

/// Where a key takes the editor: into a macro step, or back out of one.
enum Jump {
    Open(u32),
    Back,
}

/// The keys of the chart: ↓/↑ follow it from a step to its transition to the next step and
/// back, ←/→ go to the neighbour in the row or the next branch; Alt+↑/↓ move the selected item
/// (a transition: its priority), Delete removes it, Insert adds a step after it, Enter opens a
/// macro step and Esc leaves it.
fn keyboard(ui: &egui::Ui, chart: &mut Chart, selection: &mut Option<Selection>, editable: bool, taken: &[String], inside: bool) -> Option<Jump> {
    use egui::{Key, Modifiers};
    let pressed = |modifiers: Modifiers, key: Key| ui.input_mut(|i| i.consume_key(modifiers, key));
    // Esc only inside a macro step, so a dialog's Esc is left alone elsewhere.
    if inside && pressed(Modifiers::NONE, Key::Escape) {
        return Some(Jump::Back);
    }
    if editable && pressed(Modifiers::ALT, Key::ArrowUp) {
        move_selected(chart, *selection, -1);
        return None;
    }
    if editable && pressed(Modifiers::ALT, Key::ArrowDown) {
        move_selected(chart, *selection, 1);
        return None;
    }
    if editable && pressed(Modifiers::NONE, Key::Insert) {
        let from = match *selection {
            Some(Selection::Step(step)) => Some(step),
            Some(Selection::Transition(t)) => chart.transitions.iter().find(|x| x.id == t).and_then(|x| x.to.first().copied()),
            None => chart.steps.last().map(|s| s.id),
        };
        let step = chart.add_step_avoiding(taken);
        if let Some(from) = from.filter(|&f| f != step) {
            chart.add_transition(from, step);
        }
        *selection = Some(Selection::Step(step));
        return None;
    }
    let [down, up, left, right] = [Key::ArrowDown, Key::ArrowUp, Key::ArrowLeft, Key::ArrowRight].map(|key| pressed(Modifiers::NONE, key));
    let enter = pressed(Modifiers::NONE, Key::Enter);
    let delete = editable && pressed(Modifiers::NONE, Key::Delete);
    // A neighbour in `list` of `item`, `by` places on.
    fn beside(list: &[u32], item: u32, by: isize) -> Option<u32> {
        let at = list.iter().position(|&x| x == item)? as isize + by;
        (at >= 0).then(|| list.get(at as usize).copied()).flatten()
    }
    let sideways = if right { 1 } else if left { -1 } else { 0 };
    match *selection {
        None => {
            if down || up || left || right {
                *selection = rows(chart).first().and_then(|row| row.first()).map(|&id| Selection::Step(id));
            }
        }
        Some(Selection::Step(id)) => {
            if delete {
                chart.remove_step(id);
                *selection = None;
            } else if enter && chart.step(id).is_some_and(|s| s.body.is_some()) {
                return Some(Jump::Open(id));
            } else if down {
                if let Some(t) = chart.outgoing(id).next() {
                    *selection = Some(Selection::Transition(t.id));
                }
            } else if up {
                if let Some(t) = chart.transitions.iter().find(|t| t.to.contains(&id)) {
                    *selection = Some(Selection::Transition(t.id));
                }
            } else if sideways != 0 {
                let row = rows(chart).into_iter().find(|row| row.contains(&id)).unwrap_or_default();
                if let Some(next) = beside(&row, id, sideways) {
                    *selection = Some(Selection::Step(next));
                }
            }
        }
        Some(Selection::Transition(id)) => {
            let transition = chart.transitions.iter().find(|t| t.id == id).cloned()?;
            if delete {
                chart.transitions.retain(|t| t.id != id);
                *selection = None;
            } else if down {
                *selection = transition.to.first().map(|&s| Selection::Step(s));
            } else if up {
                *selection = transition.from.first().map(|&s| Selection::Step(s));
            } else if sideways != 0 {
                let siblings: Vec<u32> = transition.from.first().map(|&s| chart.outgoing(s).map(|t| t.id).collect()).unwrap_or_default();
                if let Some(next) = beside(&siblings, id, sideways) {
                    *selection = Some(Selection::Transition(next));
                }
            }
        }
    }
    None
}

/// The step online: whether it is active, and its time, from the Watch samples.
fn online(ui: &egui::Ui, name: &str) -> Option<(bool, Option<String>)> {
    let active = crate::online_values::value(ui.ctx(), &format!("{name}_X"))?;
    let on = matches!(active.raw.trim().to_ascii_uppercase().as_str(), "TRUE" | "1");
    let time = crate::online_values::value(ui.ctx(), &format!("{name}_T")).map(|v| v.raw);
    Some((on, time))
}

/// Paints a step box: initial with a double border, selected in the accent, active online in
/// green with its time beside it.
/// What a step shows: whether it is active, for how long, and the variables in its actions.
fn watched_names(step: &crate::sfc::Step) -> Vec<String> {
    let mut names = vec![format!("{}_X", step.name), format!("{}_T", step.name)];
    for action in &step.actions {
        let text = match &action.target {
            Target::Variable(text) | Target::Code(text) => text,
        };
        for name in crate::watch_requests::names_in(text) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
    }
    names.truncate(20);
    names
}

fn paint_step(ui: &egui::Ui, painter: &egui::Painter, rect: Rect, step: &crate::sfc::Step, selected: bool) {
    let live = online(ui, &step.name);
    let active = live.as_ref().is_some_and(|(on, _)| *on);
    let fill = if active {
        crate::theme::panel().lerp_to_gamma(crate::theme::success(), 0.35)
    } else if selected {
        crate::theme::selection()
    } else {
        crate::theme::panel()
    };
    let color = if selected { crate::theme::accent() } else if active { crate::theme::success() } else { crate::theme::border() };
    let border = Stroke::new(if selected || active { 2.0_f32 } else { 1.5 }, color);
    painter.rect(rect, 2., fill, border, egui::StrokeKind::Inside);
    if step.initial {
        painter.rect_stroke(rect.shrink(3.), 1., Stroke::new(1_f32, color), egui::StrokeKind::Inside);
    }
    // A macro step: a line under its top and over its bottom, as in IEC 61131-3.
    if step.body.is_some() {
        for y in [rect.top() + 5., rect.bottom() - 5.] {
            painter.line_segment([Pos2::new(rect.left() + 1., y), Pos2::new(rect.right() - 1., y)], Stroke::new(1.5_f32, color));
        }
    }
    // Active also by a mark, not by the colour alone: a light theme can select in green too.
    let name = if active { format!("● {}", step.name) } else { step.name.clone() };
    painter.text(rect.center(), Align2::CENTER_CENTER, name, FontId::proportional(13.), crate::theme::text());
    if let Some((true, Some(time))) = live {
        painter.text(rect.left_top() + egui::vec2(0., -3.), Align2::LEFT_BOTTOM, format!("● {time}"), FontId::monospace(10.5), crate::theme::success());
    }
}

/// The ribbon's tools that change the chart shown.
fn edit_tools(tools: &mut Tools, chart: &mut Chart, selection: &mut Option<Selection>, editable: bool, taken: &[String]) {
    if tools.offer(Tool::AddStep, editable) {
        let from = match *selection {
            Some(Selection::Step(step)) => Some(step),
            _ => chart.steps.last().map(|s| s.id),
        };
        let step = chart.add_step_avoiding(taken);
        if let Some(from) = from.filter(|&f| f != step) {
            chart.add_transition(from, step);
        }
        *selection = Some(Selection::Step(step));
    }
    let step = match *selection {
        Some(Selection::Step(step)) => Some(step),
        _ => None,
    };
    if tools.offer(Tool::AddTransition, editable && step.is_some()) {
        if let Some(step) = step {
            let target = chart.steps.iter().find(|s| s.initial).map(|s| s.id).unwrap_or(step);
            *selection = Some(Selection::Transition(chart.add_transition(step, target)));
        }
    }
    // A macro step has its actions in the steps inside it.
    let index = step.and_then(|step| chart.steps.iter().position(|s| s.id == step && s.body.is_none()));
    if tools.offer(Tool::AddAction, editable && index.is_some()) {
        if let Some(index) = index {
            chart.steps[index].actions.push(Action::default());
        }
    }
    for (tool, by) in [(Tool::MoveUp, -1), (Tool::MoveDown, 1)] {
        if tools.offer(tool, editable && selection.is_some()) {
            move_selected(chart, *selection, by);
        }
    }
    if tools.offer(Tool::AutoLayout, editable && chart.steps.iter().any(|s| s.offset.is_some())) {
        for step in &mut chart.steps {
            step.offset = None;
        }
    }
    if tools.offer(Tool::Delete, editable && selection.is_some()) {
        match selection.take() {
            Some(Selection::Step(step)) => chart.remove_step(step),
            Some(Selection::Transition(t)) => chart.transitions.retain(|x| x.id != t),
            None => {}
        }
    }
}

fn move_selected(chart: &mut Chart, selection: Option<Selection>, by: isize) {
    fn shift<T>(items: &mut [T], index: Option<usize>, by: isize) {
        if let Some(index) = index {
            let to = index as isize + by;
            if to >= 0 && (to as usize) < items.len() {
                items.swap(index, to as usize);
            }
        }
    }
    match selection {
        Some(Selection::Step(step)) => {
            let index = chart.steps.iter().position(|s| s.id == step);
            shift(&mut chart.steps, index, by);
        }
        Some(Selection::Transition(t)) => {
            // Its priority: it changes places with the next (or previous) transition from the
            // same step; one without such a sibling just moves in the list.
            let Some(index) = chart.transitions.iter().position(|x| x.id == t) else { return };
            let from = chart.transitions[index].from.clone();
            let sibling = |j: &usize| chart.transitions[*j].from.iter().any(|s| from.contains(s));
            let other = if by < 0 { (0..index).rev().find(sibling) } else { (index + 1..chart.transitions.len()).find(sibling) };
            match other {
                Some(other) => chart.transitions.swap(index, other),
                None => shift(&mut chart.transitions, Some(index), by),
            }
        }
        None => {}
    }
}

/// One line about an action, beside its step.
pub(crate) fn action_text(action: &Action) -> String {
    let time = if action.qualifier.timed() { format!(" T#{}ms", action.time_ms) } else { String::new() };
    let target = match &action.target {
        Target::Variable(variable) => variable.trim().to_string(),
        Target::Code(code) => {
            let first = code.lines().next().unwrap_or("").trim();
            let more = if code.trim().lines().count() > 1 { " …" } else { "" };
            format!("{{ {first}{more} }}")
        }
    };
    format!("{}{time}  {target}", action.qualifier.label())
}

fn canvas(ui: &mut egui::Ui, chart: &Chart, selection: &mut Option<Selection>, open: &mut Option<u32>, inside: bool) {
    let font = FontId::proportional(13.);
    let small = FontId::proportional(11.5);
    let text = crate::theme::text();
    let muted = crate::theme::muted();
    let wire = Stroke::new(1.5_f32, crate::theme::wire());
    // Height: each step, its actions beyond the first, and its outgoing transitions.
    let rows: f32 = chart
        .steps
        .iter()
        .map(|s| STEP.y + 26. + s.actions.len().saturating_sub(1) as f32 * 16. + chart.outgoing(s.id).count().max(1) as f32 * 46.)
        .sum();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().max(560.), rows + 40.), Sense::hover());
    let painter = ui.painter_at(rect);
    let x = rect.left() + LEFT + STEP.x / 2.;
    let mut y = rect.top() + 16.;
    for step in &chart.steps {
        let box_rect = Rect::from_center_size(Pos2::new(x, y + STEP.y / 2.), STEP);
        let selected = *selection == Some(Selection::Step(step.id));
        let response = ui.interact(box_rect, ui.scope_id().with(("sfc-step", step.id)), Sense::click());
        if response.clicked() {
            *selection = Some(Selection::Step(step.id));
        }
        if response.double_clicked() && step.body.is_some() {
            *open = Some(step.id);
        }
        paint_step(ui, &painter, box_rect, step, selected);
        procerion_ui::menu::context(&response, |ui| crate::watch_requests::menu(ui, &watched_names(step), None));
        response.on_hover_text(if step.comment.is_empty() { step.name.clone() } else { step.comment.clone() });
        // Actions to the right, joined to the step.
        for (k, action) in step.actions.iter().enumerate() {
            let ay = box_rect.center().y + k as f32 * 16.;
            let ax = box_rect.right() + 16.;
            painter.line_segment([Pos2::new(box_rect.right(), ay), Pos2::new(ax, ay)], Stroke::new(1_f32, muted));
            let label = action_text(action);
            let galley = painter.layout_no_wrap(label, small.clone(), text);
            let frame = Rect::from_min_size(Pos2::new(ax, ay - 8.), galley.size() + egui::vec2(10., 2.));
            painter.rect(frame, 2., crate::theme::panel(), Stroke::new(1_f32, muted), egui::StrokeKind::Inside);
            painter.galley(frame.min + egui::vec2(5., 1.), galley, text);
        }
        y += STEP.y + step.actions.len().saturating_sub(1) as f32 * 16.;
        // The transitions that leave the step.
        let outgoing: Vec<_> = chart.outgoing(step.id).collect();
        painter.line_segment([Pos2::new(x, y), Pos2::new(x, y + 16.)], wire);
        y += 16.;
        if outgoing.is_empty() {
            painter.text(Pos2::new(x + 10., y + 4.), Align2::LEFT_CENTER, crate::i18n::tr(stays(inside)), small.clone(), muted);
            y += 46.;
        }
        for (k, transition) in outgoing.iter().enumerate() {
            let bar = Rect::from_center_size(Pos2::new(x, y + 6.), BAR);
            let selected = *selection == Some(Selection::Transition(transition.id));
            let hit = Rect::from_min_max(Pos2::new(x - 30., y - 4.), Pos2::new(rect.right() - 8., y + 34.));
            let response = ui.interact(hit, ui.scope_id().with(("sfc-transition", step.id, transition.id)), Sense::click());
            procerion_ui::menu::context(&response, |ui| crate::watch_requests::menu(ui, &crate::watch_requests::names_in(&transition.condition), None));
            if response.clicked() {
                *selection = Some(Selection::Transition(transition.id));
            }
            if selected {
                painter.rect_filled(hit, 3., crate::theme::selection());
            }
            painter.rect_filled(bar, 0., if selected { crate::theme::accent() } else { text });
            // A selective divergence: the later transitions branch off to the side.
            if k > 0 {
                painter.text(Pos2::new(x - 26., y + 6.), Align2::RIGHT_CENTER, format!("{}.", k + 1), small.clone(), muted);
            }
            painter.text(Pos2::new(x + 30., y + 6.), Align2::LEFT_CENTER, transition.condition.trim(), font.clone(), text);
            let targets = transition.to.iter().map(|&t| chart.step_name(t)).collect::<Vec<_>>().join(" ‖ ");
            let mut target_text = format!("→ {targets}");
            if transition.from.len() > 1 {
                let others = transition.from.iter().filter(|&&s| s != step.id).map(|&s| chart.step_name(s)).collect::<Vec<_>>().join(" + ");
                target_text.push_str(&crate::i18n::format("   (together with {})", &[&others]));
            }
            painter.line_segment([Pos2::new(x, y + 8.), Pos2::new(x, y + 20.)], wire);
            painter.text(Pos2::new(x + 6., y + 24.), Align2::LEFT_CENTER, target_text, small.clone(), crate::theme::wire());
            y += 46.;
        }
        y += 10.;
    }
}

/// Rows of steps by their distance from the initial step (following transitions in priority
/// order); steps no transition reaches come last, a row each.
pub(crate) fn rows(chart: &Chart) -> Vec<Vec<u32>> {
    let mut rows: Vec<Vec<u32>> = Vec::new();
    let mut rank = std::collections::BTreeMap::new();
    let start = chart.steps.iter().find(|s| s.initial).or(chart.steps.first());
    let mut queue = std::collections::VecDeque::new();
    if let Some(start) = start {
        rank.insert(start.id, 0usize);
        rows.push(vec![start.id]);
        queue.push_back(start.id);
    }
    while let Some(step) = queue.pop_front() {
        for transition in chart.outgoing(step) {
            // A simultaneous convergence leads on below the last of its steps, once they all
            // have a row (Studio 0.999.210; before, its target sat under the first of them).
            let sources: Option<Vec<usize>> = transition.from.iter().filter(|&&id| chart.step(id).is_some()).map(|id| rank.get(id).copied()).collect();
            let Some(next) = sources.and_then(|ranks| ranks.into_iter().max()).map(|r| r + 1) else { continue };
            for &target in &transition.to {
                if chart.step(target).is_some() && !rank.contains_key(&target) {
                    rank.insert(target, next);
                    while rows.len() <= next {
                        rows.push(Vec::new());
                    }
                    rows[next].push(target);
                    queue.push_back(target);
                }
            }
        }
    }
    for step in &chart.steps {
        if let std::collections::btree_map::Entry::Vacant(entry) = rank.entry(step.id) {
            entry.insert(rows.len());
            rows.push(vec![step.id]);
        }
    }
    rows
}

const COLUMN: f32 = 280.;
/// How much lower each further transition from the same row goes.
const STAGGER: f32 = 24.;

/// Where the diagram puts each step, before a dragged step moves the whole diagram along: the
/// rows, each step's row, each row's height, the widest row, and the boxes
/// from the top left of the diagram. Shared by the editor and the Git comparison.
pub(crate) struct Placement {
    pub(crate) rows: Vec<Vec<u32>>,
    pub(crate) rank: std::collections::BTreeMap<u32, usize>,
    pub(crate) heights: Vec<f32>,
    pub(crate) widest: usize,
    pub(crate) boxes: std::collections::BTreeMap<u32, Rect>,
}

pub(crate) fn place(chart: &Chart) -> Placement {
    let rows = rows(chart);
    let rank: std::collections::BTreeMap<u32, usize> =
        rows.iter().enumerate().flat_map(|(r, row)| row.iter().map(move |&id| (id, r))).collect();
    let widest = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    // Transitions leaving each row: they take turns lower down, so their conditions do not
    // run into each other.
    let top_rank = |transition: &crate::sfc::Transition| transition.from.iter().filter_map(|id| rank.get(id)).max().copied().unwrap_or(0);
    let mut per_row = vec![0usize; rows.len()];
    for transition in &chart.transitions {
        if let Some(count) = per_row.get_mut(top_rank(transition)) {
            *count += 1;
        }
    }
    let heights: Vec<f32> = rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let actions = row.iter().filter_map(|&id| chart.step(id)).map(|s| s.actions.len().saturating_sub(1)).max().unwrap_or(0);
            STEP.y + actions as f32 * 16. + 110. + per_row[r].saturating_sub(1) as f32 * STAGGER
        })
        .collect();
    // Where each step is: its box, from the top left of the diagram; then moved where it was
    // dragged to.
    let mut boxes = std::collections::BTreeMap::new();
    let mut y = 24.;
    // Each step's column, in columns from the left (halves when centred).
    let mut columns: std::collections::BTreeMap<u32, f32> = std::collections::BTreeMap::new();
    for (r, row) in rows.iter().enumerate() {
        let offset = (widest - row.len()) as f32 / 2.;
        for (slot, &id) in row.iter().enumerate() {
            // A step alone in its row stays in the column of the step before it when it
            // simply follows it, and goes between the steps of a convergence: a branch keeps
            // its column below a parallel divergence (Studio 0.999.210).
            let incoming: Vec<&crate::sfc::Transition> =
                chart.transitions.iter().filter(|t| t.to.contains(&id) && t.from.iter().all(|s| rank.get(s).is_some_and(|&sr| sr < r))).collect();
            let follows = match incoming.as_slice() {
                [only] if row.len() == 1 && only.to.len() == 1 => {
                    let from: Vec<f32> = only.from.iter().filter_map(|s| columns.get(s).copied()).collect();
                    let plain = only.from.len() > 1 || only.from.first().is_some_and(|&s| chart.outgoing(s).count() == 1);
                    (plain && !from.is_empty()).then(|| from.iter().sum::<f32>() / from.len() as f32)
                }
                _ => None,
            };
            let column = follows.unwrap_or(offset + slot as f32);
            columns.insert(id, column);
            let x = 30. + column * COLUMN + STEP.x / 2.;
            let moved = chart.step(id).and_then(|s| s.offset).map_or(Vec2::ZERO, |[dx, dy]| egui::vec2(dx as f32, dy as f32));
            boxes.insert(id, Rect::from_center_size(Pos2::new(x, y + STEP.y / 2.), STEP).translate(moved));
        }
        y += heights[r];
    }
    Placement { rows, rank, heights, widest, boxes }
}

/// The step boxes moved so the diagram starts at (30, 24), and the size the diagram needs.
pub(crate) fn step_boxes(chart: &Chart) -> (std::collections::BTreeMap<u32, Rect>, Vec2) {
    let Placement { heights, widest, mut boxes, .. } = place(chart);
    let least = boxes.values().fold(Pos2::new(30., 24.), |least, r| Pos2::new(least.x.min(r.left()), least.y.min(r.top())));
    let shift = egui::vec2(30. - least.x, 24. - least.y);
    for r in boxes.values_mut() {
        *r = r.translate(shift);
    }
    let right = boxes.values().map(|r| r.right()).fold(0., f32::max);
    let bottom = boxes.values().map(|r| r.bottom()).fold(0., f32::max);
    let width = (widest as f32 * COLUMN + 60.).max(right + COLUMN);
    let height = (heights.iter().sum::<f32>() + 40.).max(bottom + 160.);
    (boxes, egui::vec2(width, height))
}

/// Where a transition goes: its bar, and the steps it leaves and reaches (Studio 0.999.285: the
/// editor and the Git comparison draw them alike).
pub(crate) struct Route {
    pub(crate) id: u32,
    pub(crate) sources: Vec<Rect>,
    pub(crate) targets: Vec<(u32, Rect)>,
    /// All targets lie lower down; otherwise the transition is a jump back.
    pub(crate) forward: bool,
    pub(crate) bar: Pos2,
    /// Its place among the transitions leaving the same step, when there are several.
    pub(crate) branch: Option<usize>,
}

/// The routes of the transitions, in the order they are drawn.
pub(crate) fn routes(chart: &Chart, rows: &[Vec<u32>], rank: &std::collections::BTreeMap<u32, usize>, boxes: &std::collections::BTreeMap<u32, Rect>) -> Vec<Route> {
    let top_rank = |transition: &crate::sfc::Transition| transition.from.iter().filter_map(|id| rank.get(id)).max().copied().unwrap_or(0);
    let mut placed = vec![0usize; rows.len()];
    let mut out = Vec::new();
    for transition in &chart.transitions {
        let sources: Vec<Rect> = transition.from.iter().filter_map(|id| boxes.get(id).copied()).collect();
        let targets: Vec<(u32, Rect)> = transition.to.iter().filter_map(|id| boxes.get(id).map(|r| (*id, *r))).collect();
        if sources.is_empty() || targets.is_empty() {
            continue;
        }
        let row = top_rank(transition);
        let forward = transition.to.iter().all(|id| rank.get(id).is_some_and(|&r| r > row));
        let turn = placed.get(row).copied().unwrap_or(0);
        if let Some(count) = placed.get_mut(row) {
            *count += 1;
        }
        // Under the lowest step of the row, so a step with more actions does not cover it.
        let row_bottom = rows.get(row).into_iter().flatten().filter_map(|id| boxes.get(id)).map(|r| r.bottom()).fold(f32::MIN, f32::max);
        let actions = rows.get(row).into_iter().flatten().filter_map(|&id| chart.step(id)).map(|s| s.actions.len().saturating_sub(1)).max().unwrap_or(0);
        let bottom = sources.iter().map(|r| r.bottom()).fold(f32::MIN, f32::max).max(row_bottom);
        let bar_y = bottom + 34. + actions as f32 * 16. + turn as f32 * STAGGER;
        let mean = |xs: &mut dyn Iterator<Item = f32>| {
            let all: Vec<f32> = xs.collect();
            all.iter().sum::<f32>() / all.len().max(1) as f32
        };
        let source_x = mean(&mut sources.iter().map(|r| r.center().x));
        // A selective branch: each branch under its target; a jump back: beside the step.
        let siblings: Vec<u32> = transition.from.first().map(|&s| chart.outgoing(s).map(|t| t.id).collect()).unwrap_or_default();
        let branch = siblings.iter().position(|&t| t == transition.id).unwrap_or(0);
        let bar_x = if forward && siblings.len() > 1 && transition.from.len() == 1 {
            mean(&mut targets.iter().map(|(_, r)| r.center().x))
        } else if !forward {
            // Beside the text of a later branch that goes straight down (Studio 0.999.384).
            let beside = siblings[branch.min(siblings.len())..]
                .iter()
                .skip(1)
                .filter_map(|id| chart.transitions.iter().find(|t| t.id == *id))
                .filter(|t| {
                    let below: Vec<f32> = t
                        .to
                        .iter()
                        .filter(|id| rank.get(id).is_some_and(|&r| r > row))
                        .filter_map(|id| boxes.get(id).map(|r| r.center().x))
                        .collect();
                    below.len() == t.to.len()
                        && (mean(&mut below.into_iter()) - source_x).abs() < 1.
                })
                .map(|t| 70. + 6.6 * t.condition.chars().count().min(60) as f32)
                .fold(0., f32::max);
            source_x + (branch as f32 * 110.).max(beside)
        } else {
            source_x
        };
        out.push(Route { id: transition.id, sources, targets, forward, bar: Pos2::new(bar_x, bar_y), branch: (siblings.len() > 1).then_some(branch) });
    }
    out
}

/// The routes of a chart whose steps stand in `boxes` (as `step_boxes` gives them, moved anywhere).
pub(crate) fn chart_routes(chart: &Chart, boxes: &std::collections::BTreeMap<u32, Rect>) -> Vec<Route> {
    let Placement { rows, rank, .. } = place(chart);
    routes(chart, &rows, &rank, boxes)
}

/// The lines of a transition without its bar: from the steps it leaves (a double line where
/// several meet, a simultaneous convergence), and on to the steps it reaches (a double line where
/// it splits, a simultaneous divergence) with arrows, or the names of the steps it jumps back to.
/// Shared by the editor, the Git comparison and the exported pages (Studio 0.999.374).
#[derive(Default)]
pub(crate) struct RouteLines {
    pub(crate) lines: Vec<[Pos2; 2]>,
    pub(crate) arrows: Vec<[Pos2; 3]>,
    /// Where the text of a jump back starts, and the text.
    pub(crate) jump: Option<(Pos2, String)>,
}

pub(crate) fn route_lines(chart: &Chart, route: &Route) -> RouteLines {
    let mut out = RouteLines::default();
    let mut line = |a: Pos2, b: Pos2| out.lines.push([a, b]);
    let (bar_x, bar_y) = (route.bar.x, route.bar.y);
    let source_x = route.sources.iter().map(|r| r.center().x).sum::<f32>() / route.sources.len().max(1) as f32;
    let join = bar_y - 16.;
    for source in &route.sources {
        line(source.center_bottom(), Pos2::new(source.center().x, join));
    }
    if route.sources.len() > 1 {
        let (left, right) = route.sources.iter().fold((f32::MAX, f32::MIN), |(l, r), s| (l.min(s.center().x), r.max(s.center().x)));
        line(Pos2::new(left, join), Pos2::new(right, join));
        line(Pos2::new(left, join + 3.), Pos2::new(right, join + 3.));
        line(Pos2::new(bar_x, join + 3.), Pos2::new(bar_x, bar_y));
    } else {
        line(Pos2::new(source_x, join), Pos2::new(bar_x, join));
        line(Pos2::new(bar_x, join), Pos2::new(bar_x, bar_y));
    }
    let split = bar_y + 16.;
    if route.forward {
        line(Pos2::new(bar_x, bar_y), Pos2::new(bar_x, split));
        if route.targets.len() > 1 {
            let (left, right) = route.targets.iter().fold((bar_x, bar_x), |(l, r), (_, t)| (l.min(t.center().x), r.max(t.center().x)));
            line(Pos2::new(left, split), Pos2::new(right, split));
            line(Pos2::new(left, split + 3.), Pos2::new(right, split + 3.));
            for (_, target) in &route.targets {
                line(Pos2::new(target.center().x, split + 3.), target.center_top());
            }
        } else if let Some((_, target)) = route.targets.first() {
            let lane = target.top() - 14.;
            line(Pos2::new(bar_x, split), Pos2::new(bar_x, lane));
            line(Pos2::new(bar_x, lane), Pos2::new(target.center().x, lane));
            line(Pos2::new(target.center().x, lane), target.center_top());
        }
        for (_, target) in &route.targets {
            let tip = target.center_top();
            out.arrows.push([tip, tip + egui::vec2(-4., -7.), tip + egui::vec2(4., -7.)]);
        }
    } else {
        let tip = Pos2::new(bar_x, split + 6.);
        line(Pos2::new(bar_x, bar_y), tip);
        out.arrows.push([tip + egui::vec2(0., 6.), tip + egui::vec2(-5., -2.), tip + egui::vec2(5., -2.)]);
        let names = route.targets.iter().map(|(id, _)| chart.step_name(*id)).collect::<Vec<_>>().join(" ‖ ");
        out.jump = Some((tip + egui::vec2(8., 4.), format!("→ {names}")));
    }
    out
}

pub(crate) fn paint_route(painter: &egui::Painter, chart: &Chart, route: &Route, wire: Stroke, font: &FontId) {
    let RouteLines { lines, arrows, jump } = route_lines(chart, route);
    for line in lines {
        painter.line_segment(line, wire);
    }
    for arrow in arrows {
        painter.add(egui::Shape::convex_polygon(arrow.to_vec(), wire.color, Stroke::NONE));
    }
    if let Some((at, text)) = jump {
        painter.text(at, Align2::LEFT_CENTER, text, font.clone(), wire.color);
    }
}

/// The actions to the right of a step, each shortened with "…" to the room the column leaves
/// before the next step; the area they take.
pub(crate) fn paint_actions(painter: &egui::Painter, step: &crate::sfc::Step, box_rect: Rect, frame_color: egui::Color32, text: egui::Color32, font: &FontId) -> Rect {
    let room = COLUMN - STEP.x - 28.;
    let mut area = box_rect;
    for (k, action) in step.actions.iter().enumerate() {
        let ay = box_rect.center().y + k as f32 * 16.;
        let ax = box_rect.right() + 10.;
        painter.line_segment([Pos2::new(box_rect.right(), ay), Pos2::new(ax, ay)], Stroke::new(1_f32, frame_color));
        let mut label = action_text(action);
        let mut galley = painter.layout_no_wrap(label.clone(), font.clone(), text);
        while galley.size().x > room - 10. && label.chars().count() > 4 {
            label = label.chars().take(label.chars().count() - 2).collect::<String>();
            galley = painter.layout_no_wrap(format!("{label}…"), font.clone(), text);
        }
        let frame = Rect::from_min_size(Pos2::new(ax, ay - 8.), galley.size() + egui::vec2(10., 2.));
        painter.rect(frame, 2., crate::theme::panel(), Stroke::new(1_f32, frame_color), egui::StrokeKind::Inside);
        painter.galley(frame.min + egui::vec2(5., 1.), galley, text);
        area = area.union(frame);
    }
    area
}

fn diagram(ui: &mut egui::Ui, chart: &Chart, selection: &mut Option<Selection>, open: &mut Option<u32>, edit: &mut Option<Edit>, inside: bool) {
    let Placement { rows, rank, heights, widest, mut boxes } = place(chart);
    // A step dragged left of or above the diagram moves everything along.
    let least = boxes.values().fold(Pos2::new(30., 24.), |least, r| Pos2::new(least.x.min(r.left()), least.y.min(r.top())));
    let shift = egui::vec2(30. - least.x, 24. - least.y);
    let right = boxes.values().map(|r| r.right()).fold(0., f32::max) + shift.x;
    let bottom = boxes.values().map(|r| r.bottom()).fold(0., f32::max) + shift.y;
    let width = (widest as f32 * COLUMN + 60.).max(right + COLUMN).max(ui.available_width());
    let height = (heights.iter().sum::<f32>() + 40.).max(bottom + 160.);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    for r in boxes.values_mut() {
        *r = r.translate(rect.min.to_vec2() + shift);
    }
    let wire = Stroke::new(1.5_f32, crate::theme::wire());
    let text = crate::theme::text();
    let muted = crate::theme::muted();
    let small = FontId::proportional(11.5);
    let font = FontId::proportional(13.);
    // Transitions first, under the steps.
    for route in routes(chart, &rows, &rank, &boxes) {
        let Some(transition) = chart.transitions.iter().find(|t| t.id == route.id) else { continue };
        paint_route(&painter, chart, &route, wire, &small);
        let (bar_x, bar_y) = (route.bar.x, route.bar.y);
        // The bar and its condition; clicking selects it.
        let selected = *selection == Some(Selection::Transition(transition.id));
        let condition = transition.condition.trim();
        let galley = painter.layout_no_wrap(condition.to_string(), font.clone(), text);
        let hit = Rect::from_min_max(Pos2::new(bar_x - 24., bar_y - 9.), Pos2::new(bar_x + 30. + galley.size().x, bar_y + 9.));
        let bar = ui.interact(hit, ui.scope_id().with(("sfc-bar", transition.id)), Sense::click());
        procerion_ui::menu::context(&bar, |ui| crate::watch_requests::menu(ui, &crate::watch_requests::names_in(condition), None));
        if bar.clicked() {
            *selection = Some(Selection::Transition(transition.id));
        }
        if selected {
            painter.rect_filled(hit, 3., crate::theme::selection());
        }
        painter.rect_filled(Rect::from_center_size(Pos2::new(bar_x, bar_y), BAR), 0., if selected { crate::theme::accent() } else { text });
        painter.galley(Pos2::new(bar_x + 26., bar_y - galley.size().y / 2.), galley, text);
        if let Some(branch) = route.branch {
            painter.text(Pos2::new(bar_x - 24., bar_y), Align2::RIGHT_CENTER, format!("{}.", branch + 1), small.clone(), muted);
        }
    }
    // The steps and their actions.
    for step in &chart.steps {
        let Some(&box_rect) = boxes.get(&step.id) else { continue };
        let selected = *selection == Some(Selection::Step(step.id));
        let response = ui.interact(box_rect, ui.scope_id().with(("sfc-diagram-step", step.id)), Sense::click_and_drag());
        if response.clicked() {
            *selection = Some(Selection::Step(step.id));
        }
        if response.double_clicked() && step.body.is_some() {
            *open = Some(step.id);
        }
        // Dragging the step moves it, on a grid.
        let drag_id = ui.scope_id().with("sfc-drag");
        if response.drag_started() {
            *selection = Some(Selection::Step(step.id));
            ui.ctx().data_mut(|d| d.insert_temp::<Drag>(drag_id, (step.id, step.offset.unwrap_or([0, 0]), Vec2::ZERO)));
        }
        if response.dragged() {
            if let Some((id, base, gone)) = ui.ctx().data_mut(|d| d.get_temp::<Drag>(drag_id)).filter(|drag| drag.0 == step.id) {
                let gone = gone + response.drag_delta();
                ui.ctx().data_mut(|d| d.insert_temp::<Drag>(drag_id, (id, base, gone)));
                let snap = |v: f32| ((v / GRID).round() * GRID) as i32;
                *edit = Some(Edit::Move(id, [base[0] + snap(gone.x), base[1] + snap(gone.y)]));
            }
        }
        if response.drag_stopped() {
            ui.ctx().data_mut(|d| d.remove::<Drag>(drag_id));
        }
        paint_step(ui, &painter, box_rect, step, selected);
        // The handle at the bottom right: drag it to another step for a transition there.
        let handle = Rect::from_center_size(box_rect.right_bottom() + egui::vec2(-10., 0.), egui::vec2(14., 14.));
        let connect_id = ui.scope_id().with("sfc-connect");
        let grip = ui.interact(handle, ui.scope_id().with(("sfc-handle", step.id)), Sense::drag());
        if grip.drag_started() {
            ui.ctx().data_mut(|d| d.insert_temp::<u32>(connect_id, step.id));
        }
        let connecting = ui.ctx().data_mut(|d| d.get_temp::<u32>(connect_id)) == Some(step.id);
        let pointer = ui.ctx().input(|i| i.pointer.latest_pos());
        if grip.hovered() || connecting || selected {
            painter.circle(handle.center(), 4., crate::theme::accent(), Stroke::new(1_f32, crate::theme::panel()));
        }
        if connecting {
            if let Some(pointer) = pointer {
                painter.line_segment([handle.center(), pointer], Stroke::new(1.5_f32, crate::theme::accent()));
            }
        }
        if grip.drag_stopped() {
            ui.ctx().data_mut(|d| d.remove::<u32>(connect_id));
            if let Some((&target, _)) = pointer.and_then(|p| boxes.iter().find(|(_, r)| r.contains(p))) {
                *edit = Some(Edit::Connect(step.id, target));
            }
        }
        grip.on_hover_text(crate::i18n::tr("Drag to a step to add a transition to it"));
        procerion_ui::menu::context(&response, |ui| crate::watch_requests::menu(ui, &watched_names(step), None));
        response.on_hover_text(if step.comment.is_empty() { step.name.clone() } else { step.comment.clone() });
        paint_actions(&painter, step, box_rect, muted, text, &small);
        if chart.outgoing(step.id).next().is_none() {
            // Below the step's actions, which it would run into.
            let below = (box_rect.bottom() + 14.).max(box_rect.center().y + step.actions.len().saturating_sub(1) as f32 * 16. + 18.);
            painter.text(Pos2::new(box_rect.left(), below), Align2::LEFT_CENTER, crate::i18n::tr(stays(inside)), small.clone(), muted);
        }
    }
}

/// What the properties panel needs to know about where it is.
struct Context<'a> {
    editable: bool,
    /// The names of all steps of the whole chart.
    taken: &'a [String],
    /// Inside a macro step.
    inside: bool,
}

fn properties(ui: &mut egui::Ui, chart: &mut Chart, selection: &mut Option<Selection>, declarations: &str, cx: &Context, open: &mut Option<u32>) {
    if let Some(Selection::Step(id)) = *selection {
        if chart.step(id).is_some_and(|s| s.body.is_some()) {
            if ui.button(crate::i18n::tr("Open macro step")).on_hover_text(crate::i18n::tr("Shows the steps inside it; double-clicking the step does too")).clicked() {
                *open = Some(id);
            }
            ui.add_space(4.);
        }
    }
    ui.add_enabled_ui(cx.editable, |ui| edit_properties(ui, chart, selection, declarations, cx));
    if selection.is_some() {
        ui.add_space(8.);
        crate::theme::note(ui, crate::i18n::tr("Conditions and code may use Step.X (active) and Step.T (time active)."));
    }
}

/// The «?» in the toolbar that shows and hides [`help_text`].
fn help_button(ui: &mut egui::Ui, open: &mut bool) {
    let label = crate::i18n::tr("How the chart works");
    let color = if *open { crate::theme::accent() } else { crate::theme::muted() };
    let button = ui.add(egui::Button::new(egui::RichText::new("?").strong().color(color)).corner_radius(10.).min_size(egui::vec2(20., 20.)));
    button.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if button.on_hover_text(label).clicked() {
        *open = !*open;
    }
}

fn help_text(ui: &mut egui::Ui) {
    egui::Frame::new().fill(crate::theme::toolbar()).corner_radius(4).inner_margin(8.).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for text in [
            crate::i18n::tr("Steps run in a column; under each step are the transitions that leave it, in priority order. A transition to several steps (‖) starts them together; one from several steps waits for all of them."),
            crate::i18n::tr("Keys: ↓ and ↑ follow the chart, ← and → go to the neighbour or the next branch, Alt+↑ and Alt+↓ move the selection, Delete removes it, Insert adds a step, Enter opens a macro step and Esc leaves it."),
            crate::i18n::tr("Conditions and code may use Step.X (active) and Step.T (time active)."),
        ] {
            ui.label(egui::RichText::new(text).color(crate::theme::muted()));
        }
    });
}

fn edit_properties(ui: &mut egui::Ui, chart: &mut Chart, selection: &mut Option<Selection>, declarations: &str, cx: &Context) {
    let booleans: Vec<String> = crate::bindings::variables(declarations)
        .unwrap_or_default()
        .into_iter()
        .filter(|(_, kind)| kind.eq_ignore_ascii_case("BOOL"))
        .map(|(name, _)| name)
        .collect();
    match *selection {
        None => {
            ui.label(egui::RichText::new(crate::i18n::tr("Select a step or a transition.")).color(crate::theme::muted()));
            if !cx.inside {
                ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Reset"));
                ui.add(crate::theme::field(&mut chart.reset).hint_text(crate::theme::hint(crate::i18n::tr("BOOL expression, e.g. Abort"))).desired_width(f32::INFINITY))
                    .on_hover_text(crate::i18n::tr("While it is TRUE the chart goes back to the initial step: the other steps are left and no transition fires (as SFCInit in CODESYS)."));
                });
            }
        }
        Some(Selection::Step(id)) => {
            let Some(index) = chart.steps.iter().position(|s| s.id == id) else { return };
            ui.label(egui::RichText::new(crate::i18n::tr("Step")).strong());
            egui::Grid::new("sfc-step-grid").num_columns(2).spacing([12., 8.]).show(ui, |ui| {
                ui.label(crate::i18n::tr("Name"));
                ui.add(crate::theme::field(&mut chart.steps[index].name));
                ui.end_row();
                ui.label(crate::i18n::tr(if cx.inside { "Entry step (initial)" } else { "Initial step" }));
                let mut initial = chart.steps[index].initial;
                if ui.checkbox(&mut initial, "").changed() && initial {
                    for step in &mut chart.steps {
                        step.initial = step.id == id;
                    }
                }
                ui.end_row();
                ui.label(crate::i18n::tr("Comment"));
                ui.add(crate::theme::field(&mut chart.steps[index].comment));
                ui.end_row();
                ui.label(crate::i18n::tr("Macro step"));
                let step = &mut chart.steps[index];
                let mut macro_step = step.body.is_some();
                let allowed = macro_step || (step.actions.is_empty() && !step.initial);
                let hint = if !allowed && step.initial {
                    "The initial step cannot be a macro step"
                } else if !allowed {
                    "Remove the actions first: a macro step has none of its own"
                } else if macro_step {
                    "Turning it off removes the steps inside it"
                } else {
                    "The step gets steps of its own inside it: entered at its initial step, left from its final step"
                };
                if ui.add_enabled(allowed, egui::Checkbox::new(&mut macro_step, "")).on_hover_text(crate::i18n::tr(hint)).changed() {
                    step.body = macro_step.then(|| Chart::macro_body(&step.name, cx.taken));
                }
                ui.end_row();
            });
            if chart.steps[index].body.is_some() {
                ui.add_space(8.);
                ui.label(egui::RichText::new(crate::i18n::tr("A macro step has no actions of its own. The transitions after it wait for its final step, the step inside it without transitions out.")).small().color(crate::theme::muted()));
                return;
            }
            ui.add_space(8.);
            ui.label(egui::RichText::new(crate::i18n::tr("Actions")).strong());
            let mut remove = None;
            for (k, action) in chart.steps[index].actions.iter_mut().enumerate() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        egui::ComboBox::from_id_salt(("sfc-qualifier", id, k))
                            .selected_text(action.qualifier.label())
                            .width(48.)
                            .show_ui(ui, |ui| {
                                for qualifier in Qualifier::ALL {
                                    ui.selectable_value(&mut action.qualifier, qualifier, qualifier.label())
                                        .on_hover_text(crate::i18n::tr(qualifier.hint()));
                                }
                            });
                        let code = matches!(action.target, Target::Code(_));
                        egui::ComboBox::from_id_salt(("sfc-target", id, k))
                            .selected_text(crate::i18n::tr(if code { "ST code" } else { "BOOL variable" }))
                            .width(110.)
                            .show_ui(ui, |ui| {
                                if ui.selectable_label(!code, crate::i18n::tr("BOOL variable")).clicked() && code {
                                    action.target = Target::Variable(String::new());
                                }
                                if ui.selectable_label(code, crate::i18n::tr("ST code")).clicked() && !code {
                                    action.target = Target::Code(String::new());
                                }
                            });
                        if action.qualifier.timed() {
                            ui.add(egui::DragValue::new(&mut action.time_ms).range(0..=86_400_000).suffix(" ms"));
                        }
                        if crate::icons::tool(ui, true, "delete", "Remove the action").clicked() {
                            remove = Some(k);
                        }
                    });
                    match &mut action.target {
                        Target::Variable(variable) => {
                            ui.horizontal(|ui| {
                                ui.add(crate::theme::field(variable).hint_text(crate::theme::hint("Lamp")).desired_width(192.));
                                egui::ComboBox::from_id_salt(("sfc-variable", id, k))
                                    .selected_text(crate::i18n::tr("BOOL variables"))
                                    .width(110.)
                                    .show_ui(ui, |ui| {
                                        for name in &booleans {
                                            if ui.selectable_label(variable.eq_ignore_ascii_case(name), name).clicked() {
                                                *variable = name.clone();
                                            }
                                        }
                                    });
                            });
                        }
                        Target::Code(code) => {
                            ui.add(egui::TextEdit::multiline(code).code_editor().desired_rows(3).desired_width(f32::INFINITY).hint_text(crate::theme::hint("Count := Count + 1;")));
                        }
                    }
                    ui.label(egui::RichText::new(crate::i18n::tr(action.qualifier.hint())).small().color(crate::theme::muted()));
                });
            }
            if let Some(k) = remove {
                chart.steps[index].actions.remove(k);
            }
            if ui.button(crate::i18n::tr("+ Action")).clicked() {
                chart.steps[index].actions.push(Action::default());
            }
        }
        Some(Selection::Transition(id)) => {
            let steps: Vec<(u32, String)> = chart.steps.iter().map(|s| (s.id, s.name.clone())).collect();
            let Some(index) = chart.transitions.iter().position(|t| t.id == id) else { return };
            let priority = {
                let from = &chart.transitions[index].from;
                chart.transitions[..index].iter().filter(|t| t.from.iter().any(|s| from.contains(s))).count() + 1
            };
            ui.label(egui::RichText::new(crate::i18n::tr("Transition")).strong());
            ui.label(egui::RichText::new(crate::i18n::format("Priority {} among the transitions from the same step", &[&priority.to_string()])).small().color(crate::theme::muted()));
            ui.add_space(4.);
            ui.label(crate::i18n::tr("Condition (ST, BOOL)"));
            ui.add(
                egui::TextEdit::multiline(&mut chart.transitions[index].condition)
                    .code_editor()
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text(crate::theme::hint("Start AND Fill.T >= T#5s")),
            );
            ui.add_space(6.);
            let lists = |ui: &mut egui::Ui, title: &str, ids: &mut Vec<u32>| {
                ui.label(crate::i18n::tr(title));
                ui.horizontal_wrapped(|ui| {
                    for (step, name) in &steps {
                        let mut on = ids.contains(step);
                        if ui.toggle_value(&mut on, name).changed() {
                            if on {
                                ids.push(*step);
                            } else if ids.len() > 1 {
                                ids.retain(|s| s != step);
                            }
                        }
                    }
                });
            };
            let transition = &mut chart.transitions[index];
            lists(ui, "From (all must be active)", &mut transition.from);
            ui.add_space(4.);
            lists(ui, "To (all become active)", &mut transition.to);
            ui.add_space(6.);
            ui.label(crate::i18n::tr("Comment"));
            ui.add(crate::theme::field(&mut transition.comment));
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(chart: &mut Chart, select: Option<Selection>) -> String {
        rendered_with(chart, select, View::Diagram, |_| {})
    }

    fn rendered_with(chart: &mut Chart, select: Option<Selection>, view: View, prepare: impl Fn(&egui::Context)) -> String {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("sfc-test");
        ctx.data_mut(|d| d.insert_temp(id.with(("sfc-selection", Vec::<u32>::new())), select));
        ctx.data_mut(|d| d.insert_temp(id.with("sfc-view"), view));
        prepare(&ctx);
        let mut text = String::new();
        fn extract(shape: &egui::Shape, text: &mut String) {
            match shape {
                egui::Shape::Text(t) => {
                    text.push_str(&t.galley.job.text);
                    text.push('\n');
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| extract(s, text)),
                _ => {}
            }
        }
        for _ in 0..2 {
            let output = procerion_ui::preview::run(&ctx, 
                egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400., 900.))), ..Default::default() },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| show(ui, chart, "VAR\n    Lamp : BOOL;\nEND_VAR", true, id));
                },
            );
            text.clear();
            for shape in output.shapes {
                extract(&shape.shape, &mut text);
            }
        }
        text
    }

    #[test]
    fn a_jump_back_stands_beside_the_text_of_the_branch_below() {
        let step = |name: &str, initial: bool| serde_json::json!({ "name": name, "initial": initial, "actions": [] });
        let read = crate::diagram_json::sfc_from(
            &serde_json::json!({
                "steps": [step("Wait", true), step("Begin", false), step("Run", false)],
                "transitions": [
                    { "from": "Wait", "to": "Begin", "condition": "Start" },
                    { "from": "Begin", "to": "Wait", "condition": "Trip" },
                    { "from": "Begin", "to": "Run", "condition": "Begin.T >= T#3s" },
                ],
            }),
            &Chart::default(),
        );
        let chart = read.unwrap();
        let (boxes, _) = step_boxes(&chart);
        let bars: Vec<Pos2> = chart_routes(&chart, &boxes).iter().map(|r| r.bar).collect();
        assert_eq!(bars[2].x, bars[0].x);
        // Clear of the condition, which begins 26 px from the line.
        assert!(bars[1].x - bars[2].x > 26. + 6.5 * "Begin.T >= T#3s".len() as f32 + 40.);
    }

    #[test]
    fn the_editor_shows_steps_transitions_jumps_and_properties() {
        let mut chart = Chart::default();
        chart.steps[1].actions.push(Action { qualifier: Qualifier::N, target: Target::Variable("Lamp".into()), time_ms: 0 });
        let text = rendered(&mut chart, None);
        // The diagram: Init → Run is drawn as a line, Run → Init as a jump.
        for expected in ["Init", "Run", "Init.T >= T#1s", "Run.T >= T#1s", "→ Init", "N  Lamp"] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
        assert!(!text.contains("→ Run"), "a forward transition is a line, not a jump:\n{text}");
        let text = rendered_with(&mut chart, None, View::Column, |_| {});
        for expected in ["→ Run", "→ Init"] {
            assert!(text.contains(expected), "missing {expected:?} in the column:\n{text}");
        }
        let text = rendered(&mut chart, Some(Selection::Step(2)));
        assert!(text.contains(crate::i18n::tr("Actions")), "{text}");
        let text = rendered(&mut chart, Some(Selection::Transition(1)));
        assert!(text.contains(crate::i18n::tr("From (all must be active)")), "{text}");
        // A chart with problems lists them.
        chart.steps[0].initial = false;
        let text = rendered(&mut chart, None);
        assert!(text.contains("initial"), "{text}");
    }

    /// Runs the editor one frame with `events`; where each text was drawn (its centre).
    fn frame(ctx: &egui::Context, chart: &mut Chart, events: Vec<egui::Event>) -> Vec<(String, Pos2)> {
        fn collect(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                egui::Shape::Text(t) => out.push((t.galley.job.text.clone(), t.pos + t.galley.size() / 2.)),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
                _ => {}
            }
        }
        let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1400., 900.))), events, ..Default::default() };
        let output = procerion_ui::preview::run(ctx, input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, chart, "VAR\n    Lamp : BOOL;\nEND_VAR", true, egui::Id::unique("sfc-test")));
        });
        let mut texts = Vec::new();
        output.shapes.iter().for_each(|s| collect(&s.shape, &mut texts));
        texts
    }

    fn at(texts: &[(String, Pos2)], text: &str) -> Pos2 {
        texts.iter().find(|(t, _)| t == text).unwrap_or_else(|| panic!("{text} is not drawn")).1
    }

    /// Presses at `from`, moves to `to` in steps and lets go there.
    fn drag(ctx: &egui::Context, chart: &mut Chart, from: Pos2, to: Pos2) {
        let button = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
        frame(ctx, chart, vec![egui::Event::PointerMoved(from)]);
        frame(ctx, chart, vec![button(from, true)]);
        for k in 1..=6 {
            frame(ctx, chart, vec![egui::Event::PointerMoved(from + (to - from) * k as f32 / 6.)]);
        }
        frame(ctx, chart, vec![button(to, false)]);
        frame(ctx, chart, vec![]);
    }

    #[test]
    fn steps_are_dragged_on_a_grid_and_a_handle_drags_out_a_transition() {
        let ctx = egui::Context::default();
        let mut chart = Chart::default();
        let texts = frame(&ctx, &mut chart, vec![]);
        let texts = if texts.is_empty() { frame(&ctx, &mut chart, vec![]) } else { texts };
        let run = at(&texts, "Run");
        // Run, dragged 63 px right and 38 down, lands on the 10 px grid.
        drag(&ctx, &mut chart, run, run + egui::vec2(63., 38.));
        assert_eq!(chart.steps[1].offset, Some([60, 40]), "{:?}", chart.steps[1]);
        let texts = frame(&ctx, &mut chart, vec![]);
        let moved = at(&texts, "Run");
        assert!((moved - run - egui::vec2(60., 40.)).length() < 1., "drawn where it was dragged: {run:?} → {moved:?}");
        // From Run's handle (bottom right) to Run itself: a transition from the step to itself.
        let before = chart.transitions.len();
        let handle = moved + egui::vec2(STEP.x / 2. - 10., STEP.y / 2.);
        drag(&ctx, &mut chart, handle, moved);
        assert_eq!(chart.transitions.len(), before + 1, "{:?}", chart.transitions);
        let added = chart.transitions.last().unwrap();
        assert_eq!((added.from.as_slice(), added.to.as_slice()), ([2].as_slice(), [2].as_slice()));
        assert_eq!(chart.steps[1].offset, Some([60, 40]), "dragging the handle does not move the step");
        // Dragged back to where the layout puts it, it has no offset.
        let texts = frame(&ctx, &mut chart, vec![]);
        drag(&ctx, &mut chart, at(&texts, "Run"), at(&texts, "Run") - egui::vec2(60., 40.));
        assert_eq!(chart.steps[1].offset, None);
    }

    fn key(key: egui::Key, modifiers: egui::Modifiers) -> Vec<egui::Event> {
        vec![egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]
    }

    fn selected(ctx: &egui::Context, path: Vec<u32>) -> Option<Selection> {
        ctx.data_mut(|d| d.get_temp::<Option<Selection>>(egui::Id::unique("sfc-test").with(("sfc-selection", path)))).flatten()
    }

    #[test]
    fn the_keys_follow_the_chart_and_edit_it() {
        use egui::{Key, Modifiers};
        let ctx = egui::Context::default();
        let mut chart = crate::sfc::tests::with_macro();
        frame(&ctx, &mut chart, vec![]);
        // ↓ from nothing: the initial step; then its transition, then the macro step.
        let press = |chart: &mut Chart, k: Key, m: Modifiers| {
            frame(&ctx, chart, key(k, m));
        };
        press(&mut chart, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Step(1)));
        press(&mut chart, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Transition(1)));
        press(&mut chart, Key::ArrowDown, Modifiers::NONE);
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Step(2)));
        press(&mut chart, Key::ArrowUp, Modifiers::NONE);
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Transition(1)));
        press(&mut chart, Key::ArrowDown, Modifiers::NONE);
        // Enter opens the macro step, Esc leaves it with the macro step selected.
        press(&mut chart, Key::Enter, Modifiers::NONE);
        let texts = frame(&ctx, &mut chart, vec![]);
        assert!(texts.iter().any(|(t, _)| t == "Heat"), "inside the macro step");
        press(&mut chart, Key::Escape, Modifiers::NONE);
        let texts = frame(&ctx, &mut chart, vec![]);
        assert!(!texts.iter().any(|(t, _)| t == "Heat"), "back out");
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Step(2)));
        // Insert adds a step after the selected one; Delete removes it again.
        press(&mut chart, Key::Insert, Modifiers::NONE);
        assert_eq!(chart.steps.len(), 3);
        let added = chart.steps[2].id;
        assert!(chart.transitions.iter().any(|t| t.from == [2] && t.to == [added]));
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Step(added)));
        assert!(!chart.all_names()[..].iter().filter(|n| n.eq_ignore_ascii_case(&chart.steps[2].name)).nth(1).is_some(), "a name no step inside has");
        press(&mut chart, Key::Delete, Modifiers::NONE);
        assert_eq!(chart.steps.len(), 2);
        assert_eq!(selected(&ctx, vec![]), None);
        // Alt+↓ on a transition lowers its priority among those from the same step.
        chart.transitions.push(crate::sfc::Transition { id: 9, from: vec![1], to: vec![1], condition: "Reset".into(), comment: String::new() });
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique("sfc-test").with(("sfc-selection", Vec::<u32>::new())), Some(Selection::Transition(1))));
        press(&mut chart, Key::ArrowRight, Modifiers::NONE);
        assert_eq!(selected(&ctx, vec![]), Some(Selection::Transition(9)), "→ goes to the next branch");
        press(&mut chart, Key::ArrowLeft, Modifiers::NONE);
        press(&mut chart, Key::ArrowDown, Modifiers::ALT);
        let order: Vec<u32> = chart.outgoing(1).map(|t| t.id).collect();
        assert_eq!(order, [9, 1]);
    }

    #[test]
    fn a_macro_step_opens_to_the_steps_inside_it() {
        let mut chart = crate::sfc::tests::with_macro();
        let text = rendered(&mut chart, Some(Selection::Step(2)));
        assert!(text.contains(crate::i18n::tr("Open macro step")), "{text}");
        assert!(text.contains("Work") && !text.contains("Heat"), "the top shows the macro step, not its inside:\n{text}");
        let text = rendered_with(&mut chart, None, View::Diagram, |ctx| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("sfc-test").with("sfc-path"), vec![2_u32]));
        });
        for expected in [crate::i18n::tr("Chart"), "Work", "Fill", "Heat", "Done", "Heat.T >= T#10ms"] {
            assert!(text.contains(expected), "missing {expected:?} inside the macro step:\n{text}");
        }
        // A path to a macro step that is gone falls back to the chart.
        let text = rendered_with(&mut chart, None, View::Diagram, |ctx| {
            ctx.data_mut(|d| d.insert_temp(egui::Id::unique("sfc-test").with("sfc-path"), vec![9_u32]));
        });
        assert!(text.contains("Init") && !text.contains("Heat"), "{text}");
    }

    #[test]
    fn branches_go_side_by_side_in_rows_from_the_initial_step() {
        let mut chart = Chart::default();
        chart.steps.clear();
        chart.transitions.clear();
        for (id, name) in [(1, "Init"), (2, "Fill"), (3, "Mix"), (4, "Fault"), (5, "Done")] {
            chart.steps.push(crate::sfc::Step { id, name: name.into(), initial: id == 1, actions: Vec::new(), comment: String::new(), body: None, offset: None });
        }
        let t = |id, from: Vec<u32>, to: Vec<u32>| crate::sfc::Transition { id, from, to, condition: "TRUE".into(), comment: String::new() };
        chart.transitions = vec![t(1, vec![1], vec![2, 3]), t(2, vec![2], vec![4]), t(3, vec![2, 3], vec![5]), t(4, vec![5], vec![1])];
        assert_eq!(rows(&chart), vec![vec![1], vec![2, 3], vec![4, 5]]);
        let text = rendered(&mut chart, None);
        assert!(text.contains("→ Init"), "the way back is a jump:\n{text}");
    }

    /// A convergence leads on below the last of its steps, not below the first: a long branch
    /// beside a short one meets it at the bottom.
    #[test]
    fn a_convergence_goes_below_the_longest_branch() {
        let mut chart = Chart::default();
        chart.steps.clear();
        chart.transitions.clear();
        for (id, name) in [(1, "Ready"), (2, "Fill"), (3, "Heat"), (4, "Empty"), (5, "Watch"), (6, "Done")] {
            chart.steps.push(crate::sfc::Step { id, name: name.into(), initial: id == 1, actions: Vec::new(), comment: String::new(), body: None, offset: None });
        }
        let t = |id, from: Vec<u32>, to: Vec<u32>| crate::sfc::Transition { id, from, to, condition: "TRUE".into(), comment: String::new() };
        chart.transitions = vec![t(1, vec![1], vec![2, 5]), t(2, vec![2], vec![3]), t(3, vec![3], vec![4]), t(4, vec![4, 5], vec![6]), t(5, vec![6], vec![1])];
        assert_eq!(rows(&chart), vec![vec![1], vec![2, 5], vec![3], vec![4], vec![6]]);
    }

    #[test]
    fn undo_and_redo_follow_bursts_of_edits() {
        let mut history = History::default();
        let mut chart = Chart::default();
        let start = std::time::Instant::now();
        let before = chart.clone();
        chart.steps[0].name = "I".into();
        history.remember(before, &chart, start);
        // Typing on within a second is the same burst.
        let before = chart.clone();
        chart.steps[0].name = "Idle".into();
        history.remember(before, &chart, start + std::time::Duration::from_millis(300));
        let before = chart.clone();
        chart.add_step();
        history.remember(before, &chart, start + std::time::Duration::from_secs(3));
        assert_eq!(history.undo.len(), 2);
        assert!(history.undo(&mut chart));
        assert_eq!((chart.steps.len(), chart.steps[0].name.as_str()), (2, "Idle"));
        assert!(history.undo(&mut chart));
        assert_eq!(chart.steps[0].name, "Init");
        assert!(!history.undo(&mut chart));
        assert!(history.redo(&mut chart));
        assert_eq!(chart.steps[0].name, "Idle");
    }

    #[test]
    fn active_steps_light_up_online_with_their_time() {
        let mut chart = Chart::default();
        let text = rendered_with(&mut chart, None, View::Diagram, |ctx| {
            crate::online_values::set_for_test(ctx, &[("RUN_X", "BOOL", "TRUE"), ("RUN_T", "TIME", "T#350ms"), ("INIT_X", "BOOL", "FALSE")]);
        });
        assert!(text.contains("● T#350ms"), "{text}");
        assert!(text.contains(crate::i18n::tr("● Online: active steps are green")), "{text}");
    }
}

/// A chart with every part, for previews: a parallel branch, a selective one, actions, a
/// macro step and a dragged step.
#[cfg(test)]
pub(crate) fn sample_chart() -> Chart {
    let mut chart = Chart::default();
    chart.steps.clear();
    chart.transitions.clear();
    for (id, name) in [(1, "Init"), (2, "Fill"), (3, "Mix"), (4, "Fault"), (5, "Done")] {
        chart.steps.push(crate::sfc::Step { id, name: name.into(), initial: id == 1, actions: Vec::new(), comment: String::new(), body: None, offset: None });
    }
    chart.steps[1].actions.push(Action { qualifier: Qualifier::N, target: Target::Variable("Valve".into()), time_ms: 0 });
    chart.steps[1].actions.push(Action { qualifier: Qualifier::P1, target: Target::Code("Count := Count + 1;".into()), time_ms: 0 });
    chart.steps[2].actions.push(Action { qualifier: Qualifier::SL, target: Target::Variable("Mixer".into()), time_ms: 5000 });
    // Fault is a macro step; Done was dragged aside.
    chart.steps[3].body = Some(Chart::macro_body("Fault", &chart.all_names()));
    chart.steps[4].offset = Some([60, 20]);
    let t = |id, from: Vec<u32>, to: Vec<u32>, c: &str| crate::sfc::Transition { id, from, to, condition: c.into(), comment: String::new() };
    chart.transitions = vec![
        t(1, vec![1], vec![2, 3], "Start"),
        t(2, vec![2], vec![4], "Fill.T > T#30s"),
        t(3, vec![2, 3], vec![5], "Level >= 80 AND Mix.T > T#5s"),
        t(4, vec![5], vec![1], "Done.T > T#2s"),
        t(5, vec![4], vec![1], "Reset"),
    ];
    chart
}

/// The declarations of `sample_chart`.
#[cfg(test)]
pub(crate) const SAMPLE_DECLARATIONS: &str = "VAR
    Valve : BOOL;
    Mixer : BOOL;
END_VAR";

/// Writes the editor as SVG for a look without a window (`PROCERION_SFC_SVG=path`, ignored).
#[cfg(test)]
mod svg_preview {
    use super::*;

    #[test]
    #[ignore = "writes a preview to PROCERION_SFC_SVG"]
    fn write_the_editor_as_svg() {
        let path = std::env::var("PROCERION_SFC_SVG").unwrap();
        let mut chart = sample_chart();
        let ctx = egui::Context::default();
        let id = egui::Id::unique("sfc-svg");
        ctx.data_mut(|d| d.insert_temp(id.with(("sfc-selection", Vec::<u32>::new())), Some(Selection::Step(2))));
        crate::online_values::set_for_test(&ctx, &[("MIX_X", "BOOL", "TRUE"), ("MIX_T", "TIME", "T#2s100ms")]);
        let svg = crate::ui_preview::render(&ctx, egui::vec2(1400., 900.), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| show(ui, &mut chart, SAMPLE_DECLARATIONS, true, id));
        });
        std::fs::write(path, svg).unwrap();
    }
}
