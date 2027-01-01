//! The debugger (Studio 0.999.336, runtime v0.91.0, plugin API v1.49): breakpoints in the ST
//! editor, the place the program waits with its call stack, and steps over, into and out.
//!
//! A build with debugging on gets the line `// procerion:debug`; st-rewrite.mjs then puts a
//! probe before the first statement of each line, and the runtime stops a task there. The lines
//! the runtime knows are those of the build source, which has a marker before each object
//! (`(* @procerion-source … *)`); [`origins`] maps them back to the objects and their lines.
//!
//! Studio 0.999.337 (runtime v0.92.0, plugin API v1.50): a breakpoint can also be on an FBD
//! network, an LD network or an SFC step ([`Graphic`], found by the comments the generators put
//! in the code), and can have a condition and a hit count ([`When`]).
use crate::i18n::{format, tr};
use eframe::egui;
use plc_runtime_client::debug::{DebugState, Resume, RESUME_METHOD, SET_METHOD, STATE_METHOD};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// The line a build with debugging on ends with (read by st-rewrite.mjs, a comment to the rest).
pub const LINE: &str = "// procerion:debug";
/// How often Studio asks where the program stands while it debugs.
pub const EVERY: Duration = Duration::from_millis(300);
/// A request without an answer is given up after this.
const ANSWER_WITHIN: Duration = Duration::from_secs(3);
/// The first runtime with the debugger.
pub const VERSION: [u64; 3] = [0, 91, 0];

/// A place in a graphical object: an FBD network (its id), an LD network (1 = the first) or an
/// SFC step (its name, also inside a macro step).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Graphic {
    Network(u64),
    Rung(usize),
    Step(String),
}

/// The graphical place a line of generated code starts (the comments of the FBD and LD
/// generators), and the step of an SFC step line.
fn graphic_of(text: &str) -> (Option<Graphic>, Option<Graphic>) {
    let line = text.trim();
    let inner = |prefix: &str| {
        line.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(" *)"))
            .map(str::trim)
    };
    if let Some(id) = inner("(* Network ").and_then(|n| n.parse().ok()) {
        return (Some(Graphic::Network(id)), None);
    }
    if let Some(n) = inner("(* Ladder network ").and_then(|n| n.parse().ok()) {
        return (Some(Graphic::Rung(n)), None);
    }
    let step = format!("(* {} ", procerion_codegen::sfc::STEP);
    let name = line
        .strip_suffix(" *)")
        .and_then(|rest| rest.rfind(&step).map(|at| &rest[at + step.len()..]))
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_alphanumeric() || c == '_'));
    (None, name.map(|name| Graphic::Step(name.to_owned())))
}

/// Where a line of the build comes from: an object of the project (its index), or the
/// device's entry program (`None`), and the line in its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Origin {
    pub source: String,
    pub object: Option<usize>,
    pub line: usize,
    /// The FBD/LD network the line belongs to, or the SFC step of the line.
    pub graphic: Option<Graphic>,
}

#[derive(serde::Deserialize)]
struct Marker {
    source: String,
    #[serde(default)]
    object: Option<usize>,
    #[serde(default)]
    line: Option<usize>,
}

/// The origin of each line of a build source (index = line − 1); `None` for the markers and the
/// lines Studio adds (the configuration).
pub fn origins(source: &str) -> Vec<Option<Origin>> {
    // (name, object, the build line of its first line, the number of that line)
    let mut current: Option<(String, Option<usize>, usize, usize)> = None;
    let mut region: Option<Graphic> = None;
    let mut out = Vec::new();
    for (index, text) in source.lines().enumerate() {
        let number = index + 1;
        if let Some(json) = text
            .strip_prefix("(* @procerion-source ")
            .and_then(|s| s.strip_suffix(" *)"))
        {
            current = serde_json::from_str::<Marker>(json)
                .ok()
                .map(|m| (m.source, m.object, number + 1, m.line.unwrap_or(1).max(1)));
            region = None;
            out.push(None);
            continue;
        }
        if text.trim_end() == "(* @procerion-end-source *)" {
            current = None;
            region = None;
            out.push(None);
            continue;
        }
        let (starts, step) = graphic_of(text);
        if starts.is_some() {
            region = starts;
        }
        let graphic = step.or_else(|| region.clone());
        out.push(
            current
                .as_ref()
                .map(|(source, object, start, first)| Origin {
                    source: source.clone(),
                    object: *object,
                    line: number - start + first,
                    graphic: graphic.clone(),
                }),
        );
    }
    out
}

/// A breakpoint as the user set it: in an object (by name; `None` = the entry program), on a
/// line of its text, or on a network or step of a graphical object (then `line` is 0).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Spot {
    pub object: Option<String>,
    pub graphic: Option<Graphic>,
    pub line: usize,
}

impl Spot {
    pub fn line(object: Option<String>, line: usize) -> Spot {
        Spot {
            object,
            graphic: None,
            line,
        }
    }
    pub fn at(object: String, graphic: Graphic) -> Spot {
        Spot {
            object: Some(object),
            graphic: Some(graphic),
            line: 0,
        }
    }
    fn in_object(&self, origin: &Origin) -> bool {
        match &self.object {
            None => origin.object.is_none(),
            Some(name) => origin.object.is_some() && origin.source == *name,
        }
    }
    fn matches(&self, origin: &Origin) -> bool {
        self.in_object(origin)
            && match &self.graphic {
                None => origin.line == self.line,
                Some(graphic) => origin.graphic.as_ref() == Some(graphic),
            }
    }
}

/// When a breakpoint stops the program: a condition (an expression over the program's
/// variables, see [`plc_runtime_client::debug_expr`]; empty = always) and a hit count (stop at
/// every n-th pass that holds; 0 or 1 = every time).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct When {
    pub condition: String,
    pub hits: u32,
}

impl When {
    pub fn is_plain(&self) -> bool {
        self.condition.trim().is_empty() && self.hits <= 1
    }
    /// What is wrong with the condition, if it cannot be read.
    pub fn problem(&self) -> Option<String> {
        let text = self.condition.trim();
        if text.is_empty() {
            return None;
        }
        plc_runtime_client::debug_expr::parse(text).err()
    }
}

/// The condition with each name that is a variable of `scope` (the instance of the object the
/// breakpoint is in), and not a variable of its own, given its full path; other names as
/// written.
pub fn resolve(condition: &str, scope: Option<&str>, known: &dyn Fn(&str) -> bool) -> String {
    let chars: Vec<char> = condition.chars().collect();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '#' || c.is_ascii_digit() {
            // A literal (`T#5s`, `16#FF`, `1.5`): its letters are no names.
            while index < chars.len()
                && (word(chars[index]) || chars[index] == '.' || chars[index] == '#')
            {
                out.push(chars[index]);
                index += 1;
            }
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = index;
            while index < chars.len() && (word(chars[index]) || chars[index] == '.') {
                index += 1;
            }
            let text: String = chars[start..index].iter().collect();
            let literal = chars.get(index) == Some(&'#');
            let keyword = matches!(
                text.to_ascii_uppercase().as_str(),
                "AND" | "OR" | "XOR" | "NOT" | "MOD" | "TRUE" | "FALSE"
            );
            let root = text.split('.').next().unwrap_or_default();
            match scope.map(|scope| format!("{scope}.{text}")) {
                Some(full) if !literal && !keyword && !known(root) && known(&full) => {
                    out.push_str(&full)
                }
                _ => out.push_str(&text),
            }
            continue;
        }
        out.push(c);
        index += 1;
    }
    out
}

/// What the runtime is given: the build, the lines of its breakpoints and their conditions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub program: String,
    pub lines: Vec<u32>,
    pub conditions: Vec<plc_runtime_client::debug::Rule>,
}

/// The build lines of the breakpoints (those whose line is in the build), sorted.
pub fn build_lines(origins: &[Option<Origin>], spots: &BTreeSet<Spot>) -> Vec<u32> {
    let mut lines: Vec<u32> = spots
        .iter()
        .filter_map(|spot| {
            origins
                .iter()
                .position(|origin| origin.as_ref().is_some_and(|o| spot.matches(o)))
                .map(|index| index as u32 + 1)
        })
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

pub fn answers(method: &str) -> bool {
    matches!(method, SET_METHOD | STATE_METHOD | RESUME_METHOD)
}

/// The debugger's state for one device: the setting, the breakpoints, and what the runtime said.
#[derive(Default)]
pub struct Session {
    /// Builds carry the debugger (saved with the project).
    pub on: bool,
    pub breakpoints: BTreeSet<Spot>,
    /// The conditions and hit counts of breakpoints that have them.
    pub rules: BTreeMap<Spot, When>,
    /// The latest answer of the runtime.
    pub state: Option<DebugState>,
    pub message: Option<String>,
    /// The window is open.
    pub open: bool,
    /// The program has just stopped: Studio opens the place.
    pub reveal: bool,
    /// The build lines set on the PLC, and in which program.
    sent: Option<Wanted>,
    sending: Option<Wanted>,
    asked: Option<Instant>,
    polled: Option<Instant>,
    resume: Option<Resume>,
    seen_pauses: u32,
    /// The build source and its origins, while it is the same.
    origins: Option<(u64, std::sync::Arc<Vec<Option<Origin>>>)>,
}

impl Session {
    pub fn paused(&self) -> bool {
        self.state.as_ref().is_some_and(|s| s.paused)
    }

    pub fn resume(&mut self, mode: Resume) {
        if self.paused() {
            self.resume = Some(mode);
        }
    }

    pub fn toggle(&mut self, spot: Spot) {
        if self.breakpoints.remove(&spot) {
            self.rules.remove(&spot);
        } else {
            self.breakpoints.insert(spot);
        }
    }

    /// The connection ended or changed: the runtime's side is forgotten, the breakpoints stay.
    pub fn forget(&mut self) {
        self.state = None;
        self.sent = None;
        self.sending = None;
        self.asked = None;
        self.resume = None;
    }

    /// The origins of a build source, computed once per source.
    pub fn origins_of(&mut self, source: &str) -> std::sync::Arc<Vec<Option<Origin>>> {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        source.hash(&mut hasher);
        let key = hasher.finish();
        match &self.origins {
            Some((old, origins)) if *old == key => origins.clone(),
            _ => {
                let origins = std::sync::Arc::new(origins(source));
                self.origins = Some((key, origins.clone()));
                origins
            }
        }
    }

    pub fn remove(&mut self, spot: &Spot) {
        self.breakpoints.remove(spot);
        self.rules.remove(spot);
    }

    pub fn clear(&mut self) {
        self.breakpoints.clear();
        self.rules.clear();
    }

    /// The condition and hit count of a breakpoint.
    pub fn when(&self, spot: &Spot) -> When {
        self.rules.get(spot).cloned().unwrap_or_default()
    }

    pub fn set_when(&mut self, spot: &Spot, when: When) {
        if when.is_plain() {
            self.rules.remove(spot);
        } else if self.breakpoints.contains(spot) {
            self.rules.insert(spot.clone(), when);
        }
    }

    /// The next request: a step or continue, new breakpoints (`wanted`), or the state every
    /// [`EVERY`].
    pub fn request(
        &mut self,
        now: Instant,
        wanted: Option<Wanted>,
    ) -> Option<(&'static str, serde_json::Value)> {
        if self
            .asked
            .is_some_and(|at| now.duration_since(at) < ANSWER_WITHIN)
        {
            return None;
        }
        if let Some(mode) = self.resume.take() {
            self.asked = Some(now);
            return Some((RESUME_METHOD, serde_json::json!({ "mode": mode })));
        }
        if let Some(wanted) = wanted {
            // The runtime runs another program now: it has none of them.
            if self
                .state
                .as_ref()
                .is_some_and(|s| s.program != wanted.program)
            {
                self.sent = None;
            }
            if self.sent.as_ref() != Some(&wanted) {
                self.asked = Some(now);
                let mut params = serde_json::json!({ "lines": wanted.lines });
                if !wanted.conditions.is_empty() {
                    params["conditions"] = serde_json::json!(wanted.conditions);
                }
                self.sending = Some(wanted);
                return Some((SET_METHOD, params));
            }
        }
        if self.polled.is_some_and(|at| now.duration_since(at) < EVERY) {
            return None;
        }
        self.polled = Some(now);
        self.asked = Some(now);
        Some((STATE_METHOD, serde_json::json!({})))
    }

    pub fn receive(&mut self, method: &str, result: Result<serde_json::Value, String>) {
        self.asked = None;
        let sending = self.sending.take();
        let state = result.and_then(|value| {
            serde_json::from_value::<DebugState>(value).map_err(|e| e.to_string())
        });
        match state {
            Ok(state) => {
                if method == SET_METHOD {
                    self.sent = sending;
                }
                if state.paused && state.pauses != self.seen_pauses {
                    self.reveal = true;
                }
                self.seen_pauses = state.pauses;
                self.message = None;
                self.state = Some(state);
            }
            Err(error) => {
                // Not asked again until something changes.
                if method == SET_METHOD {
                    self.sent = sending;
                }
                self.message = Some(error);
            }
        }
    }
}

/// What the ST editor shows in its gutter: the breakpoints and the line the program waits on.
#[derive(Clone, Debug, Default)]
pub struct Marks {
    pub source: String,
    pub breakpoints: Vec<usize>,
    /// The breakpoints with a condition or a hit count.
    pub conditional: Vec<usize>,
    pub current: Option<usize>,
}

fn marks_id() -> egui::Id {
    egui::Id::unique("debug-marks")
}
fn toggle_id() -> egui::Id {
    egui::Id::unique("debug-toggle")
}

/// The char offset of the start of each line.
fn line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (index, c) in source.chars().enumerate() {
        if c == '\n' {
            starts.push(index + 1);
        }
    }
    starts
}

/// The breakpoints and the current line in the editor's gutter; a click there or F9 sets or
/// removes a breakpoint (taken by [`crate::Studio::debug_marks_ui`] in the next frame).
pub fn paint_st(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    source: &str,
    gutter: egui::Rect,
    editor: egui::Id,
) {
    let Some(marks) = ui
        .ctx()
        .data(|data| data.get_temp::<std::sync::Arc<Marks>>(marks_id()))
    else {
        return;
    };
    if marks.source != source || gutter == egui::Rect::NOTHING {
        return;
    }
    let starts = line_starts(source);
    let row = |line: usize| -> Option<egui::Rect> {
        let start = *starts.get(line.checked_sub(1)?)?;
        let rect = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(start))
            .translate(output.galley_pos.to_vec2());
        Some(rect)
    };
    let painter = ui.painter();
    let x = gutter.right() - 7.;
    if let Some(rect) = marks.current.and_then(row) {
        let band = egui::Rect::from_min_max(
            egui::pos2(gutter.right(), rect.top()),
            egui::pos2(ui.clip_rect().right(), rect.bottom()),
        );
        painter.rect_filled(band, 0., crate::theme::warning().gamma_multiply(0.18));
        let y = rect.center().y;
        let arrow = vec![
            egui::pos2(x - 5., y - 5.),
            egui::pos2(x + 5., y),
            egui::pos2(x - 5., y + 5.),
        ];
        painter.add(egui::Shape::convex_polygon(
            arrow,
            crate::theme::warning(),
            egui::Stroke::NONE,
        ));
    }
    for line in &marks.breakpoints {
        if let Some(rect) = row(*line) {
            let center = egui::pos2(x, rect.center().y);
            painter.circle_filled(center, 5., crate::theme::error());
            if marks.conditional.contains(line) {
                painter.circle_filled(center, 2., ui.visuals().extreme_bg_color);
            }
            if marks.current == Some(*line) {
                painter.circle_stroke(
                    center,
                    5.,
                    egui::Stroke::new(1.5_f32, crate::theme::warning()),
                );
            }
        }
    }
    // A click in the right part of the gutter (the left part has the diagnostics).
    let area = egui::Rect::from_min_max(egui::pos2(gutter.left() + 16., gutter.top()), gutter.max);
    let response = ui
        .interact(area, editor.with("debug-gutter"), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Klikk for å sette eller fjerne et stoppunkt (F9)."));
    let mut toggled = None;
    if response.clicked() {
        if let Some(pointer) = response.interact_pointer_pos() {
            toggled = (1..=starts.len()).find(|line| {
                row(*line).is_some_and(|rect| {
                    rect.top() <= pointer.y && pointer.y < rect.bottom().max(rect.top() + 1.)
                })
            });
        }
    }
    if toggled.is_none()
        && ui.memory(|m| m.has_focus(editor))
        && ui.input(|i| i.key_pressed(egui::Key::F9))
    {
        if let Some(cursor) = output.cursor_range {
            let index = cursor.primary.index.0;
            toggled = Some(starts.partition_point(|start| *start <= index));
        }
    }
    if let Some(line) = toggled {
        ui.ctx()
            .data_mut(|data| data.insert_temp(toggle_id(), (source.to_owned(), line)));
    }
}

impl crate::Studio {
    /// The object and name of the active tab, if it is an ST text that can have breakpoints:
    /// the entry program, or an ST object of the active device.
    fn debug_place(&self) -> Option<(Option<String>, String)> {
        match self.active {
            crate::Tab::Main => Some((None, self.source.clone())),
            crate::Tab::Object(index) => {
                let object = self.objects.get(index)?;
                (object.language == crate::objects::Language::St
                    && object.owner == self.active_device
                    && !matches!(
                        object.kind,
                        crate::objects::Kind::Gvl
                            | crate::objects::Kind::Dut
                            | crate::objects::Kind::Interface
                    ))
                .then(|| (Some(object.name.clone()), object.source.clone()))
            }
            _ => None,
        }
    }

    /// Before the document: takes a click from the gutter, and gives the editor its marks.
    pub(super) fn debug_marks_ui(&mut self, ui: &egui::Ui) {
        let toggled = ui.ctx().data_mut(|data| {
            let value = data.get_temp::<(String, usize)>(toggle_id());
            data.remove::<(String, usize)>(toggle_id());
            data.remove::<std::sync::Arc<Marks>>(marks_id());
            value
        });
        if !self.current_runtime().debug.on {
            return;
        }
        let Some((object, text)) = self.debug_place() else {
            return;
        };
        if let Some((source, line)) = toggled.filter(|(source, _)| *source == text) {
            let _ = source;
            self.current_runtime_mut()
                .debug
                .toggle(Spot::line(object.clone(), line));
        }
        let current = self.debug_current().filter(|origin| match &object {
            None => origin.object.is_none(),
            Some(name) => origin.object.is_some() && origin.source == *name,
        });
        let session = &self.current_runtime().debug;
        let marks = Marks {
            source: text,
            breakpoints: session
                .breakpoints
                .iter()
                .filter(|s| s.object == object && s.graphic.is_none())
                .map(|s| s.line)
                .collect(),
            conditional: session
                .rules
                .keys()
                .filter(|s| s.object == object && s.graphic.is_none())
                .map(|s| s.line)
                .collect(),
            current: current.map(|origin| origin.line),
        };
        ui.ctx()
            .data_mut(|data| data.insert_temp(marks_id(), std::sync::Arc::new(marks)));
    }

    /// The build source of the active device, if it is the build the PLC runs.
    fn debug_build(&mut self) -> Option<(String, std::sync::Arc<Vec<Option<Origin>>>)> {
        self.current_runtime_mut().debug_origins()
    }

    /// Where the waiting task stands, in its object.
    fn debug_current(&self) -> Option<Origin> {
        let runtime = self.current_runtime();
        let state = runtime.debug.state.as_ref().filter(|s| s.paused)?;
        if runtime.built_md5()? != state.program {
            return None;
        }
        let (_, origins) = runtime.debug.origins.as_ref()?;
        origins.get(state.line.checked_sub(1)? as usize)?.clone()
    }

    /// The breakpoints and conditions for the runtime. A name in a condition that is a variable
    /// of the object's instance (when it has one) gets its full path.
    fn debug_wanted(&self, md5: &str, origins: &[Option<Origin>]) -> Wanted {
        let runtime = self.current_runtime();
        let session = &runtime.debug;
        let lines = build_lines(origins, &session.breakpoints);
        let variables: Vec<String> = runtime
            .last_artifact()
            .map(|a| {
                a.variables
                    .iter()
                    .map(|v| v.path.to_ascii_uppercase())
                    .collect()
            })
            .unwrap_or_default();
        let known = |path: &str| {
            let path = path.to_ascii_uppercase();
            variables.iter().any(|v| {
                v == &path
                    || v.strip_prefix(path.as_str())
                        .is_some_and(|rest| rest.starts_with('.') || rest.starts_with('['))
            })
        };
        let mut conditions = Vec::new();
        for (spot, when) in &session.rules {
            let Some(line) = origins
                .iter()
                .position(|o| o.as_ref().is_some_and(|o| spot.matches(o)))
            else {
                continue;
            };
            if when.problem().is_some() {
                continue;
            }
            let target = spot.object.clone().unwrap_or_else(|| "@main".into());
            let scopes = self.online_scopes(&target);
            let scope = (scopes.len() == 1).then(|| scopes[0].as_str());
            conditions.push(plc_runtime_client::debug::Rule {
                line: line as u32 + 1,
                when: resolve(when.condition.trim(), scope, &known),
                hits: if when.hits > 1 { when.hits } else { 0 },
            });
        }
        conditions.sort_by_key(|rule| rule.line);
        conditions.dedup_by_key(|rule| rule.line);
        Wanted {
            program: md5.to_owned(),
            lines,
            conditions,
        }
    }

    /// How a place in the build is shown: the object and its line, network or step.
    fn origin_text(&self, origin: &Origin) -> String {
        let graphical = origin
            .object
            .and_then(|index| self.objects.get(index))
            .is_some_and(|o| o.language != crate::objects::Language::St);
        match (&origin.graphic, graphical) {
            (Some(graphic), true) => self.graphic_text(&origin.source, origin.object, graphic),
            _ => format("{} linje {}", &[&origin.source, &origin.line.to_string()]),
        }
    }

    fn graphic_text(&self, name: &str, object: Option<usize>, graphic: &Graphic) -> String {
        match graphic {
            Graphic::Network(id) => {
                let network = object
                    .and_then(|index| self.objects.get(index))
                    .or_else(|| self.objects.iter().find(|o| o.name == name))
                    .and_then(|o| o.fbd.document.networks.iter().find(|n| n.id == *id))
                    .map(|n| n.name.clone())
                    .unwrap_or_else(|| id.to_string());
                format("{} nettverk {}", &[name, &network])
            }
            Graphic::Rung(n) => format("{} nettverk {}", &[name, &n.to_string()]),
            Graphic::Step(step) => format("{} trinn {}", &[name, step]),
        }
    }

    fn spot_text(&self, spot: &Spot) -> String {
        let name = spot
            .object
            .clone()
            .unwrap_or_else(|| tr("Hovedprogram").into());
        match &spot.graphic {
            Some(graphic) => self.graphic_text(&name, None, graphic),
            None => format("{} linje {}", &[&name, &spot.line.to_string()]),
        }
    }

    /// The networks or steps of the active tab where breakpoints can be set, if it is an FBD,
    /// LD or SFC object of the active device.
    fn debug_graphics(&self) -> Option<(String, Vec<(Graphic, String)>)> {
        let crate::Tab::Object(index) = self.active else {
            return None;
        };
        let object = self.objects.get(index)?;
        if object.owner != self.active_device {
            return None;
        }
        let places = match object.language {
            crate::objects::Language::Fbd => object
                .fbd
                .document
                .networks
                .iter()
                .filter(|n| n.enabled)
                .map(|n| (Graphic::Network(n.id), n.name.clone()))
                .collect(),
            crate::objects::Language::Ld => object
                .ladder
                .rungs
                .iter()
                .enumerate()
                .map(|(i, rung)| {
                    let text = if rung.name.trim().is_empty() {
                        format!("{}", i + 1)
                    } else {
                        format!("{} {}", i + 1, rung.name)
                    };
                    (Graphic::Rung(i + 1), text)
                })
                .collect(),
            crate::objects::Language::Sfc => object
                .sfc
                .flatten()
                .chart
                .steps
                .iter()
                .map(|step| (Graphic::Step(step.name.clone()), step.name.clone()))
                .collect(),
            _ => return None,
        };
        Some((object.name.clone(), places))
    }

    fn reveal_origin(&mut self, origin: &Origin) {
        let range = |text: &str| {
            let starts = line_starts(text);
            let start = *starts.get(origin.line.checked_sub(1)?)?;
            Some(start..start)
        };
        match origin.object {
            None => {
                if let Some(range) = range(&self.source) {
                    self.editor.reveal(range);
                }
                self.open(crate::Tab::Main);
            }
            Some(index) => {
                let Some(object) = self
                    .objects
                    .get_mut(index)
                    .filter(|o| o.name == origin.source)
                else {
                    return;
                };
                match (&object.language, &origin.graphic) {
                    (crate::objects::Language::St, _) => {
                        if let Some(range) = range(&object.source) {
                            object.editor.reveal(range);
                        }
                    }
                    (crate::objects::Language::Fbd, Some(Graphic::Network(id))) => {
                        let first = object
                            .fbd
                            .document
                            .networks
                            .iter()
                            .find(|n| n.id == *id)
                            .and_then(|n| n.graph.blocks.first().map(|b| b.id));
                        if let Some(block) = first {
                            object.fbd.reveal_block(*id, block);
                        }
                    }
                    (crate::objects::Language::Ld, Some(Graphic::Rung(n))) => {
                        object.ladder_reveal = n.checked_sub(1);
                    }
                    _ => {}
                }
                self.open(crate::Tab::Object(index));
            }
        }
    }

    /// Every frame: the breakpoints and requests for the runtime, the place of a new pause, the
    /// keys, and the window.
    pub(crate) fn debugger_frame(&mut self, ctx: &egui::Context) {
        let build = self.debug_build();
        let wanted = build
            .as_ref()
            .map(|(md5, origins)| self.debug_wanted(md5, origins));
        self.current_runtime_mut().debug_tick(ctx, wanted);
        let session = &self.current_runtime().debug;
        if session.reveal {
            self.current_runtime_mut().debug.reveal = false;
            if let Some(origin) = self.debug_current() {
                self.reveal_origin(&origin);
            }
            self.current_runtime_mut().debug.open = true;
        }
        if self.current_runtime().debug.paused() {
            let (shift, f5, f10, f11) = ctx.input(|i| {
                (
                    i.modifiers.shift,
                    i.key_pressed(egui::Key::F5),
                    i.key_pressed(egui::Key::F10),
                    i.key_pressed(egui::Key::F11),
                )
            });
            let mode = if f5 {
                Some(Resume::Continue)
            } else if f10 {
                Some(Resume::Over)
            } else if f11 && shift {
                Some(Resume::Out)
            } else if f11 {
                Some(Resume::Into)
            } else {
                None
            };
            if let Some(mode) = mode {
                self.current_runtime_mut().debug.resume(mode);
            }
        }
        self.debugger_window(ctx);
    }

    fn debugger_window(&mut self, ctx: &egui::Context) {
        if !self.current_runtime().debug.open {
            return;
        }
        let mut open = true;
        let mut reveal: Option<Origin> = None;
        let mut remove: Option<Spot> = None;
        let mut clear = false;
        let mut resume = None;
        let mut toggle: Option<Spot> = None;
        let mut edited: Vec<(Spot, When)> = Vec::new();
        let origins = self
            .current_runtime()
            .debug
            .origins
            .as_ref()
            .map(|(_, o)| o.clone());
        let current_build = self.current_runtime().built_md5().map(str::to_owned);
        let connected = self.current_runtime().connected();
        let supported = self.current_runtime().debug_supported();
        let changed = self
            .configured_build_source()
            .ok()
            .zip(self.current_runtime().built_source())
            .is_some_and(|(now, built)| now != built);
        let conditions_supported = self.current_runtime().debug_conditions_supported();
        // The texts of the places the window shows, made before the window borrows the runtime.
        let mut places: std::collections::HashMap<u32, (Origin, String)> = Default::default();
        if let (Some(state), Some(origins)) = (&self.current_runtime().debug.state, &origins) {
            for line in std::iter::once(state.line).chain(state.stack.iter().map(|f| f.line)) {
                if let Some(origin) = origins
                    .get((line as usize).wrapping_sub(1))
                    .cloned()
                    .flatten()
                {
                    let text = self.origin_text(&origin);
                    places.insert(line, (origin, text));
                }
            }
        }
        let spot_texts: BTreeMap<Spot, String> = self
            .current_runtime()
            .debug
            .breakpoints
            .iter()
            .map(|spot| (spot.clone(), self.spot_text(spot)))
            .collect();
        let graphics = self.debug_graphics();
        egui::Window::new(tr("Feilsøker"))
            .id(egui::Id::unique("debugger-window"))
            .open(&mut open)
            .default_size([520.0, 460.0])
            .resizable(true)
            .show(ctx, |ui| {
                let runtime = self.current_runtime_mut();
                let was = runtime.debug.on;
                ui.checkbox(&mut runtime.debug.on, tr("Bygg med feilsøking (stoppunkter og steg)"))
                    .on_hover_text(tr("Bygget får en kontroll før hver linje. Programmet blir litt tregere; slå det av før anlegget settes i drift."));
                if runtime.debug.on != was && runtime.debug.on {
                    runtime.debug.message = Some(tr("Bygg og last opp programmet på nytt for å bruke stoppunktene.").into());
                }
                if !runtime.debug.on {
                    ui.weak(tr("Slå på feilsøking, bygg og last opp. Klikk så i margen til venstre i ST-editoren for å sette stoppunkter, eller velg nettverk og trinn her når et FBD-, LD- eller SFC-objekt er åpent."));
                    return;
                }
                ui.colored_label(
                    crate::theme::warning(),
                    tr("Mens programmet står i et stoppunkt, får utgangene ingen nye verdier, og I/O utveksles ikke. En feltbusskobler kan slå av utgangene med sin egen vakthund. Bruk ikke stoppunkter på et anlegg i drift."),
                );
                if !connected {
                    ui.weak(tr("Ikke tilkoblet. Stoppunktene sendes når Studio er koblet til PLS-en."));
                } else if !supported {
                    ui.colored_label(crate::theme::error(), format("Runtimen må være v{} eller nyere for å feilsøke.", &["0.91.0"]));
                }
                if changed {
                    ui.colored_label(crate::theme::warning(), tr("Koden er endret siden siste bygg. Stoppunktene gjelder linjene i bygget; bygg og last opp på nytt."));
                }
                if let Some(message) = &runtime.debug.message {
                    ui.colored_label(crate::theme::warning(), message);
                }
                ui.separator();
                let state = runtime.debug.state.clone();
                match &state {
                    Some(state) if !state.available => {
                        ui.colored_label(crate::theme::warning(), tr("Programmet på PLS-en er bygget uten feilsøking. Bygg og last opp på nytt."));
                    }
                    Some(state) if state.program != current_build.clone().unwrap_or_default() => {
                        ui.colored_label(crate::theme::warning(), tr("PLS-en kjører et annet bygg enn Studios siste. Last opp bygget for å feilsøke."));
                    }
                    Some(state) if state.paused => {
                        let place = |line: u32| places.get(&line).cloned();
                        ui.strong(format("Står i task {} i {}", &[&state.task, &place(state.line).map(|(_, text)| text).unwrap_or_else(|| format("linje {}", &[&state.line.to_string()]))]));
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(tr("▶ Fortsett")).on_hover_text("F5").clicked() {
                                resume = Some(Resume::Continue);
                            }
                            if ui.button(tr("Steg over")).on_hover_text("F10").clicked() {
                                resume = Some(Resume::Over);
                            }
                            if ui.button(tr("Steg inn")).on_hover_text("F11").clicked() {
                                resume = Some(Resume::Into);
                            }
                            if ui.button(tr("Steg ut")).on_hover_text("Shift+F11").clicked() {
                                resume = Some(Resume::Out);
                            }
                        });
                        ui.add_space(4.);
                        ui.label(tr("Kallstakk"));
                        for frame in state.stack.iter().rev() {
                            let origin = place(frame.line);
                            let text = match &origin {
                                Some((_, place)) => format!("{} · {}", frame.pou, place),
                                None => format!("{} · {}", frame.pou, frame.line),
                            };
                            if ui.add_enabled(origin.is_some(), egui::Button::new(text).frame(false)).clicked() {
                                reveal = origin.map(|(origin, _)| origin);
                            }
                        }
                        ui.weak(tr("Verdiene i Watch og i editoren er de programmet har der det står. En verdi kan skrives, men ikke forces, mens det står."));
                    }
                    Some(state) => {
                        ui.label(format("Programmet kjører. {} stopp så langt.", &[&state.pauses.to_string()]));
                    }
                    None => {}
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(format("Stoppunkter ({})", &[&runtime.debug.breakpoints.len().to_string()]));
                    if ui.add_enabled(!runtime.debug.breakpoints.is_empty(), egui::Button::new(tr("Fjern alle stoppunkter"))).clicked() {
                        clear = true;
                    }
                });
                if let Some((name, places)) = &graphics {
                    egui::CollapsingHeader::new(format("Stoppunkter i {}", &[name]))
                        .id_salt("debugger-graphics")
                        .default_open(true)
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt("debugger-graphics-list").max_height(140.).show(ui, |ui| {
                                for (graphic, text) in places {
                                    let spot = Spot::at(name.clone(), graphic.clone());
                                    let mut on = runtime.debug.breakpoints.contains(&spot);
                                    let label = match graphic {
                                        Graphic::Step(_) => format("Trinn {}", &[text]),
                                        _ => format("Nettverk {}", &[text]),
                                    };
                                    if ui.checkbox(&mut on, label).changed() {
                                        toggle = Some(spot);
                                    }
                                }
                            });
                        });
                }
                let taken: BTreeSet<u32> = state.as_ref().map(|s| s.breakpoints.iter().copied().collect()).unwrap_or_default();
                let spots: Vec<Spot> = runtime.debug.breakpoints.iter().cloned().collect();
                egui::ScrollArea::vertical().id_salt("debugger-breakpoints").max_height(220.).show(ui, |ui| {
                    for spot in &spots {
                        ui.horizontal(|ui| {
                            if ui.small_button("×").on_hover_text(tr("Fjern stoppunktet")).clicked() {
                                remove = Some(spot.clone());
                            }
                            let line = origins.as_ref().and_then(|o| {
                                o.iter().position(|origin| origin.as_ref().is_some_and(|origin| spot.matches(origin)))
                            });
                            let text = spot_texts.get(spot).cloned().unwrap_or_default();
                            let shown = match line {
                                Some(index) if spot.graphic.is_none() && !taken.is_empty() && !taken.contains(&(index as u32 + 1)) => {
                                    egui::RichText::new(format("{} (ingen setning der)", &[&text])).weak()
                                }
                                None => egui::RichText::new(format("{} (ikke i bygget)", &[&text])).weak(),
                                _ => egui::RichText::new(text),
                            };
                            if ui.add(egui::Button::new(shown).frame(false)).clicked() {
                                reveal = line.and_then(|index| origins.as_ref()?.get(index)?.clone());
                            }
                        });
                        let mut when = runtime.debug.when(spot);
                        let before = when.clone();
                        ui.horizontal(|ui| {
                            ui.add_space(22.);
                            ui.label(tr("Når"));
                            ui.add(crate::theme::field(&mut when.condition)
                                .id(egui::Id::unique(("debugger-condition", spot.clone())))
                                .hint_text(crate::theme::hint(tr("alltid")))
                                .desired_width(212.))
                                .on_hover_text(tr("Et uttrykk som må være sant for at programmet skal stoppe, f.eks. Teller > 10 AND NOT Ferdig. Navn uten sti er variablene til objektets instans."));
                            ui.label(tr("hver"));
                            ui.add(egui::DragValue::new(&mut when.hits).range(0..=plc_runtime_client::debug::MAX_HITS))
                                .on_hover_text(tr("Stopp bare ved hver n-te gang stoppunktet nås (og betingelsen holder). 0 eller 1 = hver gang."));
                            ui.label(tr("gang"));
                        });
                        if let Some(problem) = when.problem() {
                            ui.horizontal(|ui| {
                                ui.add_space(22.);
                                ui.colored_label(crate::theme::error(), problem);
                            });
                        } else if !when.is_plain() && connected && supported && !conditions_supported {
                            ui.horizontal(|ui| {
                                ui.add_space(22.);
                                ui.colored_label(crate::theme::warning(), format("Runtimen må være v{} eller nyere for betingelser; stoppunktet stopper hver gang.", &["0.92.0"]));
                            });
                        }
                        if when != before {
                            edited.push((spot.clone(), when));
                        }
                    }
                });
            });
        let session = &mut self.current_runtime_mut().debug;
        if !open {
            session.open = false;
        }
        if let Some(mode) = resume {
            session.resume(mode);
        }
        for (spot, when) in edited {
            session.set_when(&spot, when);
        }
        if let Some(spot) = toggle {
            session.toggle(spot);
        }
        if let Some(spot) = remove {
            session.remove(&spot);
        }
        if clear {
            session.clear();
        }
        if let Some(origin) = reveal {
            self.reveal_origin(&origin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = "(* @procerion-source {\"source\":\"FB_A\",\"object\":3} *)
FUNCTION_BLOCK FB_A
X := 1;
END_FUNCTION_BLOCK
(* @procerion-end-source *)
(* @procerion-source {\"source\":\"Main\",\"object\":null} *)
PROGRAM Main
A(X := 1);
END_PROGRAM
(* @procerion-end-source *)
CONFIGURATION C
END_CONFIGURATION
";

    #[test]
    fn build_lines_go_to_their_objects_and_back() {
        let origins = origins(BUILD);
        assert_eq!(origins[0], None);
        assert_eq!(
            origins[2],
            Some(Origin {
                source: "FB_A".into(),
                object: Some(3),
                line: 2,
                graphic: None,
            })
        );
        assert_eq!(
            origins[7],
            Some(Origin {
                source: "Main".into(),
                object: None,
                line: 2,
                graphic: None,
            })
        );
        assert_eq!(origins[10], None);
        let spots: BTreeSet<Spot> = [
            Spot::line(Some("FB_A".into()), 2),
            Spot::line(None, 2),
            Spot::line(Some("Gone".into()), 1),
        ]
        .into();
        assert_eq!(build_lines(&origins, &spots), [3, 8]);
    }

    #[test]
    fn a_member_resumes_the_line_count_of_its_parent() {
        let build = "(* @procerion-source {\"source\":\"FB\",\"object\":1} *)
FUNCTION_BLOCK FB
(* @procerion-source {\"source\":\"Run\",\"object\":2} *)
METHOD Run
END_METHOD
(* @procerion-source {\"source\":\"FB\",\"object\":1,\"line\":2} *)
X := 1;
";
        let origins = origins(build);
        assert_eq!(
            origins[3].as_ref().map(|o| (o.source.as_str(), o.line)),
            Some(("Run", 1))
        );
        assert_eq!(
            origins[6].as_ref().map(|o| (o.source.as_str(), o.line)),
            Some(("FB", 2))
        );
    }

    #[test]
    fn the_choice_puts_the_line_in_the_build_a_click_sets_a_breakpoint_and_it_stays_with_the_project(
    ) {
        use crate::Studio;
        let mut studio = Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry,
            })
            .unwrap();
        studio.open(crate::Tab::Main);
        studio.source =
            "PROGRAM Main\nVAR\n    X : INT;\nEND_VAR\nX := X + 1;\nEND_PROGRAM\n".into();
        assert!(!studio.configured_build_source().unwrap().contains(LINE));
        studio.instances[0].runtime.debug.on = true;
        let build = studio.configured_build_source().unwrap();
        assert!(build.ends_with(&format!("{LINE}\n")), "{build}");
        // Line 5 of Main is a line of the build, and back.
        let origins = origins(&build);
        let spots: BTreeSet<Spot> = [Spot::line(None, 5)].into();
        let lines = build_lines(&origins, &spots);
        assert_eq!(lines.len(), 1);
        assert_eq!(
            build.lines().nth(lines[0] as usize - 1),
            Some("X := X + 1;")
        );

        // A click in the gutter (as paint_st leaves it) sets the breakpoint in the next frame.
        let ctx = egui::Context::default();
        ctx.data_mut(|data| data.insert_temp(toggle_id(), (studio.source.clone(), 5usize)));
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.debug_marks_ui(ui));
        });
        assert!(studio
            .current_runtime()
            .debug
            .breakpoints
            .contains(&Spot::line(None, 5)));
        let marks = ctx
            .data(|data| data.get_temp::<std::sync::Arc<Marks>>(marks_id()))
            .unwrap();
        assert_eq!(marks.breakpoints, [5]);
        // The window draws without a connection and says what to do.
        studio.current_runtime_mut().debug.open = true;
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            studio.debugger_frame(ctx)
        });
        assert!(studio.current_runtime().debug.open);

        let text = studio.project_text().unwrap();
        assert!(text.contains("debug = true"), "{text}");
        let path =
            std::env::temp_dir().join(format!("procerion-debug-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let mut opened = Studio::new();
        opened.runtimes = std::mem::take(&mut studio.runtimes);
        assert!(opened.load_project(&path), "{}", opened.project_message);
        let _ = std::fs::remove_file(&path);
        assert!(opened.instances[0].runtime.debug.on);
    }

    #[test]
    fn the_session_sets_the_breakpoints_steps_and_asks_for_the_state() {
        let mut session = Session {
            on: true,
            ..Session::default()
        };
        let now = Instant::now();
        let wanted = Some(Wanted {
            program: "md5".to_owned(),
            lines: vec![8],
            conditions: Vec::new(),
        });
        let (method, params) = session.request(now, wanted.clone()).unwrap();
        assert_eq!(
            (method, params),
            (SET_METHOD, serde_json::json!({"lines": [8]}))
        );
        // Waits for the answer.
        assert!(session.request(now, wanted.clone()).is_none());
        let paused = serde_json::json!({"program": "md5", "available": true, "paused": true, "task": "T", "line": 8, "stack": [{"pou": "Main", "line": 8}], "pauses": 1, "breakpoints": [8]});
        session.receive(SET_METHOD, Ok(paused.clone()));
        assert!(session.paused() && session.reveal);
        // The same breakpoints are not sent again; the state is asked for.
        let later = now + EVERY * 2;
        assert_eq!(
            session.request(later, wanted.clone()).unwrap().0,
            STATE_METHOD
        );
        session.receive(STATE_METHOD, Ok(paused));
        session.resume(Resume::Over);
        let (method, params) = session.request(later, wanted).unwrap();
        assert_eq!(
            (method, params),
            (RESUME_METHOD, serde_json::json!({"mode": "over"}))
        );
        session.receive(RESUME_METHOD, Ok(serde_json::json!({"program": "md5", "available": true, "paused": false, "task": "", "line": 0, "stack": [], "pauses": 1, "breakpoints": [8]})));
        // A condition is new: the breakpoints are sent again, with it.
        let conditional = Some(Wanted {
            program: "md5".to_owned(),
            lines: vec![8],
            conditions: vec![plc_runtime_client::debug::Rule {
                line: 8,
                when: "MAININSTANCE.X > 3".into(),
                hits: 2,
            }],
        });
        let (method, params) = session.request(later, conditional).unwrap();
        assert_eq!(method, SET_METHOD);
        assert_eq!(
            params,
            serde_json::json!({"lines": [8], "conditions": [{"line": 8, "when": "MAININSTANCE.X > 3", "hits": 2}]})
        );
    }

    #[test]
    fn networks_rungs_and_steps_are_found_in_the_generated_code() {
        let build = "(* @procerion-source {\"source\":\"Fbd\",\"object\":1} *)
PROGRAM Fbd
(* Network 7 *)
A := B;
(* Network 9 *)
C := D;
END_PROGRAM
(* @procerion-source {\"source\":\"Ld\",\"object\":2} *)
PROGRAM Ld
(* Ladder network 1 *)
Q := I;
(* Ladder network 2 *)
(* the second *)
R := I;
END_PROGRAM
(* @procerion-source {\"source\":\"Chart\",\"object\":3} *)
PROGRAM Chart
IF Fill_X THEN
    ProcerionSfcStep := 2; (* step Fill *)
END_IF;
END_PROGRAM
(* @procerion-end-source *)
";
        let origins = origins(build);
        let spots: BTreeSet<Spot> = [
            Spot::at("Fbd".into(), Graphic::Network(9)),
            Spot::at("Ld".into(), Graphic::Rung(2)),
            Spot::at("Chart".into(), Graphic::Step("Fill".into())),
            Spot::at("Chart".into(), Graphic::Step("Gone".into())),
        ]
        .into();
        // The marker line of a network (the runtime goes on to its first statement), and the
        // step's own line.
        assert_eq!(build_lines(&origins, &spots), [5, 12, 19]);
        assert_eq!(
            origins[5].as_ref().unwrap().graphic,
            Some(Graphic::Network(9))
        );
        assert_eq!(
            origins[13].as_ref().unwrap().graphic,
            Some(Graphic::Rung(2))
        );
        assert_eq!(origins[17].as_ref().unwrap().graphic, None);
    }

    #[test]
    fn names_of_the_instance_get_their_path_in_a_condition() {
        let known = |path: &str| {
            ["MAININSTANCE.COUNT", "MAININSTANCE.VALUES[1]", "GLOBALFLAG"]
                .iter()
                .any(|v| {
                    let path = path.to_ascii_uppercase();
                    *v == path
                        || v.strip_prefix(path.as_str())
                            .is_some_and(|r| r.starts_with('[') || r.starts_with('.'))
                })
        };
        assert_eq!(
            resolve(
                "Count > 16#10 AND NOT GlobalFlag OR Values[1] < T#5s",
                Some("MainInstance"),
                &known
            ),
            "MainInstance.Count > 16#10 AND NOT GlobalFlag OR MainInstance.Values[1] < T#5s"
        );
        assert_eq!(
            resolve("Other.Count = 1.5", Some("MainInstance"), &known),
            "Other.Count = 1.5"
        );
        assert_eq!(resolve("Count > 1", None, &known), "Count > 1");
        let when = When {
            condition: "Count >".into(),
            hits: 0,
        };
        assert!(when.problem().is_some());
        assert!(When::default().is_plain());
    }
}
