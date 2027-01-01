//! Ladder editor: ordered Boolean rungs, parallel branches, timers and counters.
use crate::diagram_tools::{Tool, Tools};
use eframe::egui::{self, Color32, Pos2, Sense, Stroke, Vec2};
pub use procerion_codegen::ladder::*;
#[derive(Clone, Copy)]
enum ContactCommand {
    SetClosed(bool),
    SetEdge(Edge),
    Insert { before: bool, closed: bool },
    Move(isize),
    Duplicate,
    Delete,
}
#[derive(Clone, Copy)]
enum BranchCommand {
    Duplicate,
    Move(isize),
    Delete,
}
fn branch_menu(ui: &mut egui::Ui, index: usize, count: usize) -> Option<BranchCommand> {
    let mut action = None;
    for (label, enabled, command) in [
        (crate::i18n::tr("Duplicate branch"), count < 16, BranchCommand::Duplicate),
        (crate::i18n::tr("Move branch up"), index > 0, BranchCommand::Move(-1)),
        (
            crate::i18n::tr("Move branch down"),
            index + 1 < count,
            BranchCommand::Move(1),
        ),
        (crate::i18n::tr("Remove branch"), count > 1, BranchCommand::Delete),
    ] {
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            action = Some(command);
            procerion_ui::menu::close(ui);
        }
    }
    action
}
/// A small "?" that opens the help page for a standard block.
fn help_button(ui: &mut egui::Ui, word: &str) {
    let response = ui.small_button("?");
    if crate::help_view::hover(response, word).clicked() {
        crate::help_view::request(ui.ctx(), word);
    }
}
/// The extra room between two function block boxes in series.
const BOX_GAP: f32 = 50.;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
enum InspectorPart {
    #[default]
    Network,
    Contact,
    Coil,
    Counter,
    Timer,
    Comparison,
    /// A function block of the project (Studio 0.999.211).
    Block,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BindingTarget {
    /// A function block box, by its place in the network.
    Block(usize),
    Coil,
    Contact { branch: usize, index: usize },
    Counter,
    Timer,
    ComparisonLeft,
    ComparisonRight,
}
impl BindingTarget {
    fn part(self) -> InspectorPart {
        match self {
            Self::Contact { .. } => InspectorPart::Contact,
            Self::Coil => InspectorPart::Coil,
            Self::Counter => InspectorPart::Counter,
            Self::Timer => InspectorPart::Timer,
            Self::Block(_) => InspectorPart::Block,
            Self::ComparisonLeft | Self::ComparisonRight => InspectorPart::Comparison,
        }
    }
    fn request_focus(self, ctx: &egui::Context, editor: egui::Id, network: usize) {
        if let Self::Block(position) = self {
            ctx.data_mut(|data| data.insert_temp(editor.with("ladder-box"), position));
        }
        let input = match self {
            Self::ComparisonLeft => Some(0usize),
            Self::ComparisonRight => Some(1usize),
            _ => None,
        };
        if let Some(input) = input {
            ctx.data_mut(|data| {
                data.insert_temp(editor.with("ladder-comparison-focus"), (network, input))
            });
        }
    }
    fn selection(self, network: usize) -> (usize, usize, Option<usize>) {
        match self {
            Self::Contact { branch, index } => (network, branch, Some(index)),
            Self::Coil
            | Self::Block(_)
            | Self::Counter
            | Self::Timer
            | Self::ComparisonLeft
            | Self::ComparisonRight => (network, 0, None),
        }
    }
}
/// How the editor checks and shows the variables of a network.
trait RungBindings: Sized {
    fn variable_bindings(
        &self,
        part: InspectorPart,
        branch: usize,
        contact: Option<usize>,
    ) -> Vec<String>;
    fn binding_issues(
        &self,
        variables: &std::collections::BTreeMap<String, String>,
    ) -> Vec<(BindingTarget, String)>;
    fn binding_target(
        &self,
        variables: &std::collections::BTreeMap<String, String>,
    ) -> BindingTarget;
}
impl RungBindings for Rung {
    fn variable_bindings(
        &self,
        part: InspectorPart,
        branch: usize,
        contact: Option<usize>,
    ) -> Vec<String> {
        let mut names = Vec::new();
        if part == InspectorPart::Network {
            names.extend(self.written().map(str::to_owned));
            names.extend(self.contacts().into_iter().map(|contact| contact.variable.clone()));
        } else if part == InspectorPart::Contact {
            if let Some(contact) = contact.and_then(|index| {
                self.branches
                    .get(branch)
                    .and_then(|branch| branch.get(index))
            }) {
                names.push(contact.variable.clone());
                if let Some(counter) = &contact.counter {
                    names.extend(counter.lines().into_iter().map(|(_, value)| value.to_owned()));
                }
                if let Some(block) = &contact.block {
                    names.extend(block.variables());
                }
                names.extend(contact.nested().into_iter().map(|(_, inner)| inner.variable.clone()));
            }
        } else if part == InspectorPart::Coil {
            names.extend(self.written().map(str::to_owned));
        }
        if matches!(part, InspectorPart::Network | InspectorPart::Counter) {
            if let Some(counter) = &self.counter {
                names.extend([counter.control.clone(), counter.value.clone()]);
                if counter.kind == CounterKind::Ctud {
                    names.extend([counter.down.clone(), counter.load.clone()]);
                }
            }
        }
        if matches!(part, InspectorPart::Network | InspectorPart::Timer) {
            if let Some(timer) = &self.timer {
                names.push(timer.elapsed.clone());
            }
        }
        if matches!(part, InspectorPart::Network | InspectorPart::Block) {
            for block in if part == InspectorPart::Network { self.all_boxes().collect::<Vec<_>>() } else { self.boxes().collect() } {
                names.extend(block.variables());
            }
        }
        if matches!(part, InspectorPart::Network | InspectorPart::Comparison) {
            if let Some(comparison) = &self.comparison {
                names.extend([comparison.left.clone(), comparison.right.clone()]);
            }
        }
        let mut unique = std::collections::BTreeMap::new();
        for name in names {
            let name = name.trim();
            if !name.is_empty()
                && name.parse::<i64>().is_err()
                && !name.eq_ignore_ascii_case("TRUE")
                && !name.eq_ignore_ascii_case("FALSE")
            {
                unique
                    .entry(name.to_lowercase())
                    .or_insert_with(|| name.to_owned());
            }
        }
        unique.into_values().collect()
    }
    fn binding_issues(
        &self,
        variables: &std::collections::BTreeMap<String, String>,
    ) -> Vec<(BindingTarget, String)> {
        let mut issues = Vec::new();
        let mut check = |target, label: String, mode: BindingMode, value: &str| {
            if let Some(error) = mode.error(variables, value) {
                issues.push((target, format!("{label}: {error}")));
            }
        };
        if self.coil.writes() {
            check(
                BindingTarget::Coil,
                crate::i18n::tr("Coil").to_owned(),
                BindingMode::RequiredBool,
                &self.output,
            );
        }
        for (number, coil) in self.coils.iter().enumerate() {
            check(
                BindingTarget::Coil,
                crate::i18n::format("Coil {}", &[&(number + 2).to_string()]),
                BindingMode::RequiredBool,
                &coil.output,
            );
        }
        for (branch, contacts) in self.branches.iter().enumerate() {
            for (index, contact) in contacts.iter().enumerate() {
                let target = BindingTarget::Contact { branch, index };
                let place = || crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()]);
                if let Some(counter) = &contact.counter {
                    for (pin, value) in counter.lines() {
                        check(target, format!("{} · {} {pin}", place(), counter.kind.label()), if pin == "CV" { BindingMode::OptionalInt } else { BindingMode::Control }, value);
                    }
                }
                if contact.is_box() {
                    continue;
                }
                check(
                    BindingTarget::Contact { branch, index },
                    crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()]),
                    BindingMode::RequiredBool,
                    &contact.variable,
                );
                // A contact in a nested parallel branch is shown at the contact it goes round.
                for (place, inner) in contact.nested() {
                    check(
                        BindingTarget::Contact { branch, index },
                        crate::i18n::format("Branch {} · Contact {} · {}", &[&(branch + 1).to_string(), &(index + 1).to_string(), &place.to_string()]),
                        BindingMode::RequiredBool,
                        &inner.variable,
                    );
                }
            }
        }
        if let Some(comparison) = &self.comparison {
            check(
                BindingTarget::ComparisonLeft,
                crate::i18n::tr("Comparison IN1").to_owned(),
                BindingMode::IntOperand,
                &comparison.left,
            );
            check(
                BindingTarget::ComparisonRight,
                crate::i18n::tr("Comparison IN2").to_owned(),
                BindingMode::IntOperand,
                &comparison.right,
            );
        }
        if let Some(counter) = &self.counter {
            check(
                BindingTarget::Counter,
                if counter.kind == CounterKind::Ctd { crate::i18n::tr("Counter LD") } else { crate::i18n::tr("Counter R") }.to_owned(),
                BindingMode::Control,
                &counter.control,
            );
            check(
                BindingTarget::Counter,
                crate::i18n::tr("Counter CV").to_owned(),
                BindingMode::OptionalInt,
                &counter.value,
            );
            if counter.kind == CounterKind::Ctud {
                check(
                    BindingTarget::Counter,
                    crate::i18n::tr("Counter CD").to_owned(),
                    BindingMode::Control,
                    &counter.down,
                );
                check(
                    BindingTarget::Counter,
                    crate::i18n::tr("Counter LD").to_owned(),
                    BindingMode::Control,
                    &counter.load,
                );
            }
        }
        if let Some(timer) = &self.timer {
            check(
                BindingTarget::Timer,
                crate::i18n::tr("Timer ET").to_owned(),
                BindingMode::OptionalTime,
                &timer.elapsed,
            );
        }
        // Each box against its values and, when the block is known, its interface.
        let in_network = self.boxes().enumerate().map(|(position, block)| (BindingTarget::Block(position), crate::i18n::format("Function block {} {}", &[&(position + 1).to_string(), block.type_name.trim()]), block));
        let in_branches = self.branch_boxes().map(|(branch, index, block)| (BindingTarget::Contact { branch, index }, format!("{} · {}", crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()]), block.type_name.trim()), block));
        for (target, label, block) in in_branches.chain(in_network) {
            let mut problems = Vec::new();
            if let Err(error) = block.check(variables) {
                problems.push(error);
            }
            match crate::ladder_blocks::find(&block.type_name) {
                Some(interface) => problems.extend(crate::ladder_blocks::pin_problems(block, &interface, variables)),
                None => problems.push(crate::i18n::tr("the function block is not in the project").into()),
            }
            issues.extend(problems.into_iter().map(|problem| (target, format!("{label}: {problem}"))));
        }
        issues
    }
    fn binding_target(
        &self,
        variables: &std::collections::BTreeMap<String, String>,
    ) -> BindingTarget {
        // Match generation order: coil, contacts in branch order, then counter inputs/CV.
        if self.written().any(|output| binding_name(variables, output, "BOOL").is_none()) {
            return BindingTarget::Coil;
        }
        for (branch, contacts) in self.branches.iter().enumerate() {
            for (index, contact) in contacts.iter().enumerate() {
                if contact.block.as_ref().is_some_and(|block| block.check(variables).is_err() || crate::ladder_blocks::find(&block.type_name).is_none())
                    || contact.counter.as_ref().is_some_and(|counter| counter.lines().into_iter().any(|(pin, value)| (if pin == "CV" { BindingMode::OptionalInt } else { BindingMode::Control }).error(variables, value).is_some()))
                {
                    return BindingTarget::Contact { branch, index };
                }
                if contact.is_box() {
                    continue;
                }
                if binding_name(variables, &contact.variable, "BOOL").is_none()
                    || contact.nested().iter().any(|(_, inner)| binding_name(variables, &inner.variable, "BOOL").is_none())
                {
                    return BindingTarget::Contact { branch, index };
                }
            }
        }
        if let Some(comparison) = &self.comparison {
            if int_operand(variables, &comparison.left).is_err() {
                return BindingTarget::ComparisonLeft;
            }
            if int_operand(variables, &comparison.right).is_err() {
                return BindingTarget::ComparisonRight;
            }
        }
        if self.counter.as_ref().is_some_and(|counter| {
            BindingMode::Control
                .error(variables, &counter.control)
                .is_some()
                || BindingMode::OptionalInt
                    .error(variables, &counter.value)
                    .is_some()
                || (counter.kind == CounterKind::Ctud
                    && (BindingMode::Control
                        .error(variables, &counter.down)
                        .is_some()
                        || BindingMode::Control
                            .error(variables, &counter.load)
                            .is_some()))
        }) {
            BindingTarget::Counter
        } else {
            BindingTarget::Timer
        }
    }
}
const SEARCH_LIMIT: usize = 200;
#[derive(Clone, Debug, PartialEq, Eq)]
struct SearchHit {
    network: usize,
    branch: usize,
    contact: Option<usize>,
    part: InspectorPart,
    label: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct SearchFilter {
    part: Option<InspectorPart>,
    include_disabled: bool,
    exact_binding: bool,
}
impl Default for SearchFilter {
    fn default() -> Self {
        Self {
            part: None,
            include_disabled: true,
            exact_binding: false,
        }
    }
}
impl SearchFilter {
    fn label(self) -> &'static str {
        match self.part {
            None => crate::i18n::tr("All elements"),
            Some(InspectorPart::Network) => crate::i18n::tr("Networks"),
            Some(InspectorPart::Contact) => crate::i18n::tr("Contacts"),
            Some(InspectorPart::Coil) => crate::i18n::tr("Coils"),
            Some(InspectorPart::Counter) => crate::i18n::tr("Counters"),
            Some(InspectorPart::Timer) => crate::i18n::tr("Timers"),
            Some(InspectorPart::Comparison) => crate::i18n::tr("Comparisons"),
            Some(InspectorPart::Block) => crate::i18n::tr("Function blocks"),
        }
    }
}
#[derive(Clone, Default)]
struct SearchState {
    open: bool,
    query: String,
    focus: bool,
    selected: usize,
    last_query: String,
    last_hits: Vec<SearchHit>,
    filter: SearchFilter,
    last_filter: SearchFilter,
}
impl SearchState {
    fn sync(&mut self, hits: &[SearchHit]) -> bool {
        let changed = self.last_query != self.query
            || self.last_hits != hits
            || self.last_filter != self.filter;
        if changed {
            self.selected = 0;
            self.last_query = self.query.clone();
            self.last_hits = hits.to_vec();
            self.last_filter = self.filter;
        }
        self.selected = self.selected.min(hits.len().saturating_sub(1));
        changed
    }
    fn move_selection(&mut self, delta: isize, count: usize) {
        self.selected = self
            .selected
            .saturating_add_signed(delta)
            .min(count.saturating_sub(1));
    }
}
/// View-only folding follows matching networks when their order changes.
#[derive(Clone, Default)]
struct NetworkFolds {
    observed: Vec<Rung>,
    collapsed: std::collections::BTreeSet<usize>,
}
impl NetworkFolds {
    fn reconcile(&mut self, networks: &[Rung]) {
        if self.observed == networks {
            return;
        }
        let mut used = std::collections::BTreeSet::new();
        let mut mapping = vec![None; networks.len()];
        for (index, network) in networks.iter().enumerate() {
            if let Some(previous) = self
                .observed
                .iter()
                .enumerate()
                .find_map(|(previous, old)| {
                    (!used.contains(&previous) && old == network).then_some(previous)
                })
            {
                mapping[index] = Some(previous);
                used.insert(previous);
            }
        }
        // Preserve a fold while an existing network's name or content is edited.
        if networks.len() == self.observed.len() {
            for (index, previous) in mapping.iter_mut().enumerate() {
                if previous.is_none() && !used.contains(&index) {
                    *previous = Some(index);
                    used.insert(index);
                }
            }
        }
        self.collapsed = mapping
            .iter()
            .enumerate()
            .filter_map(|(index, previous)| {
                previous
                    .filter(|previous| self.collapsed.contains(previous))
                    .map(|_| index)
            })
            .collect();
        self.observed = networks.to_vec();
    }
    fn set_all(&mut self, collapsed: bool) {
        self.collapsed = if collapsed {
            (0..self.observed.len()).collect()
        } else {
            Default::default()
        };
    }
    fn toggle(&mut self, index: usize) {
        if index < self.observed.len() && !self.collapsed.remove(&index) {
            self.collapsed.insert(index);
        }
    }
    fn reveal(&mut self, index: usize) {
        self.collapsed.remove(&index);
    }
}
#[derive(Clone, Default)]
struct RebindState {
    open: bool,
    source: String,
    destination: String,
    include_disabled: bool,
}
#[derive(Debug, PartialEq, Eq)]
struct RebindHit {
    network: usize,
    field: String,
    target: BindingTarget,
}
#[derive(Clone)]
struct NetworkDrag {
    scope: egui::Id,
    source: usize,
    snapshot: Document,
}
#[derive(Clone)]
struct ContactDrag {
    scope: egui::Id,
    source: LadderSelection,
    snapshot: Document,
}
#[derive(Clone)]
struct PaletteContactDrag {
    scope: egui::Id,
    contact: Contact,
}
#[derive(Clone)]
struct PaletteStageDrag {
    scope: egui::Id,
    action: PaletteAction,
}
#[derive(Clone)]
struct PaletteNetworkDrag {
    scope: egui::Id,
}
/// App-local clipboard: declarations and runtime state are deliberately excluded.
#[derive(Clone)]
struct NetworkClipboard {
    rung: Rung,
    schema: u32,
}
#[derive(Clone, Default)]
struct ContactHoverExpand {
    target: Option<(usize, f64)>,
}
impl ContactHoverExpand {
    fn update(&mut self, target: Option<usize>, now: f64) -> Option<usize> {
        let Some(index) = target.filter(|_| now.is_finite()) else {
            self.target = None;
            return None;
        };
        match self.target {
            Some((previous, start)) if previous == index && now >= start => {
                if now - start >= 0.65 {
                    self.target = None;
                    Some(index)
                } else {
                    None
                }
            }
            _ => {
                self.target = Some((index, now));
                None
            }
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum ContactDropFeedback {
    #[default]
    Outside,
    Ready {
        network: usize,
        branch: usize,
        slot: usize,
    },
    Full,
    Unchanged,
    Changed,
    Expand,
}
impl ContactDropFeedback {
    fn text(self) -> String {
        match self {
            Self::Outside => crate::i18n::tr("Place over a branch · Esc to cancel").into(),
            Self::Ready {
                network,
                branch,
                slot,
            } => crate::i18n::format(
                "Network {} · B{} · Position {}",
                &[
                    &(network + 1).to_string(),
                    &(branch + 1).to_string(),
                    &(slot + 1).to_string(),
                ],
            ),
            Self::Full => crate::i18n::tr("Branch full · Maximum 32 contacts").into(),
            Self::Unchanged => crate::i18n::tr("Same position · No change").into(),
            Self::Changed => crate::i18n::tr("Diagram changed · Start a new drag").into(),
            Self::Expand => crate::i18n::tr("Hold here to expand network").into(),
        }
    }
}
fn contact_drop_feedback(
    source: LadderSelection,
    target: (usize, usize),
    slot: usize,
    len: usize,
    copy: bool,
) -> ContactDropFeedback {
    let same = (source.0, source.1) == target;
    if len >= 32 && (copy || !same) {
        return ContactDropFeedback::Full;
    }
    if !copy
        && same
        && source
            .2
            .is_some_and(|index| slot == index || slot == index + 1)
    {
        return ContactDropFeedback::Unchanged;
    }
    ContactDropFeedback::Ready {
        network: target.0,
        branch: target.1,
        slot: slot - usize::from(!copy && same && source.2.is_some_and(|index| index < slot)),
    }
}
/// Scroll only inside the canvas; speed increases towards its edges.
fn contact_drag_scroll(viewport: egui::Rect, pointer: Pos2, dt: f32) -> Vec2 {
    if !viewport.contains(pointer) || !dt.is_finite() {
        return Vec2::ZERO;
    }
    let axis = |position: f32, min: f32, max: f32| {
        let margin = 36_f32.min((max - min) * 0.25);
        if margin <= 0. {
            return 0.;
        }
        if position < min + margin {
            (min + margin - position) / margin
        } else if position > max - margin {
            -(position - (max - margin)) / margin
        } else {
            0.
        }
    };
    Vec2::new(
        axis(pointer.x, viewport.left(), viewport.right()),
        axis(pointer.y, viewport.top(), viewport.bottom()),
    ) * 420.
        * dt.clamp(0., 0.05)
}
fn branch_clipboard_id() -> egui::Id {
    egui::Id::unique("procerion-ladder-branch-clipboard")
}
fn branch_clipboard_menu(
    ui: &mut egui::Ui,
    editable: bool,
    source: Option<&Branch>,
    clipboard: &mut Option<Branch>,
    can_paste: bool,
) -> bool {
    if ui
        .add_enabled(source.is_some(), egui::Button::new(crate::i18n::tr("Copy selected branch")))
        .clicked()
    {
        *clipboard = source.cloned();
        procerion_ui::menu::close(ui);
    }
    let paste = ui
        .add_enabled(
            editable && can_paste && clipboard.is_some(),
            egui::Button::new(crate::i18n::tr("Paste branch after selected")),
        )
        .clicked();
    if paste {
        procerion_ui::menu::close(ui);
    }
    if let Some(branch) = clipboard {
        ui.weak(crate::i18n::format("Branch clipboard: {} contacts", &[&branch.len().to_string()]));
    }
    ui.weak(crate::i18n::tr("Copies contacts and bindings. The shared coil, blocks and declarations stay in their network."));
    paste
}
fn contact_clipboard_id() -> egui::Id {
    egui::Id::unique("procerion-ladder-contact-clipboard")
}
fn network_clipboard_id() -> egui::Id {
    egui::Id::unique("procerion-ladder-network-clipboard")
}
/// Cached local binding checks; this does not replace compiler diagnostics.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
struct BindingReport {
    global: Option<String>,
    networks: Vec<Option<String>>,
    targets: Vec<Option<BindingTarget>>,
    all: Vec<Vec<(BindingTarget, String)>>,
}
impl BindingReport {
    fn marks(&self, network: usize, target: BindingTarget) -> bool {
        self.all
            .get(network)
            .is_some_and(|issues| issues.iter().any(|(found, _)| *found == target))
    }
    #[cfg(test)]
    fn issues(&self) -> Vec<(usize, BindingTarget)> {
        if self.global.is_some() {
            return vec![];
        }
        self.networks
            .iter()
            .enumerate()
            .filter_map(|(index, error)| {
                error.as_ref()?;
                self.targets
                    .get(index)
                    .copied()
                    .flatten()
                    .map(|target| (index, target))
            })
            .collect()
    }

    #[cfg(test)]
    fn adjacent_issue(&self, selected: usize, forward: bool) -> Option<(usize, BindingTarget)> {
        let issues = self.issues();
        if forward {
            issues
                .iter()
                .find(|(index, _)| *index > selected)
                .or_else(|| issues.first())
                .copied()
        } else {
            issues
                .iter()
                .rev()
                .find(|(index, _)| *index < selected)
                .or_else(|| issues.last())
                .copied()
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LocalIssue {
    pub(crate) message: String,
    network: Option<usize>,
    target: Option<BindingTarget>,
    declaration_error: bool,
}
impl LocalIssue {
    pub(crate) fn source(&self, name: &str) -> String {
        let Some(network) = self.network else {
            return format!(
                "{name} · {}",
                if self.declaration_error {
                    crate::i18n::tr("Declarations")
                } else {
                    crate::i18n::tr("Structure")
                }
            );
        };
        let element = match self.target {
            Some(BindingTarget::Contact { branch, index }) => {
                crate::i18n::format("B{} · Contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()])
            }
            Some(BindingTarget::Coil) => crate::i18n::tr("Coil").to_owned(),
            Some(BindingTarget::Block(position)) => crate::i18n::format("Function block {}", &[&(position + 1).to_string()]),
            Some(BindingTarget::Counter) => crate::i18n::tr("Counter").to_owned(),
            Some(BindingTarget::Timer) => crate::i18n::tr("Timer").to_owned(),
            Some(BindingTarget::ComparisonLeft) => crate::i18n::tr("Comparison IN1").to_owned(),
            Some(BindingTarget::ComparisonRight) => crate::i18n::tr("Comparison IN2").to_owned(),
            None => crate::i18n::tr("Network").to_owned(),
        };
        crate::i18n::format("{} · Network {} · {}", &[name, &(network + 1).to_string(), &element])
    }
}
#[derive(Clone, Default)]
struct BindingCache {
    document: Option<Document>,
    declarations: String,
    /// The language the messages were made in.
    language: usize,
    /// The project's structures, whose members a contact can name.
    structures: u64,
    report: BindingReport,
}
impl BindingCache {
    fn refresh(&mut self, document: &Document, declarations: &str) -> bool {
        let structures = procerion_codegen::structures::version();
        if self.document.as_ref() == Some(document) && self.declarations == declarations && self.language == crate::i18n::index() && self.structures == structures {
            return false;
        }
        self.report = document.binding_report(declarations);
        self.document = Some(document.clone());
        self.declarations = declarations.into();
        self.language = crate::i18n::index();
        self.structures = structures;
        true
    }
}
/// Per-editor history. Selection and UI state are deliberately excluded.
#[derive(Default)]
pub struct History {
    undo: Vec<Document>,
    redo: Vec<Document>,
    pending: Option<(Document, egui::Id)>,
}
impl History {
    fn push(&mut self, document: Document) {
        self.undo.push(document);
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
    }
    fn flush(&mut self, current: &Document) {
        if let Some((document, _)) = self.pending.take() {
            if document != *current {
                self.push(document);
            }
        }
    }
    fn observe(&mut self, before: Document, after: &Document, editing: Option<egui::Id>) {
        if self
            .pending
            .as_ref()
            .is_some_and(|(_, id)| Some(*id) != editing)
        {
            self.flush(&before);
        }
        if before == *after {
            return;
        }
        self.redo.clear();
        if let Some(id) = editing {
            if self.pending.is_none() {
                self.pending = Some((before, id));
            }
        } else {
            self.push(before);
        }
    }
    fn can_undo(&self, current: &Document) -> bool {
        !self.undo.is_empty()
            || self
                .pending
                .as_ref()
                .is_some_and(|(document, _)| document != current)
    }
    fn undo(&mut self, document: &mut Document) -> bool {
        self.flush(document);
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(document, previous));
            true
        } else {
            false
        }
    }
    fn redo(&mut self, document: &mut Document) -> bool {
        self.flush(document);
        if let Some(next) = self.redo.pop() {
            let previous = std::mem::replace(document, next);
            self.push(previous);
            true
        } else {
            false
        }
    }
}
/// What the editor does with a Ladder document (the model is in procerion-codegen).
pub(crate) trait LadderEditor: Sized {
    fn local_issues(
        &self,
        ctx: &egui::Context,
        editor: egui::Id,
        declarations: &str,
    ) -> Vec<LocalIssue>;
    fn reveal_local_issue(
        &self,
        ctx: &egui::Context,
        editor: egui::Id,
        declarations: &str,
        issue: &LocalIssue,
    ) -> bool;
    fn diagnostic_network(
        &self,
        name: &str,
        declarations: &str,
        issue: &crate::build_diagnostics::Diagnostic,
    ) -> Option<usize>;
    fn show_network_variables(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &mut String,
        history: &mut History,
        editor: egui::Id,
    );
    fn show_properties(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        history: &mut History,
        editor_id: egui::Id,
    );
    #[cfg(test)]
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        name: &str,
        history: &mut History,
    );
    fn show_with_id(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        name: &str,
        history: &mut History,
        editor_id: egui::Id,
    );
}
impl LadderEditor for Document {
    fn local_issues(
        &self,
        ctx: &egui::Context,
        editor: egui::Id,
        declarations: &str,
    ) -> Vec<LocalIssue> {
        let report = ctx.data_mut(|data| {
            let cache =
                data.get_temp_mut_or_default::<BindingCache>(editor.with("ladder-binding-checks"));
            cache.refresh(self, declarations);
            cache.report.clone()
        });
        if let Some(message) = report.global {
            return vec![LocalIssue {
                message,
                network: None,
                target: None,
                declaration_error: self.validate().is_ok(),
            }];
        }
        report
            .all
            .into_iter()
            .enumerate()
            .flat_map(|(network, issues)| {
                issues.into_iter().map(move |(target, message)| LocalIssue {
                    message: crate::i18n::format("Network {} · {}", &[&(network + 1).to_string(), &message.to_string()]),
                    network: Some(network),
                    target: Some(target),
                    declaration_error: false,
                })
            })
            .collect()
    }
    fn reveal_local_issue(
        &self,
        ctx: &egui::Context,
        editor: egui::Id,
        declarations: &str,
        issue: &LocalIssue,
    ) -> bool {
        if !self.local_issues(ctx, editor, declarations).contains(issue) {
            return false;
        }
        if let Some(network) = issue.network {
            let target = issue.target.unwrap_or(BindingTarget::Coil);
            target.request_focus(ctx, editor, network);
            ctx.data_mut(|data| {
                data.insert_temp(editor.with("ladder-selection"), target.selection(network));
                data.insert_temp(editor.with("ladder-part"), target.part());
                data.insert_temp(editor.with("ladder-scroll"), network);
                data.insert_temp(editor.with("ladder-open-properties"), true);
            });
        } else if issue.declaration_error {
            ctx.data_mut(|data| data.insert_temp(editor.with("ladder-declaration-dialog"), true));
        } else {
            ctx.data_mut(|data| data.insert_temp(editor.with("ladder-open-properties"), true));
        }
        if let Some(focus) = ctx.memory(|memory| memory.focused()) {
            ctx.memory_mut(|memory| memory.surrender_focus(focus));
        }
        true
    }
    fn diagnostic_network(
        &self,
        name: &str,
        declarations: &str,
        issue: &crate::build_diagnostics::Diagnostic,
    ) -> Option<usize> {
        let source = self.compile(name, declarations).ok()?;
        crate::build_diagnostics::range(&source, issue)?;
        let line = source.lines().nth(issue.line.checked_sub(1)?)?;
        if line != issue.code_line {
            return None;
        }
        let mut network = None;
        for text in source.lines().take(issue.line) {
            if let Some(number) = text
                .strip_prefix("(* Ladder network ")
                .and_then(|text| text.strip_suffix(" *)"))
                .and_then(|number| number.parse::<usize>().ok())
            {
                network = number.checked_sub(1);
            }
        }
        if line == "END_PROGRAM" {
            return None;
        }
        network.filter(|index| self.rungs.get(*index).is_some_and(|rung| rung.enabled))
    }
    fn show_network_variables(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &mut String,
        history: &mut History,
        editor: egui::Id,
    ) {
        let before = self.clone();
        crate::ladder_variables::show(ui, editor, self, declarations, editable);
        if editable {
            history.observe(before, self, ui.memory(|memory| memory.focused()));
        }
    }
    fn show_properties(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        history: &mut History,
        editor_id: egui::Id,
    ) {
        let selected_id = editor_id.with("ladder-selection");
        let mut selection = ui
            .ctx()
            .data_mut(|data| data.get_temp::<(usize, usize, Option<usize>)>(selected_id))
            .unwrap_or((0, 0, None));
        let mut part = ui
            .ctx()
            .data_mut(|data| data.get_temp::<InspectorPart>(editor_id.with("ladder-part")))
            .unwrap_or_default();
        if selection.2.is_none() && part == InspectorPart::Contact {
            part = InspectorPart::Network;
        }
        let comparison_focus = ui.ctx().data_mut(|data| {
            data.remove_temp::<(usize, usize)>(editor_id.with("ladder-comparison-focus"))
        });
        let before = self.clone();
        let mut editing = None;
        let mut contact_action = None;
        ui.strong(match (selection.2, part) {
            (Some(index), _) => match self.rungs.get(selection.0).and_then(|rung| rung.branches.get(selection.1)?.get(index)) {
                Some(contact) if contact.is_box() => crate::i18n::tr("In a branch"),
                _ => crate::i18n::tr("Contact"),
            },
            (_, InspectorPart::Counter) => crate::i18n::tr("Counter"),
            (_, InspectorPart::Timer) => crate::i18n::tr("Timer"),
            (_, InspectorPart::Block) => crate::i18n::tr("Function block"),
            (_, InspectorPart::Comparison) => crate::i18n::tr("INT comparison"),
            (_, InspectorPart::Coil) => crate::i18n::tr("Output coil"),
            _ => crate::i18n::tr("Ladder network"),
        });
        if !editable {
            ui.weak(crate::i18n::tr("Read-only target profile"));
        }
        if let Some(rung) = self.rungs.get_mut(selection.0) {
            ui.label(crate::i18n::format(
                "Selected: network {} · branch {}",
                &[&(selection.0 + 1).to_string(), &(selection.1 + 1).to_string()],
            ));
            ui.weak(&rung.name);
            let branch_box = selection.2.and_then(|index| rung.branches.get(selection.1)?.get(index)).is_some_and(Contact::is_box);
            let bindings = rung.variable_bindings(
                if selection.2.is_some() {
                    InspectorPart::Contact
                } else {
                    part
                },
                selection.1,
                selection.2,
            );
            if !branch_box || !bindings.is_empty() {
            ui.add_enabled_ui(!bindings.is_empty(),|ui| {
                procerion_ui::menu::button(ui, crate::i18n::tr("Find variable usages"),|ui| {
                    for variable in &bindings {
                        if ui.button(crate::i18n::format("{} (exact)", &[&variable.to_string()])).clicked() {
                            ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-search"),SearchState {open:true,focus:true,query:variable.clone(),filter:SearchFilter {exact_binding:true,..Default::default()},..Default::default()}));
                            procerion_ui::menu::close(ui);
                        }
                    }
                }).response.on_hover_text(crate::i18n::tr("Find exact bindings in this Ladder object, including contacts, coils, counters and timers."));
            });
            ui.add_enabled_ui(editable && !bindings.is_empty(), |ui| {
                procerion_ui::menu::button(ui, crate::i18n::tr("Rebind variable"),|ui| {
                    for variable in &bindings {
                        if ui.button(crate::i18n::format("Replace {}…", &[&variable.to_string()])).clicked() {
                            ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-rebind"),RebindState {open:true,source:variable.clone(),include_disabled:true,..Default::default()}));
                            procerion_ui::menu::close(ui);
                        }
                    }
                }).response.on_hover_text(crate::i18n::tr("Replace exact bindings throughout this Ladder object, with a preview and type checks."));
            });
            }

            if selection.2.is_none() {
                ui.horizontal_wrapped(|ui| {
                    for (value, label) in [
                        (InspectorPart::Network, crate::i18n::tr("Network")),
                        (InspectorPart::Coil, crate::i18n::tr("Coil")),
                        (InspectorPart::Counter, crate::i18n::tr("Counter")),
                        (InspectorPart::Timer, crate::i18n::tr("Timer")),
                        (InspectorPart::Block, crate::i18n::tr("Block")),
                        (InspectorPart::Comparison, crate::i18n::tr("Compare")),
                    ] {
                        ui.selectable_value(&mut part, value, label);
                    }
                });
            }
            ui.separator();
            ui.add_enabled_ui(editable, |ui| {
                    if part==InspectorPart::Network && selection.2.is_none() {
                        ui.label(crate::i18n::tr("Network name"));
                        let response=ui.add(crate::theme::field(&mut rung.name).desired_width(f32::INFINITY));
                        if response.has_focus() {editing=Some(response.id);}
                        ui.checkbox(&mut rung.enabled,crate::i18n::tr("Enabled for generation"));
                        ui.label(crate::i18n::tr("Label (where a jump goes)"));
                        let response=ui.add(crate::theme::field(&mut rung.label).desired_width(f32::INFINITY).char_limit(64).hint_text(crate::theme::hint(crate::i18n::tr("None"))));
                        if response.has_focus() {editing=Some(response.id);}
                        ui.label(crate::i18n::tr("Comment"));
                        let response=ui.add(egui::TextEdit::multiline(&mut rung.comment).desired_width(f32::INFINITY).desired_rows(3).char_limit(4096).hint_text(crate::theme::hint(crate::i18n::tr("Purpose, conditions and operating notes…"))));
                        if response.has_focus() {editing=Some(response.id);}
                        ui.separator();
                    }
                    if selection.2.is_none() && matches!(part,InspectorPart::Network|InspectorPart::Comparison) {
                        let mut enabled=rung.comparison.is_some();
                        if ui.checkbox(&mut enabled,crate::i18n::tr("INT comparison before counter/timer/coil")).changed() {rung.comparison=enabled.then(Comparison::default);}
                        if let Some(comparison)=&mut rung.comparison {
                            egui::ComboBox::from_id_salt("comparison-operator").selected_text(comparison.operator.symbol()).show_ui(ui,|ui| {
                                for operator in [CompareOp::Eq,CompareOp::Ne,CompareOp::Lt,CompareOp::Le,CompareOp::Gt,CompareOp::Ge] {ui.selectable_value(&mut comparison.operator,operator,operator.symbol());}
                            });
                            editing=binding_field_with_focus(ui,crate::i18n::tr("IN1 (INT variable or integer)"),&mut comparison.left,declarations,BindingMode::IntOperand,comparison_focus==Some((selection.0,0))).or(editing);
                            editing=binding_field_with_focus(ui,crate::i18n::tr("IN2 (INT variable or integer)"),&mut comparison.right,declarations,BindingMode::IntOperand,comparison_focus==Some((selection.0,1))).or(editing);
                            crate::theme::note(ui, crate::i18n::tr("Contact branches AND comparison form the input to the counter, timer or coil."));
                            crate::theme::note(ui, crate::i18n::tr("Examples: Measured, -15, INT#100 (16-bit decimal)."));
                        }
                        ui.separator();
                    }
                    // The contacts after the selected one, which its parallel branches may go round.
                    let room = rung.branches.get(selection.1).map_or(0, |branch| branch.len().saturating_sub(selection.2.unwrap_or(0) + 1));
                    if let Some(contact) = selection.2.and_then(|index| {
                        rung.branches
                            .get_mut(selection.1)
                            .and_then(|branch| branch.get_mut(index))
                    }) {
                        if let Some(timer) = &mut contact.timer {
                            ui.strong(crate::i18n::tr("Timer"));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(crate::i18n::tr("Type"));
                                egui::ComboBox::from_id_salt("branch-timer-kind").selected_text(timer.kind.label()).show_ui(ui, |ui| {
                                    for kind in [TimerKind::Ton, TimerKind::Tof, TimerKind::Tp] {
                                        crate::help_view::hover(ui.selectable_value(&mut timer.kind, kind, kind.label()), kind.label());
                                    }
                                });
                                help_button(ui, timer.kind.label());
                                ui.label("PT");
                                let response = ui.add(egui::DragValue::new(&mut timer.preset_ms).range(1..=3_600_000).suffix(" ms"));
                                if response.dragged() || response.has_focus() { editing = Some(response.id); }
                            });
                            crate::theme::note(ui, crate::i18n::tr("The contacts to the left in this branch start it, and its output goes on to the right."));
                        } else if let Some(counter) = &mut contact.counter {
                            ui.strong(crate::i18n::tr("Counter"));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(crate::i18n::tr("Type"));
                                egui::ComboBox::from_id_salt("branch-counter-kind").selected_text(counter.kind.label()).show_ui(ui, |ui| {
                                    for kind in [CounterKind::Ctu, CounterKind::Ctd, CounterKind::Ctud] {
                                        if crate::help_view::hover(ui.selectable_label(counter.kind == kind, kind.label()), kind.label()).clicked() { set_counter_kind(counter, kind); }
                                    }
                                });
                                help_button(ui, counter.kind.label());
                                ui.label("PV");
                                let response = ui.add(egui::DragValue::new(&mut counter.preset).range(1..=32767));
                                if response.dragged() || response.has_focus() { editing = Some(response.id); }
                            });
                            counter_fields(ui, counter, declarations, &mut editing);
                            crate::theme::note(ui, crate::i18n::tr("It counts each time the contacts to the left in this branch turn on, and its output goes on to the right."));
                        } else if let Some(block) = &mut contact.block {
                            ui.strong(crate::i18n::tr("Function block"));
                            ui.horizontal_wrapped(|ui| {
                                ui.label(crate::i18n::tr("Type"));
                                egui::ComboBox::from_id_salt("branch-block-type").selected_text(block.type_name.clone()).show_ui(ui, |ui| {
                                    for interface in crate::ladder_blocks::available() {
                                        let label = if interface.is_function() { format!("{} (FUN)", interface.name) } else { interface.name.clone() };
                                        if ui.selectable_label(interface.name == block.type_name, label).clicked() && interface.name != block.type_name { **block = interface.new_block(); }
                                    }
                                });
                            });
                            editing = crate::ladder_blocks::properties(ui, block, declarations).or(editing);
                            crate::theme::note(ui, crate::i18n::tr("It gets the power from the contacts to the left in this branch, and its output goes on to the right."));
                        } else {
                        editing=binding_field(ui,crate::i18n::tr("Variable (BOOL)"),&mut contact.variable,declarations,BindingMode::RequiredBool).or(editing);
                        ui.separator();
                        parallel_editor(ui, contact, room, 0, declarations, &mut editing);
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            ui.add_enabled(
                                contact.edge == Edge::Level,
                                egui::Checkbox::new(
                                    &mut contact.normally_closed,
                                    crate::i18n::tr("Normally closed"),
                                ),
                            );
                            for (label, edge) in [
                                (crate::i18n::tr("Level"), Edge::Level),
                                (crate::i18n::tr("Rising (P)"), Edge::Rising),
                                (crate::i18n::tr("Falling (N)"), Edge::Falling),
                                (crate::i18n::tr("Falling (N*, initial pulse)"), Edge::FallingInitialPulse),
                            ] {
                                if ui
                                    .selectable_value(&mut contact.edge, edge, label)
                                    .changed()
                                    && edge != Edge::Level
                                {
                                    contact.normally_closed = false;
                                }
                            }
                        });
                        if contact.edge!=Edge::Level { ui.weak(crate::i18n::tr("One-call pulse. Input transitions are sampled even when other contacts block the branch.")); }
                        if contact.edge==Edge::FallingInitialPulse { ui.weak(crate::i18n::tr("N*: first FALSE after cold initialization produces one pulse. Ordinary N waits for a TRUE-to-FALSE transition.")); }
                        }
                        let index = selection.2.unwrap();
                        let branch = &mut rung.branches[selection.1];
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(index > 0, egui::Button::new(crate::i18n::tr("Move left")))
                                .clicked()
                            {
                                selection.2 = branch.move_contact(index, -1);
                            }
                            if ui
                                .add_enabled(
                                    index + 1 < branch.len(),
                                    egui::Button::new(crate::i18n::tr("Move right")),
                                )
                                .clicked()
                            {
                                selection.2 = branch.move_contact(index, 1);
                            }
                        });
                        if ui.add_enabled(branch.len()<32,egui::Button::new(if branch_box {crate::i18n::tr("Duplicate")} else {crate::i18n::tr("Duplicate contact")})).on_hover_text(crate::i18n::tr("Ctrl+D. Copies the variable and contact type; select the copy to change its binding.")).clicked() {
                            contact_action=Some((selection.0,selection.1,selection.2.unwrap(),ContactCommand::Duplicate));
                        }
                        if ui.button(if branch_box {crate::i18n::tr("Delete")} else {crate::i18n::tr("Remove contact")}).clicked() {
                            rung.branches[selection.1].remove(selection.2.unwrap());
                            selection.2 = None;
                        }
                    } else if matches!(part,InspectorPart::Coil|InspectorPart::Network) {
                        ui.strong(crate::i18n::tr("Output coil"));
                        match rung.coil {
                            Coil::Jump => {
                                ui.label(crate::i18n::tr("Jump to the network labelled"));
                                let response=ui.add(crate::theme::field(&mut rung.output).desired_width(f32::INFINITY).hint_text(crate::theme::hint(crate::i18n::tr("Label"))));
                                if response.has_focus() {editing=Some(response.id);}
                            }
                            Coil::Return => { ui.weak(crate::i18n::tr("Skips the rest of the program in this scan when the network conducts.")); }
                            _ => { editing=binding_field(ui,crate::i18n::tr("Variable (BOOL)"),&mut rung.output,declarations,BindingMode::RequiredBool).or(editing); }
                        }
                        ui.horizontal_wrapped(|ui| {
                            for coil in Coil::ALL {
                                ui.selectable_value(&mut rung.coil, coil, crate::i18n::tr(coil.label()));
                            }
                        });
                        ui.separator();
                        ui.strong(crate::i18n::tr("Parallel coils"));
                        let mut remove_coil = None;
                        for (number, coil) in rung.coils.iter_mut().enumerate() {
                            ui.push_id(("parallel-coil", number), |ui| {
                                ui.horizontal(|ui| {
                                    egui::ComboBox::from_id_salt("parallel-coil-kind").selected_text(crate::i18n::tr(coil.coil.label())).show_ui(ui, |ui| {
                                        for kind in Coil::ALL.into_iter().filter(|kind| kind.writes()) {
                                            ui.selectable_value(&mut coil.coil, kind, crate::i18n::tr(kind.label()));
                                        }
                                    });
                                    if ui.small_button("×").on_hover_text(crate::i18n::tr("Remove the coil")).clicked() { remove_coil = Some(number); }
                                });
                                let label = crate::i18n::format("Coil {} (BOOL)", &[&(number + 2).to_string()]);
                                editing = binding_field(ui, &label, &mut coil.output, declarations, BindingMode::RequiredBool).or(editing);
                            });
                        }
                        if let Some(number) = remove_coil { rung.coils.remove(number); }
                        if ui.add_enabled(rung.coils.len() < MAX_PARALLEL_COILS, egui::Button::new(crate::i18n::tr("+ Parallel coil"))).on_hover_text(crate::i18n::tr("Another coil fed by the same power as the first.")).clicked() {
                            rung.coils.push(ParallelCoil { output: String::new(), coil: Coil::Normal });
                        }
                    }
                    if selection.2.is_none() && matches!(part,InspectorPart::Counter|InspectorPart::Network) {
                    ui.separator(); ui.strong(crate::i18n::tr("Counter"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::tr("Type"));
                        let old=rung.counter.as_ref().map(|counter|counter.kind); let mut kind=old;
                        egui::ComboBox::from_id_salt("ladder-counter-kind").selected_text(kind.map_or(crate::i18n::tr("None"),CounterKind::label)).show_ui(ui,|ui| {
                            ui.selectable_value(&mut kind,None,crate::i18n::tr("None"));
                            for counter in [CounterKind::Ctu,CounterKind::Ctd,CounterKind::Ctud] { crate::help_view::hover(ui.selectable_value(&mut kind,Some(counter),counter.label()),counter.label()); }
                        });
                        if let Some(chosen)=kind { help_button(ui,chosen.label()); }
                        if kind!=old {
                            rung.counter=kind.map(|kind|Counter { down:String::new(),load:String::new(),lower_output:false,kind,preset:rung.counter.as_ref().map_or(10,|counter|counter.preset),control:rung.counter.as_ref().map_or(String::new(),|counter|counter.control.clone()),value:rung.counter.as_ref().map_or(String::new(),|counter|counter.value.clone()) }); if rung.counter.is_some() { rung.block=None; rung.more_blocks.clear(); }
                        }
                        if let Some(counter)=&mut rung.counter {
                            ui.label("PV"); let response=ui.add(egui::DragValue::new(&mut counter.preset).range(1..=32767)); if response.dragged()||response.has_focus() { editing=Some(response.id); }
                        }
                    });
                    if let Some(counter)=&mut rung.counter {
                        counter_fields(ui, counter, declarations, &mut editing);
                    }
                    }
                    if selection.2.is_none() && matches!(part,InspectorPart::Timer|InspectorPart::Network) {
                    ui.separator(); ui.strong(crate::i18n::tr("Timer"));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(crate::i18n::tr("Type"));
                        let old=rung.timer.as_ref().map(|timer| timer.kind);
                        let mut kind=old;
                        egui::ComboBox::from_id_salt("ladder-timer-kind").selected_text(kind.map_or(crate::i18n::tr("None"),TimerKind::label)).show_ui(ui,|ui| {
                            ui.selectable_value(&mut kind,None,crate::i18n::tr("None"));
                            for timer in [TimerKind::Ton,TimerKind::Tof,TimerKind::Tp] { crate::help_view::hover(ui.selectable_value(&mut kind,Some(timer),timer.label()),timer.label()); }
                        });
                        if let Some(chosen)=kind { help_button(ui,chosen.label()); }
                        if kind!=old { let preset_ms=rung.timer.as_ref().map_or(1000,|timer| timer.preset_ms); rung.timer=kind.map(|kind| Timer { kind,preset_ms,elapsed:rung.timer.as_ref().map_or(String::new(),|timer|timer.elapsed.clone()) }); }
                        if rung.timer.is_some() { rung.block=None; rung.more_blocks.clear(); }
                        if let Some(timer)=&mut rung.timer { ui.label("PT"); let response=ui.add(egui::DragValue::new(&mut timer.preset_ms).range(1..=3_600_000).suffix(" ms")); if response.dragged() || response.has_focus() { editing=Some(response.id); } }
                    });
                    if let Some(timer)=&mut rung.timer {
                        editing=binding_field(ui,crate::i18n::tr("ET variable (TIME, optional)"),&mut timer.elapsed,declarations,BindingMode::OptionalTime).or(editing);
                        ui.weak(crate::i18n::tr("Copies elapsed time after each timer call. Empty = unbound."));
                    }
                    }
                    if selection.2.is_none() && matches!(part,InspectorPart::Block|InspectorPart::Network) {
                        ui.separator(); ui.strong(crate::i18n::tr("Function block"));
                        let available=crate::ladder_blocks::available();
                        // Several boxes in series: one is edited at a time.
                        let box_id=editor_id.with("ladder-box");
                        let count=rung.boxes().count();
                        let mut position=ui.ctx().data(|data| data.get_temp::<usize>(box_id)).unwrap_or(0).min(count.saturating_sub(1));
                        if count>0 {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(crate::i18n::tr("Box"));
                                for number in 0..count {
                                    if ui.selectable_label(position==number,(number+1).to_string()).on_hover_text(rung.boxes().nth(number).map(|block| block.type_name.clone()).unwrap_or_default()).clicked() { position=number; }
                                }
                                let room=count<crate::ladder_blocks::MAX_BOXES && !available.is_empty();
                                if ui.add_enabled(room,egui::Button::new("+").small()).on_hover_text(crate::i18n::tr("Add a function block after this one: it gets the power this one gives.")).clicked() {
                                    if let Some(interface)=available.first() {
                                        rung.insert_box(position+1,interface.new_block());
                                        position+=1;
                                    }
                                }
                                if ui.small_button("×").on_hover_text(crate::i18n::tr("Remove this function block")).clicked() {
                                    rung.remove_box(position);
                                    position=position.saturating_sub(1);
                                }
                            });
                        }
                        ui.ctx().data_mut(|data| data.insert_temp(box_id,position));
                        let old=rung.boxes().nth(position).map(|block| block.type_name.clone());
                        let mut chosen=old.clone();
                        ui.horizontal_wrapped(|ui| {
                            ui.label(crate::i18n::tr("Type"));
                            egui::ComboBox::from_id_salt("ladder-block-type").selected_text(chosen.clone().unwrap_or_else(|| crate::i18n::tr("None").to_owned())).show_ui(ui,|ui| {
                                ui.selectable_value(&mut chosen,None,crate::i18n::tr("None"));
                                for interface in &available { let label=if interface.is_function() {format!("{} (FUN)",interface.name)} else {interface.name.clone()}; ui.selectable_value(&mut chosen,Some(interface.name.clone()),label); }
                            }).response.on_hover_text(crate::i18n::tr("A function block of the project (ST or SFC) in place of the timer: the rung's power goes to one of its BOOL inputs, one of its BOOL outputs drives the coils."));
                        });
                        if available.is_empty() && rung.block.is_none() {
                            ui.weak(crate::i18n::tr("The project has no function block in ST or SFC yet."));
                        }
                        if chosen!=old {
                            let new=chosen.and_then(|name| available.iter().find(|i| i.name==name)).map(|interface| interface.new_block());
                            if old.is_some() { rung.remove_box(position); }
                            if let Some(new)=new { rung.insert_box(position,new); rung.timer=None; rung.counter=None; }
                        }
                        if let Some(block)=rung.box_mut(position) { editing=crate::ladder_blocks::properties(ui,block,declarations).or(editing); }
                    }
                    if part==InspectorPart::Network {
                    ui.separator();
                    if ui
                        .add_enabled(
                            rung.branches.len() > 1,
                            egui::Button::new(crate::i18n::tr("Remove selected branch")),
                        )
                        .clicked()
                    {
                        rung.branches
                            .remove(selection.1.min(rung.branches.len() - 1));
                        selection.1 = 0;
                        selection.2 = None;
                    }
                    }
                });
        } else {
            ui.weak(crate::i18n::tr("Select a network or element in the Ladder diagram."));
        }
        if let Some((network, branch, index, command)) = contact_action {
            if let Some(contact) = self.edit_contact(network, branch, index, command) {
                selection = (network, branch, contact);
            }
        }
        if editable {
            self.upgrade_schema();
            history.observe(
                before,
                self,
                editing.or_else(|| ui.memory(|memory| memory.focused())),
            );
        }
        ui.ctx().data_mut(|data| {
            data.insert_temp(selected_id, selection);
            data.insert_temp(editor_id.with("ladder-part"), part);
        });
    }
    #[cfg(test)]
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        name: &str,
        history: &mut History,
    ) {
        let id = ui.scope_id();
        self.show_with_id(ui, editable, declarations, name, history, id);
        self.show_properties(ui, editable, declarations, history, id);
    }
    fn show_with_id(
        &mut self,
        ui: &mut egui::Ui,
        editable: bool,
        declarations: &str,
        name: &str,
        history: &mut History,
        editor_id: egui::Id,
    ) {
        let mut inspector_part = ui
            .ctx()
            .data_mut(|data| data.get_temp::<InspectorPart>(editor_id.with("ladder-part")))
            .unwrap_or_default();
        let selected_id = editor_id.with("ladder-selection");
        let mut selection = ui
            .ctx()
            .data_mut(|data| data.get_temp::<(usize, usize, Option<usize>)>(selected_id))
            .unwrap_or((0, 0, None));
        let mut scroll_to = ui
            .ctx()
            .data_mut(|data| data.remove_temp::<usize>(editor_id.with("ladder-scroll")));
        if scroll_to.is_some() {
            ui.ctx()
                .data_mut(|data| data.insert_temp(editor_id.with("ladder-open-properties"), true));
        }
        let mut contact_clipboard = ui
            .ctx()
            .data_mut(|data| data.get_temp::<Contact>(contact_clipboard_id()));
        let mut copy_contact = false;
        let mut cut_contact = false;
        let mut paste_contact = false;
        if !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|memory| memory.is_above_modal_layer(ui.layer_id()))
        {
            ui.input_mut(|input| {
                copy_contact = input.consume_key(egui::Modifiers::COMMAND, egui::Key::C);
                cut_contact = input.consume_key(egui::Modifiers::COMMAND, egui::Key::X);
                paste_contact = input.consume_key(egui::Modifiers::COMMAND, egui::Key::V);
                input.events.retain(|event| match event {
                    egui::Event::Cut => {
                        cut_contact = true;
                        false
                    }
                    egui::Event::Copy => {
                        copy_contact = true;
                        false
                    }
                    egui::Event::Paste(_) => {
                        paste_contact = true;
                        false
                    }
                    _ => true,
                });
            });
        }
        let mut shortcut_contact = None;
        if editable
            && !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
        {
            let (undo, redo) = ui.input_mut(|input| {
                let redo = input.consume_key(
                    egui::Modifiers {
                        shift: true,
                        ..egui::Modifiers::COMMAND
                    },
                    egui::Key::Z,
                ) || input.consume_key(egui::Modifiers::COMMAND, egui::Key::Y);
                let undo = !redo && input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z);
                if input.consume_key(egui::Modifiers::NONE, egui::Key::Delete) {
                    shortcut_contact = Some(ContactCommand::Delete);
                } else if input.consume_key(egui::Modifiers::COMMAND, egui::Key::D) {
                    shortcut_contact = Some(ContactCommand::Duplicate);
                } else if input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft) {
                    shortcut_contact = Some(ContactCommand::Move(-1));
                } else if input.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight) {
                    shortcut_contact = Some(ContactCommand::Move(1));
                }
                (undo, redo)
            });
            if (undo && history.undo(self)) || (redo && history.redo(self)) {
                selection = (0, 0, None);
            }
        }
        let folds_id = editor_id.with("ladder-network-folds");
        let mut folds = ui
            .ctx()
            .data_mut(|data| data.get_temp::<NetworkFolds>(folds_id))
            .unwrap_or_default();
        folds.reconcile(&self.rungs);
        let mut keyboard_insert_contact = None;
        // Enter may release a single-line TextEdit before this editor is drawn.
        // Keep that frame's key with the field instead of opening a second dialog.
        let focus_guard_id = editor_id.with("ladder-keyboard-focus-guard");
        let previous_focus = ui
            .ctx()
            .data_mut(|data| data.get_temp::<egui::Id>(focus_guard_id));
        let field_lost_focus = previous_focus.is_some_and(|id| {
            ui.memory(|memory| memory.had_focus_last_frame(id) && !memory.has_focus(id))
        });
        let current_focus = ui.memory(|memory| memory.focused());
        ui.ctx().data_mut(|data| {
            if let Some(id) = current_focus {
                data.insert_temp(focus_guard_id, id);
            } else {
                data.remove::<egui::Id>(focus_guard_id);
            }
        });
        if !field_lost_focus
            && matches!(
                inspector_part,
                InspectorPart::Contact | InspectorPart::Network
            )
            && !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.memory(|memory| memory.is_above_modal_layer(ui.layer_id()))
            && !egui::DragAndDrop::has_any_payload(ui.ctx())
            && !ui.input(|input| input.pointer.any_down())
        {
            let key = ui.input_mut(|input| {
                [
                    egui::Key::ArrowLeft,
                    egui::Key::ArrowRight,
                    egui::Key::ArrowUp,
                    egui::Key::ArrowDown,
                    egui::Key::Home,
                    egui::Key::End,
                    egui::Key::Enter,
                    egui::Key::Insert,
                ]
                .into_iter()
                .find(|key| input.events.iter().any(|event|matches!(event,egui::Event::Key {key:event_key,pressed:true,modifiers,..} if event_key==key && modifiers.is_none())) && input.consume_key(egui::Modifiers::NONE,*key))
            });
            if let Some(branch) = self
                .rungs
                .get(selection.0)
                .and_then(|rung| rung.branches.get(selection.1))
            {
                let valid = selection.2.is_none_or(|index| index < branch.len());
                if valid && key == Some(egui::Key::Enter) {
                    if let Some(index) = selection.2 {
                        crate::ladder_variables::request_field(
                            ui.ctx(),
                            editor_id,
                            selection.0,
                            crate::i18n::format("Branch {} · Contact {}", &[&(selection.1 + 1).to_string(), &(index + 1).to_string()]),
                        );
                    } else {
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(
                                editor_id.with("ladder-network-variables"),
                                selection.0,
                            )
                        });
                    }
                }
                if valid && editable && branch.len() < 32 && key == Some(egui::Key::Insert) {
                    keyboard_insert_contact = Some((
                        selection.0,
                        selection.1,
                        selection.2.map(|index| index + 1),
                        Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                            variable: String::new(),
                            normally_closed: false,
                            edge: Edge::Level,
                        },
                    ));
                }
            }
            if let Some(target) = key.and_then(|key| self.navigate_contact(selection, key)) {
                selection = target;
                inspector_part = if target.2.is_some() {
                    InspectorPart::Contact
                } else {
                    InspectorPart::Network
                };
                scroll_to = Some(target.0);
                folds.reveal(target.0);
                ui.ctx().data_mut(|data| {
                    data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                    data.insert_temp(editor_id.with("ladder-open-properties"), true);
                });
            }
        }
        let mut before = self.clone();
        let mut contact_action = shortcut_contact.and_then(|command| {
            selection
                .2
                .map(|index| (selection.0, selection.1, index, command))
        });
        let mut coil_action = None;
        let mut insert_branch_contact = keyboard_insert_contact;
        let mut drop_contact = None;
        let mut contact_feedback = ContactDropFeedback::Outside;
        let mut branch_action = None;
        let mut branch_clipboard = ui
            .ctx()
            .data_mut(|data| data.get_temp::<Branch>(branch_clipboard_id()));
        let mut paste_branch_target = None;
        let mut cut_contact_target = if cut_contact && editable {
            Some(selection)
        } else {
            None
        };
        let mut paste_contact_target = if paste_contact {
            Some((selection, false))
        } else {
            None
        };
        if copy_contact {
            if let Some(contact) = self.copy_contact(selection) {
                contact_clipboard = Some(contact);
            }
        }
        let mut editing = None;
        let insert_id = editor_id.with("ladder-insert-before");
        let mut insert_before = ui
            .ctx()
            .data_mut(|data| data.get_temp::<bool>(insert_id))
            .unwrap_or(false);
        let mut duplicate_rung = None;
        let mut paste_rung = None;
        let mut clipboard = ui
            .ctx()
            .data_mut(|data| data.get_temp::<NetworkClipboard>(network_clipboard_id()));
        let error_id = editor_id.with("ladder-clipboard-error");
        let mut clipboard_error = ui.ctx().data_mut(|data| data.get_temp::<String>(error_id));
        let mut delete_rung = None;
        let mut move_rung = None;
        let mut insert_rung = None;
        let mut drop_rung = None;
        let mut find_requested = !ui.ctx().egui_wants_keyboard_input()
            && !egui::Popup::is_any_open(ui.ctx())
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F));
        let st_dialog_id = editor_id.with("ladder-st-dialog");
        let mut st_open = ui
            .ctx()
            .data_mut(|data| data.get_temp::<bool>(st_dialog_id))
            .unwrap_or(false);
        // The other tools are in the ribbon's Ladder tab, which asks for them by this name.
        let mut tools = Tools::begin(ui.ctx(), editor_id);
        let mut navigated = None;
        ui.horizontal(|ui| {
            crate::theme::flat(ui);
            let can_undo = editable && history.can_undo(self);
            let undo = ui.add_enabled(can_undo, crate::icons::ToolButton::new("undo", crate::i18n::tr("Undo Ladder · Ctrl+Z")));
            if undo.clicked() | tools.offer(Tool::Undo, can_undo) {
                history.undo(self);
                before = self.clone();
                selection = (0, 0, None);
            }
            let can_redo = editable && !history.redo.is_empty();
            let redo = ui.add_enabled(can_redo, crate::icons::ToolButton::new("redo", crate::i18n::tr("Redo Ladder · Ctrl+Shift+Z / Ctrl+Y")));
            if redo.clicked() | tools.offer(Tool::Redo, can_redo) {
                history.redo(self);
                before = self.clone();
                selection = (0, 0, None);
            }
            let find = ui.add(crate::icons::ToolButton::new("find", crate::i18n::tr("Find in Ladder - Ctrl+F")));
            find_requested |= find.clicked() | tools.offer(Tool::Find, true);
            ui.separator();
            navigated = self.network_navigation(ui, editor_id, selection.0);
        });
        st_open |= tools.offer_state(Tool::GeneratedSt, true, st_open);
        if tools.offer(Tool::CollapseAll, true) {
            folds.set_all(true);
            selection.2 = None;
            inspector_part = InspectorPart::Network;
            ui.ctx().data_mut(|data| data.insert_temp(editor_id.with("ladder-part"), InspectorPart::Network));
        }
        if tools.offer(Tool::ExpandAll, true) {
            folds.set_all(false);
        }
        let network = selection.0 < self.rungs.len();
        let room = editable && self.rungs.len() < 128;
        if tools.offer(Tool::CopyNetwork, network) {
            match self.copy_network(selection.0) {
                Ok(copied) => {
                    clipboard = Some(copied.clone());
                    ui.ctx().data_mut(|data| data.insert_temp(network_clipboard_id(), copied));
                    clipboard_error = None;
                }
                Err(error) => clipboard_error = Some(error),
            }
        }
        if tools.offer(Tool::PasteNetwork, room && clipboard.is_some()) {
            paste_rung = clipboard.clone();
        }
        if tools.offer(Tool::DuplicateNetwork, room && network) {
            duplicate_rung = Some(selection.0);
        }
        for (tool, enabled, position) in [
            (Tool::AddNetwork, room, self.rungs.len()),
            (Tool::NetworkBefore, room && network, selection.0),
            (Tool::NetworkAfter, room && network, selection.0 + 1),
        ] {
            if tools.offer(tool, enabled) {
                insert_rung = Some(position);
            }
        }
        // The selected contact.
        let contact = self.copy_contact(selection);
        let branch = self.rungs.get(selection.0).and_then(|rung| rung.branches.get(selection.1)).cloned();
        let branches = self.rungs.get(selection.0).map_or(0, |rung| rung.branches.len());
        let free = editable && branch.as_ref().is_some_and(|branch| branch.len() < 32);
        if tools.offer(Tool::Copy, contact.is_some()) {
            contact_clipboard = contact.clone();
        }
        if tools.offer(Tool::Cut, editable && contact.is_some()) {
            cut_contact_target = Some(selection);
        }
        if tools.offer(Tool::Paste, free && contact_clipboard.is_some()) {
            paste_contact_target = Some((selection, false));
        }
        if tools.offer(Tool::PasteBefore, free && contact_clipboard.is_some() && selection.2.is_some()) {
            paste_contact_target = Some((selection, true));
        }
        for (tool, enabled, command) in [
            (Tool::Duplicate, free && contact.is_some(), ContactCommand::Duplicate),
            (Tool::Delete, editable && contact.is_some(), ContactCommand::Delete),
        ] {
            if tools.offer(tool, enabled) {
                contact_action = selection.2.map(|index| (selection.0, selection.1, index, command));
            }
        }
        // The selected branch.
        if tools.offer(Tool::CopyBranch, branch.is_some()) {
            branch_clipboard = branch.clone();
        }
        if tools.offer(Tool::PasteBranch, editable && branch.is_some() && branches < 16 && branch_clipboard.is_some()) {
            paste_branch_target = Some((selection.0, selection.1));
        }
        for (tool, enabled, command) in [
            (Tool::DuplicateBranch, branches < 16, BranchCommand::Duplicate),
            (Tool::BranchUp, selection.1 > 0, BranchCommand::Move(-1)),
            (Tool::BranchDown, selection.1 + 1 < branches, BranchCommand::Move(1)),
            (Tool::RemoveBranch, branches > 1, BranchCommand::Delete),
        ] {
            if tools.offer(tool, editable && branch.is_some() && enabled) {
                branch_action = Some((selection.0, selection.1, command));
            }
        }
        if tools.offer(Tool::ParallelBranch, editable && network && branches < 16) {
            if let Some(rung) = self.rungs.get_mut(selection.0) {
                rung.branches.push(
                    vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                        variable: "Enable".into(),
                        normally_closed: false,
                        edge: Default::default(),
                    }]
                    .into(),
                );
                selection.1 = rung.branches.len() - 1;
                selection.2 = None;
            }
        }
        // The same instructions as in the toolbox, for the selected network.
        tools.toggle(Tool::InsertBefore, editable, &mut insert_before);
        for (tool, enabled, action) in [
            (Tool::ContactNo, free, PaletteAction::Contact(false)),
            (Tool::ContactNc, free, PaletteAction::Contact(true)),
            (Tool::Comparison, editable && network, PaletteAction::Comparison),
            (Tool::LadderTimer, editable && network, PaletteAction::Timer(TimerKind::Ton)),
            (Tool::LadderCounter, editable && network, PaletteAction::Counter(CounterKind::Ctu)),
            (Tool::LadderBlock, editable && network && !crate::ladder_blocks::available().is_empty(), PaletteAction::Block),
        ] {
            if tools.offer(tool, enabled) {
                ui.ctx().data_mut(|data| data.insert_temp(editor_id.with("ladder-palette-action"), action));
            }
        }
        if tools.offer(Tool::Declarations, true) {
            ui.ctx().data_mut(|data| data.insert_temp(editor_id.with("ladder-declaration-dialog"), true));
        }
        if tools.offer(Tool::Toolbox, true) {
            ui.ctx().data_mut(|data| data.insert_temp(editor_id.with("ladder-open-toolbox"), true));
        }
        tools.offer(Tool::LadderFile, true);
        tools.end(ui.ctx(), editor_id);
        let action = ui.ctx().data_mut(|data| {
            data.get_temp::<PaletteAction>(editor_id.with("ladder-palette-action"))
        });
        ui.ctx()
            .data_mut(|data| data.remove::<PaletteAction>(editor_id.with("ladder-palette-action")));
        if editable {
            if let Some(action) = action {
                if let Some((selected, part)) = self.apply_palette(action, selection, insert_before)
                {
                    selection = selected;
                    inspector_part = part;
                    scroll_to = Some(selection.0);
                    ui.ctx()
                        .data_mut(|data| data.insert_temp(editor_id.with("ladder-part"), part));
                }
            }
        }
        if let Some(index) = navigated {
            selection = (index, 0, None);
            inspector_part = InspectorPart::Network;
            scroll_to = Some(index);
            ui.ctx().data_mut(|data| {
                data.insert_temp(editor_id.with("ladder-part"), InspectorPart::Network);
                data.insert_temp(editor_id.with("ladder-open-properties"), true);
            });
        }
        if let Some(error) = &clipboard_error {
            ui.colored_label(crate::theme::error(), error);
        }
        if let Some(hit) = self.search_window(ui, editor_id, find_requested) {
            // A box's hit carries its place in the network as the branch.
            let block = (hit.part == InspectorPart::Block).then_some(hit.branch);
            selection = (hit.network, if block.is_some() { 0 } else { hit.branch }, hit.contact);
            inspector_part = hit.part;
            scroll_to = Some(hit.network);
            ui.ctx().data_mut(|data| {
                if let Some(position) = block {
                    data.insert_temp(editor_id.with("ladder-box"), position);
                }
                data.insert_temp(editor_id.with("ladder-part"), hit.part);
                data.insert_temp(editor_id.with("ladder-open-properties"), true);
            });
            if let Some(focus) = ui.memory(|memory| memory.focused()) {
                ui.memory_mut(|memory| memory.surrender_focus(focus));
            }
        }
        if let Some((index, target)) = self.rebind_window(ui, declarations, editable, editor_id) {
            target.request_focus(ui.ctx(), editor_id, index);
            selection = target.selection(index);
            inspector_part = target.part();
            scroll_to = Some(index);
            ui.ctx().data_mut(|data| {
                data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                data.insert_temp(editor_id.with("ladder-open-properties"), true);
            });
            if let Some(focus) = ui.memory(|memory| memory.focused()) {
                ui.memory_mut(|memory| memory.surrender_focus(focus));
            }
        }
        folds.reconcile(&self.rungs);
        if let Some(index) = scroll_to {
            folds.reveal(index);
        }
        let report = ui.ctx().data_mut(|data| {
            let cache = data
                .get_temp_mut_or_default::<BindingCache>(editor_id.with("ladder-binding-checks"));
            cache.refresh(self, declarations);
            cache.report.clone()
        });
        let properties_id = editor_id.with("ladder-open-properties");
        let can_duplicate = self.rungs.len() < 128;
        let drag_snapshot = self.clone();
        let mut hover_expand_target = None;
        let mut stage_hover = None;
        let mut stage_drop = None;
        let mut network_hover = None;
        let mut palette_network_insert = false;
        egui::ScrollArea::both()
            .id_salt("ladder-canvas")
            .show(ui, |ui| {
                if editable && (egui::DragAndDrop::payload::<ContactDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id) || egui::DragAndDrop::payload::<PaletteContactDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id) || egui::DragAndDrop::payload::<PaletteStageDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id) || egui::DragAndDrop::payload::<PaletteNetworkDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id)) {
                    if let Some(pointer)=ui.input(|input|input.pointer.interact_pos().filter(|_|input.pointer.primary_down())) {
                        let delta=contact_drag_scroll(ui.clip_rect(),pointer,ui.input(|input|input.stable_dt));
                        if delta!=Vec2::ZERO {
                            ui.scroll_with_delta_animation(delta,egui::style::ScrollAnimation::none());
                            ui.ctx().request_repaint();
                        }
                    }
                }
                for (index, rung) in self.rungs.iter_mut().enumerate() {
                    let network_scope=ui.scope_builder(egui::UiBuilder::new().id_salt(("network-surface",index)).sense(Sense::click()),|ui| {
                    egui::Frame::group(ui.style()).fill(crate::theme::editor()).stroke(if selection.0==index {Stroke::new(2_f32,crate::theme::accent())}else{ui.visuals().widgets.noninteractive.bg_stroke}).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let (grip, drag) = ui.allocate_exact_size(Vec2::new(18.,24.), if editable {Sense::drag()} else {Sense::hover()});
                            for x in [-3.,3.] { for y in [-6.,0.,6.] {
                                ui.painter().circle_filled(grip.center()+Vec2::new(x,y),1.5,crate::theme::muted());
                            }}
                            let drag=drag.on_hover_text(crate::i18n::tr("Drag to reorder this network. The line marks its new position."));
                            if editable {
                                let drag=drag.on_hover_cursor(egui::CursorIcon::Grab);
                                if drag.drag_started() { drag.dnd_set_drag_payload(NetworkDrag {scope:editor_id,source:index,snapshot:drag_snapshot.clone()}); }
                            }
                            if report.networks.get(index).is_some_and(Option::is_some) && ui.small_button(egui::RichText::new("!").color(crate::theme::error())).on_hover_text(crate::i18n::tr("Binding issue — open Messages for details and source navigation")).clicked() {ui.ctx().data_mut(|data|data.insert_temp(egui::Id::unique("show-ladder-messages"),true));}
                            let collapsed=folds.collapsed.contains(&index);
                            if ui.add(crate::icons::ToolButton::new(if collapsed {"disclosure-right"}else{"disclosure-down"},if collapsed {crate::i18n::tr("Expand network")}else{crate::i18n::tr("Collapse network")})).clicked() {
                                folds.toggle(index);
                                if folds.collapsed.contains(&index) {selection=(index,0,None);inspector_part=InspectorPart::Network;ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Network));}
                            }
                            ui.add_enabled_ui(editable, |ui| {
                                ui.checkbox(&mut rung.enabled, "").on_hover_text(crate::i18n::tr("Enable network for build"));
                                let network_response=ui.selectable_label(selection.0 == index,crate::i18n::format("Network {}", &[&(index + 1).to_string()])).on_hover_text(crate::i18n::tr("Select network. Right-click to insert a network before or after it."));
                                procerion_ui::menu::context(&network_response, |ui| {
                                    ui.add_enabled_ui(can_duplicate,|ui| {
                                        if ui.button(crate::i18n::tr("Insert network before")).clicked() {insert_rung=Some(index);procerion_ui::menu::close(ui);}
                                        if ui.button(crate::i18n::tr("Insert network after")).clicked() {insert_rung=Some(index+1);procerion_ui::menu::close(ui);}
                                    });
                                });
                                if network_response.clicked()
                                {
                                    selection = (index, 0, None);
                                    ui.ctx().data_mut(|data| {data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Network);data.insert_temp(editor_id.with("ladder-open-properties"),true);});
                                }
                                // The name takes what the buttons leave, so they stay on its row.
                                let branch=crate::i18n::tr("+ Branch");
                                let font=egui::TextStyle::Button.resolve(ui.style());
                                let buttons=ui.painter().layout_no_wrap(branch.to_owned(),font,egui::Color32::WHITE).size().x+5.*36.+50.;
                                let room=(ui.available_size_before_wrap().x-buttons).clamp(70.,280.);
                                let response = ui.add(crate::theme::field(&mut rung.name).desired_width(room));
                                if response.has_focus() {
                                    editing = Some(response.id);
                                }
                                if crate::icons::tool_toggle(ui, ui.is_enabled(), rung.output.trim().is_empty() || rung.branches.iter().flat_map(|branch|branch.iter()).any(|contact|contact.variable.trim().is_empty()), "symbols", crate::i18n::tr("Choose or declare the variables used in this network")).clicked() {
                                    selection=(index,0,None);
                                    ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-network-variables"),index));
                                }
                                if ui.add_enabled(rung.branches.len()<16,egui::Button::new(branch)).on_hover_text(crate::i18n::tr("Add a parallel branch to this network")).clicked() {
                                    rung.branches.push(vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:String::new(),normally_closed:false,edge:Edge::Level}].into());
                                    selection=(index,rung.branches.len()-1,Some(0));
                                    inspector_part=InspectorPart::Contact;
                                    ui.ctx().data_mut(|data| {data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Contact);data.insert_temp(properties_id,true);});
                                }
                                if ui.add_enabled(index > 0, crate::icons::ToolButton::new("move-up",crate::i18n::tr("Move network up"))).clicked() {
                                    move_rung = Some((index, index - 1));
                                }
                                if ui.add_enabled(index+1<drag_snapshot.rungs.len(),crate::icons::ToolButton::new("move-down",crate::i18n::tr("Move network down"))).clicked() {
                                    move_rung = Some((index, index + 1));
                                }
                                if ui.add_enabled(can_duplicate,crate::icons::ToolButton::new("duplicate",crate::i18n::tr("Duplicate network"))).on_hover_text(crate::i18n::tr("Duplicate keeps the same variable bindings and output coil. Change them if needed.")).clicked() { duplicate_rung=Some(index); }
                                if ui.add(crate::icons::ToolButton::new("delete",crate::i18n::tr("Remove network"))).clicked() {
                                    delete_rung = Some(index);
                                }
                            });
                        });
                        if !rung.comment.trim().is_empty() {
                            let full=rung.comment.split_whitespace().collect::<Vec<_>>().join(" ");
                            let mut preview=full.chars().take(160).collect::<String>();
                            if full.chars().count()>160 {preview.push_str("...");}
                            if ui.add(egui::Label::new(egui::RichText::new(crate::i18n::format("Comment: {}",&[&preview.to_string()])).small().color(crate::theme::info())).wrap().sense(Sense::click())).on_hover_text(crate::i18n::tr("Click to edit the full network comment in Properties.")).clicked() {
                                selection=(index,0,None);inspector_part=InspectorPart::Network;
                                ui.ctx().data_mut(|data| {data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Network);data.insert_temp(properties_id,true);});
                            }
                        }
                        if folds.collapsed.contains(&index) {
                            let contacts:usize=rung.branches.iter().map(|branch|branch.len()).sum();
                            ui.weak(crate::i18n::format("{} branch(es), {} contact(s) - coil {}",&[&rung.branches.len().to_string(),&contacts.to_string(),&rung.output.to_string()]));
                            return;
                        }
                        let count = rung
                            .branches
                            .iter()
                            .map(|branch| branch.len())
                            .max()
                            .unwrap_or(0);
                        let box_parts:Vec<_>=rung.boxes().map(|block| { let interface=crate::ladder_blocks::find(&block.type_name); let lines=block.lines(interface.as_ref()); (interface,lines) }).collect();
                        let box_count=box_parts.len();
                        let tallest_box=box_parts.iter().map(|(_,lines)| lines.len()).max();
                        let blocks=usize::from(rung.counter.is_some())+usize::from(rung.timer.is_some())+box_count+usize::from(rung.comparison.is_some());
                        // Boxes in series stand further apart: the pin names and the online values go between them.
                        let box_gap=BOX_GAP*box_count.saturating_sub(1) as f32;
                        let width = ui.available_width().max((count + 2) as f32 * 145. + 50. + blocks.saturating_sub(1) as f32*150. + box_gap);
                        // Each branch is 76 high, more with nested parallel branches below it.
                        let offsets: Vec<f32> = rung.branches.iter().scan(0., |top: &mut f32, branch| { let here = *top; *top += 76. + room_below(branch); Some(here) }).collect();
                        let branches_height = rung.branches.last().map_or(76., |branch| offsets[offsets.len() - 1] + 76. + room_below(branch));
                        let height = (branches_height.max((rung.coils.len() + 1) as f32 * 76.) + 30.).max(if rung.counter.as_ref().is_some_and(|counter| counter.kind==CounterKind::Ctud) { 182. } else { 106. }).max(tallest_box.map_or(0., |lines| 19.+crate::ladder_blocks::box_height(lines)+30.));
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
                        if scroll_to == Some(index) && selection.2.is_none() && matches!(inspector_part,InspectorPart::Network|InspectorPart::Contact) {
                            ui.scroll_to_rect(rect, Some(egui::Align::Min));
                        }
                        let painter = ui.painter_at(rect);
                        let wire = Stroke::new(
                            2_f32,
                            if rung.enabled {
                                crate::theme::wire()
                            } else {
                                Color32::GRAY
                            },
                        );
                        let left = rect.left() + 15.;
                        let right = rect.right() - 15.;
                        let join = right - 140. - blocks as f32*150. - box_gap;
                        painter.line_segment(
                            [
                                Pos2::new(left, rect.top() + 10.),
                                Pos2::new(left, rect.bottom() - 10.),
                            ],
                            wire,
                        );
                        painter.line_segment(
                            [
                                Pos2::new(right, rect.top() + 10.),
                                Pos2::new(right, rect.bottom() - 10.),
                            ],
                            wire,
                        );
                        let y0 = rect.top() + 45.;
                        let last = y0 + offsets[rung.branches.len() - 1];
                        painter.line_segment([Pos2::new(join, y0), Pos2::new(join, last)], wire);
                        let branch_count=rung.branches.len();
                        for (branch_index, branch) in rung.branches.iter_mut().enumerate() {
                            let y = y0 + offsets[branch_index];
                            painter.line_segment([Pos2::new(left, y), Pos2::new(join, y)], wire);
                            let marker=egui::Rect::from_min_size(Pos2::new(left+2.,y-27.),Vec2::new(25.,18.));
                            let selected=selection.0==index&&selection.1==branch_index;
                            painter.rect_filled(marker,2.,if selected{crate::theme::accent()}else{crate::theme::panel()});
                            painter.text(marker.center(),egui::Align2::CENTER_CENTER,format!("B{}",branch_index+1),egui::FontId::proportional(10.),if selected{crate::theme::on_accent()}else{crate::theme::text()});
                            let response=ui.interact(marker.expand(2.),ui.scope_id().with((index,branch_index,"branch")),Sense::click()).on_hover_text(crate::i18n::tr("Select branch to show contact insertion points. Right-click to duplicate, reorder or remove it."));
                            if response.clicked()||response.secondary_clicked() {
                                selection=(index,branch_index,None);
                                ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Network));
                                ui.ctx().data_mut(|data|data.insert_temp(properties_id,true));
                            }
                            procerion_ui::menu::context(&response, |ui| {
                                if branch_clipboard_menu(ui,editable,Some(branch),&mut branch_clipboard,branch_count<16) {paste_branch_target=Some((index,branch_index));}
                                ui.separator();
                                ui.add_enabled_ui(editable,|ui| {
                                if let Some(command)=branch_menu(ui,branch_index,branch_count) { branch_action=Some((index,branch_index,command)); }
                                if ui.add_enabled(contact_clipboard.is_some()&&branch.len()<32,egui::Button::new(crate::i18n::tr("Paste contact at end"))).clicked() {paste_contact_target=Some(((index,branch_index,None),false));procerion_ui::menu::close(ui);}
                            }); });
                            let add_rect=egui::Rect::from_min_size(Pos2::new(left+2.,y+5.),Vec2::new(25.,22.));
                            if let Some(contact)=branch_contact_button(ui,add_rect,ui.scope_id().with((index,branch_index,"append-contact")),editable&&branch.len()<32,crate::i18n::tr("Append to this branch")) {
                                insert_branch_contact=Some((index,branch_index,None,contact));
                            }
                            if branch.is_empty() { painter.text(Pos2::new(left+85.,y-15.),egui::Align2::CENTER_BOTTOM,crate::i18n::tr("Direct connection (TRUE)"),egui::FontId::proportional(12.),crate::theme::info()); }
                            // Nested parallel branches below the contacts they go round; a click selects that contact.
                            paint_nested(&painter, branch, &|i| left + 85. + i as f32 * 145., 72., y, wire);
                            for (contact_index, contact) in branch.iter().enumerate().filter(|(_, contact)| !contact.parallel.is_empty()) {
                                let last_index = (contact_index + contact.bridges).min(branch.len() - 1);
                                let area = egui::Rect::from_min_max(Pos2::new(left + 85. + contact_index as f32 * 145. - 72., y + 31.), Pos2::new(left + 85. + last_index as f32 * 145. + 72., y + 22. + group_rows(branch, contact_index) as f32 * NEST_ROW));
                                let response = ui.interact(area, ui.scope_id().with((index, branch_index, contact_index, "nested")), Sense::click()).on_hover_text(crate::i18n::format("In parallel: {}. Click to edit in Properties.", &[&contact.parallel_text()]));
                                if response.clicked() {
                                    selection = (index, branch_index, Some(contact_index));
                                    ui.ctx().data_mut(|data| { data.insert_temp(editor_id.with("ladder-part"), InspectorPart::Contact); data.insert_temp(properties_id, true); });
                                }
                            }
                            for (contact_index, contact) in branch.iter().enumerate() {
                                let x = left + 85. + contact_index as f32 * 145.;
                                let hit = if contact.counter.is_some() || contact.block.is_some() { branch_box_frame(contact, Pos2::new(x, y)) } else { egui::Rect::from_center_size(Pos2::new(x, y), Vec2::new(110., 60.)) };
                                if scroll_to==Some(index) && selection==(index,branch_index,Some(contact_index)) {ui.scroll_to_rect(hit,Some(egui::Align::Center));}
                                if report.marks(index,BindingTarget::Contact {branch:branch_index,index:contact_index}) {
                                    painter.rect_stroke(hit,3.,Stroke::new(1.5_f32,crate::theme::error()),egui::StrokeKind::Inside);
                                }
                                if let Some(value)=crate::online_values::value(ui.ctx(),&contact.variable){crate::online_values::badge(ui,Pos2::new(x-35.,y+19.),&format!("ld-{index}-{branch_index}-{contact_index}"),&value);}
                                let active =
                                    selection == (index, branch_index, Some(contact_index));
                                let stroke = if active {
                                    Stroke::new(2_f32, crate::theme::accent())
                                } else {
                                    wire
                                };
                                painter.rect_filled(
                                    egui::Rect::from_center_size(
                                        Pos2::new(x, y),
                                        Vec2::new(35., 38.),
                                    ),
                                    0.,
                                    crate::theme::editor(),
                                );
                                if let Some(timer)=&contact.timer {
                                    let frame=egui::Rect::from_center_size(Pos2::new(x,y),Vec2::new(96.,44.));
                                    painter.rect_filled(frame,3.,crate::theme::panel());
                                    painter.rect_stroke(frame,3.,stroke,egui::StrokeKind::Inside);
                                    painter.text(Pos2::new(x,y-8.),egui::Align2::CENTER_CENTER,timer.kind.label(),egui::FontId::monospace(14.),crate::theme::text());
                                    painter.text(Pos2::new(x,y+10.),egui::Align2::CENTER_CENTER,crate::i18n::format("PT {} ms",&[&timer.preset_ms.to_string()]),egui::FontId::proportional(11.),crate::theme::info());
                                    for (side,align,pin) in [(frame.left()-4.,egui::Align2::RIGHT_BOTTOM,"IN"),(frame.right()+4.,egui::Align2::LEFT_BOTTOM,"Q")] {
                                        painter.text(Pos2::new(side,y-3.),align,pin,egui::FontId::proportional(10.),crate::theme::text());
                                    }
                                    let path=format!("{}.ET",procerion_codegen::ladder::branch_timer_name(index,branch_index,contact_index));
                                    if let Some(value)=crate::online_values::value(ui.ctx(),&path) {crate::online_values::badge(ui,Pos2::new(x-35.,y+25.),&format!("ld-timer-{index}-{branch_index}-{contact_index}"),&value);}
                                }
                                if contact.counter.is_some() || contact.block.is_some() {
                                    paint_branch_box(ui,&painter,contact,Pos2::new(x,y),if report.marks(index,BindingTarget::Contact {branch:branch_index,index:contact_index}) && !active {Stroke::new(1.5_f32,crate::theme::error())} else {stroke});
                                    // A counter's value is not shown twice when it is copied to a variable.
                                    let shown=contact.counter.as_ref().is_some_and(|counter| !counter.value.trim().is_empty());
                                    if let Some(value)=contact.online_path(index,branch_index,contact_index).filter(|_| !shown).and_then(|path| crate::online_values::value(ui.ctx(),&path)) {
                                        crate::online_values::badge(ui,Pos2::new(hit.right()-crate::online_values::badge_width(ui,&value),hit.top()-19.),&format!("ld-box-{index}-{branch_index}-{contact_index}"),&value);
                                    }
                                }
                                for dx in [-10., 10.].into_iter().filter(|_| !contact.is_box()) {
                                    painter.line_segment(
                                        [Pos2::new(x + dx, y - 17.), Pos2::new(x + dx, y + 17.)],
                                        stroke,
                                    );
                                }
                                if contact.normally_closed {
                                    painter.line_segment(
                                        [Pos2::new(x - 15., y + 18.), Pos2::new(x + 15., y - 18.)],
                                        stroke,
                                    );
                                }
                                if contact.edge!=Edge::Level {
                                    painter.text(Pos2::new(x,y),egui::Align2::CENTER_CENTER,if contact.edge==Edge::Rising { "P" } else if contact.edge==Edge::FallingInitialPulse { "N*" } else { "N" },egui::FontId::monospace(14.),crate::theme::text());
                                }
                                painter.text(
                                    Pos2::new(x, y - 24.),
                                    egui::Align2::CENTER_BOTTOM,
                                    &contact.variable,
                                    egui::FontId::proportional(13.),
                                    crate::theme::text(),
                                );
                                let response=ui.interact(hit,ui.scope_id().with((index,branch_index,contact_index)),if editable {Sense::click_and_drag()} else {Sense::click()}).on_hover_text(crate::i18n::tr("Drag to move within or between branches; hold Ctrl to copy. Click to select; arrow keys navigate; Enter opens variables; Insert adds a contact. Ctrl+D duplicates; Alt+Left/Right moves; Delete removes. Double-click to set up its variable. Right-click for contact actions."));
                                if editable && response.drag_started() {
                                    response.dnd_set_drag_payload(ContactDrag {scope:editor_id,source:(index,branch_index,Some(contact_index)),snapshot:drag_snapshot.clone()});
                                }
                                if response.clicked() || response.secondary_clicked() {
                                    selection=(index,branch_index,Some(contact_index));
                                    ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Contact));
                                    ui.ctx().data_mut(|data|data.insert_temp(properties_id,true));
                                    if let Some(focus)=ui.memory(|memory| memory.focused()) { ui.memory_mut(|memory| memory.surrender_focus(focus)); }
                                }
                                if response.double_clicked() && !contact.is_box() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,crate::i18n::format("Branch {} · Contact {}", &[&(branch_index+1).to_string(), &(contact_index+1).to_string()]));}
                                procerion_ui::menu::context(&response, |ui| {
                                    if !contact.is_box() && ui.button(crate::i18n::tr("Variables / declaration…")).clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,crate::i18n::format("Branch {} · Contact {}", &[&(branch_index+1).to_string(), &(contact_index+1).to_string()]));procerion_ui::menu::close(ui);}
                                    ui.label(contact.caption());
                                    if !contact.is_box() {crate::watch_requests::menu(ui,&crate::watch_requests::names_in(&contact.variable),None);}
                                    ui.separator();
                                    if ui.button(crate::i18n::tr("Copy contact · Ctrl+C")).clicked() {contact_clipboard=Some(contact.clone());procerion_ui::menu::close(ui);}
                                    if ui.add_enabled(editable,egui::Button::new(crate::i18n::tr("Cut contact · Ctrl+X"))).on_hover_text(crate::i18n::tr("Removing the last contact leaves a direct TRUE branch. Declarations stay in the source program.")).clicked() {cut_contact_target=Some((index,branch_index,Some(contact_index)));procerion_ui::menu::close(ui);}
                                    if ui.add_enabled(editable&&contact_clipboard.is_some()&&branch.len()<32,egui::Button::new(crate::i18n::tr("Paste contact after"))).clicked() {paste_contact_target=Some(((index,branch_index,Some(contact_index)),false));procerion_ui::menu::close(ui);}
                                    if ui.add_enabled(editable&&contact_clipboard.is_some()&&branch.len()<32,egui::Button::new(crate::i18n::tr("Paste contact before"))).clicked() {paste_contact_target=Some(((index,branch_index,Some(contact_index)),true));procerion_ui::menu::close(ui);}
                                    ui.add_enabled_ui(editable,|ui| {
                                        if !contact.is_box() {
                                        for (label,closed) in [(crate::i18n::tr("Normally open (NO)"),false),(crate::i18n::tr("Normally closed (NC)"),true)] {
                                            if ui.selectable_label(contact.edge==Edge::Level && contact.normally_closed==closed,label).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::SetClosed(closed))); procerion_ui::menu::close(ui); }
                                        }
                                        for (label,edge) in [(crate::i18n::tr("Rising edge (P)"),Edge::Rising),(crate::i18n::tr("Falling edge (N)"),Edge::Falling),(crate::i18n::tr("Falling edge (N*, initial pulse)"),Edge::FallingInitialPulse)] {
                                            if ui.selectable_label(contact.edge==edge,label).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::SetEdge(edge))); procerion_ui::menu::close(ui); }
                                        }
                                        ui.separator();
                                        }
                                        for (label,before,closed) in [(crate::i18n::tr("Insert NO before"),true,false),(crate::i18n::tr("Insert NC before"),true,true),(crate::i18n::tr("Insert NO after"),false,false),(crate::i18n::tr("Insert NC after"),false,true)] {
                                            if ui.add_enabled(branch.len()<32,egui::Button::new(label)).on_hover_text(crate::i18n::tr("New contact initially references the same variable.")).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::Insert { before,closed })); procerion_ui::menu::close(ui); }
                                        }
                                        if ui.add_enabled(branch.len()<32,egui::Button::new(crate::i18n::tr("Duplicate contact · Ctrl+D"))).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::Duplicate)); procerion_ui::menu::close(ui); }
                                        ui.separator();
                                        for (label,delta,enabled) in [(crate::i18n::tr("Move left"),-1,contact_index>0),(crate::i18n::tr("Move right"),1,contact_index+1<branch.len())] {
                                            if ui.add_enabled(enabled,egui::Button::new(label)).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::Move(delta))); procerion_ui::menu::close(ui); }
                                        }
                                        if ui.button(crate::i18n::tr("Delete contact")).on_hover_text(crate::i18n::tr("Removing the last contact leaves a direct (TRUE) branch.")).clicked() { contact_action=Some((index,branch_index,contact_index,ContactCommand::Delete)); procerion_ui::menu::close(ui); }
                                    });
                                });
                            }
                            if editable {
                                if let Some(drag)=egui::DragAndDrop::payload::<ContactDrag>(ui.ctx()).filter(|drag|drag.scope==editor_id) {
                                    if let Some(pointer)=ui.input(|input|input.pointer.interact_pos()) {
                                        let row=egui::Rect::from_min_max(Pos2::new(left+35.,y-30.),Pos2::new(join,y+30.)).intersect(ui.clip_rect());
                                        let copy=ui.input(|input|input.modifiers.command);
                                        if row.contains(pointer) {
                                            let slot=(0..branch.len()).filter(|i|pointer.x>=left+85.+*i as f32*145.).count();
                                            contact_feedback=if drag.snapshot!=drag_snapshot {ContactDropFeedback::Changed} else {contact_drop_feedback(drag.source,(index,branch_index),slot,branch.len(),copy)};
                                            if matches!(contact_feedback,ContactDropFeedback::Ready {..}) {
                                            let x=(left+85.+(slot as f32-0.5)*145.).clamp(left+38.,join-3.);
                                            painter.line_segment([Pos2::new(x,y-29.),Pos2::new(x,y+29.)],Stroke::new(3_f32,crate::theme::accent()));
                                            if ui.input(|input|input.pointer.primary_released()) {
                                                drop_contact=Some((drag,(index,branch_index),slot,copy));
                                                egui::DragAndDrop::clear_payload(ui.ctx());
                                            }
                                            } else if contact_feedback==ContactDropFeedback::Full {
                                                painter.rect_stroke(row,3.,Stroke::new(2_f32,crate::theme::error()),egui::StrokeKind::Inside);
                                            }
                                        }
                                    }
                                }
                            }
                            if editable {
                                // A timer, a counter or a function block from the toolbox goes into the branch as a contact does.
                                let timer=egui::DragAndDrop::payload::<PaletteStageDrag>(ui.ctx()).filter(|drag|drag.scope==editor_id).and_then(|drag|match drag.action {PaletteAction::Timer(kind)=>Some(Contact::of_timer(kind)),PaletteAction::Counter(kind)=>Some(Contact::of_counter(kind)),PaletteAction::Block=>crate::ladder_blocks::available().first().map(|interface|Contact::of_block(interface.new_block())),_=>None});
                                let dragged=egui::DragAndDrop::payload::<PaletteContactDrag>(ui.ctx()).filter(|drag|drag.scope==editor_id).map(|drag|drag.contact.clone()).or(timer);
                                if let Some(dragged)=dragged {
                                    if let Some(pointer)=ui.input(|input|input.pointer.interact_pos()) {
                                        let row=egui::Rect::from_min_max(Pos2::new(left+35.,y-30.),Pos2::new(join,y+30.)).intersect(ui.clip_rect());
                                        if row.contains(pointer) {
                                            let slot=(0..branch.len()).filter(|i|pointer.x>=left+85.+*i as f32*145.).count();
                                            contact_feedback=if branch.len()>=32 {ContactDropFeedback::Full} else {ContactDropFeedback::Ready {network:index,branch:branch_index,slot}};
                                            if branch.len()<32 {
                                                let x=(left+85.+(slot as f32-0.5)*145.).clamp(left+38.,join-3.);
                                                painter.line_segment([Pos2::new(x,y-29.),Pos2::new(x,y+29.)],Stroke::new(3_f32,crate::theme::accent()));
                                                if ui.input(|input|input.pointer.primary_released()) {
                                                    insert_branch_contact=Some((index,branch_index,Some(slot),dragged));
                                                    egui::DragAndDrop::clear_payload(ui.ctx());
                                                }
                                            } else {painter.rect_stroke(row,3.,Stroke::new(2_f32,crate::theme::error()),egui::StrokeKind::Inside);}
                                        }
                                    }
                                }
                            }
                            if selected {
                                for position in 1..branch.len() {
                                    let center=Pos2::new(left+85.+(position as f32-0.5)*145.,y);
                                    let add_rect=egui::Rect::from_center_size(center,Vec2::new(25.,22.));
                                    let title=crate::i18n::format("Insert before contact {}",&[&(position+1).to_string()]);
                                    if let Some(contact)=branch_contact_button(ui,add_rect,ui.scope_id().with((index,branch_index,position,"insert-contact")),editable&&branch.len()<32,&title) {
                                        insert_branch_contact=Some((index,branch_index,Some(position),contact));
                                    }
                                }
                            }
                        }
                        let x = right - 65.;
                        painter.line_segment([Pos2::new(join, y0), Pos2::new(right, y0)], wire);
                        if let Some(comparison)=&rung.comparison {
                            let center=Pos2::new(right-205.-150.*(box_count.max(usize::from(rung.timer.is_some()))+usize::from(rung.counter.is_some())) as f32-box_gap,y0);
                            let box_rect=egui::Rect::from_center_size(center,Vec2::new(110.,82.));
                            painter.rect_filled(box_rect,3.,crate::theme::panel());
                            let stroke=if report.marks(index,BindingTarget::ComparisonLeft)||report.marks(index,BindingTarget::ComparisonRight) {Stroke::new(1.5_f32,crate::theme::error())}else if selection.0==index && selection.2.is_none() && inspector_part==InspectorPart::Comparison {Stroke::new(2_f32,crate::theme::accent())}else{wire};
                            painter.rect_stroke(box_rect,3.,stroke,egui::StrokeKind::Inside);
                            let clipped=painter.with_clip_rect(box_rect.shrink(4.));
                            clipped.text(center-Vec2::new(0.,22.),egui::Align2::CENTER_CENTER,comparison.operator.symbol(),egui::FontId::monospace(22.),crate::theme::text());
                            for (offset,label,value,target) in [(0.,"IN1",&comparison.left,BindingTarget::ComparisonLeft),(19.,"IN2",&comparison.right,BindingTarget::ComparisonRight)] {
                                let color=if report.marks(index,target) {crate::theme::error()}else{crate::theme::info()};
                                clipped.text(center+Vec2::new(-47.,offset),egui::Align2::LEFT_CENTER,format!("{label}: {value}"),egui::FontId::proportional(11.),color);
                            }
                            if scroll_to==Some(index)&&inspector_part==InspectorPart::Comparison {ui.scroll_to_rect(box_rect,Some(egui::Align::Center));}
                            let response=ui.interact(box_rect,ui.scope_id().with((index,"comparison")),Sense::click()).on_hover_text(crate::i18n::tr("Click for properties. Double-click to set up comparison operands."));
                            if response.double_clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,"Comparison IN1".into());}
                            if response.clicked() {
                                selection=(index,0,None);ui.ctx().data_mut(|data| {data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Comparison);data.insert_temp(properties_id,true);});
                                if let Some(focus)=ui.memory(|memory|memory.focused()) {ui.memory_mut(|memory|memory.surrender_focus(focus));}
                            }
                        }
                        if let Some(counter)=&rung.counter {
                            let center=Pos2::new(right-205.-if rung.timer.is_some(){150.}else{0.},y0);
                            let ctud=counter.kind==CounterKind::Ctud;
                            let box_rect=egui::Rect::from_center_size(center+Vec2::new(0.,if ctud{45.}else{0.}),Vec2::new(110.,if ctud{150.}else{68.}));
                            if scroll_to==Some(index) && inspector_part==InspectorPart::Counter {ui.scroll_to_rect(box_rect,Some(egui::Align::Center));}
                            painter.rect_filled(box_rect,3.,crate::theme::panel());
                            painter.rect_stroke(box_rect,3.,if report.marks(index,BindingTarget::Counter){Stroke::new(1.5_f32,crate::theme::error())}else if selection.0==index&&selection.2.is_none()&&inspector_part==InspectorPart::Counter{Stroke::new(2_f32,crate::theme::accent())}else{wire},egui::StrokeKind::Inside);
                            let clipped=painter.with_clip_rect(box_rect.shrink(4.));
                            clipped.text(center-Vec2::new(0.,20.),egui::Align2::CENTER_CENTER,counter.kind.label(),egui::FontId::monospace(15.),crate::theme::text());
                            let binding=|value:&str|if value.is_empty(){"FALSE".to_owned()}else{value.to_owned()};
                            if ctud {
                                for (row,label,value) in [(0,"CD",binding(&counter.down)),(1,"R",binding(&counter.control)),(2,"LD",binding(&counter.load)),(3,"PV",counter.preset.to_string()),(4,"CV",if counter.value.is_empty(){"unbound".into()}else{counter.value.clone()})] {
                                    clipped.text(Pos2::new(box_rect.left()+6.,center.y+16.+row as f32*19.),egui::Align2::LEFT_CENTER,format!("{label}: {value}"),egui::FontId::proportional(10.),crate::theme::info());
                                }
                            } else {
                                clipped.text(center,egui::Align2::CENTER_CENTER,format!("PV {}",counter.preset),egui::FontId::proportional(11.),crate::theme::info());
                                let reset=if counter.kind!=CounterKind::Ctd{"R"}else{"LD"};
                                clipped.text(center+Vec2::new(0.,20.),egui::Align2::CENTER_CENTER,format!("{reset}: {}",binding(&counter.control)),egui::FontId::proportional(10.),crate::theme::text());
                            }
                            painter.text(Pos2::new(box_rect.left()-4.,center.y-3.),egui::Align2::RIGHT_BOTTOM,if counter.kind!=CounterKind::Ctd{"CU"}else{"CD"},egui::FontId::proportional(10.),crate::theme::text());
                            painter.text(Pos2::new(box_rect.right()+4.,center.y-3.),egui::Align2::LEFT_BOTTOM,counter.output(),egui::FontId::proportional(10.),crate::theme::text());
                            let response=ui.interact(box_rect,ui.scope_id().with((index,"counter")),Sense::click()).on_hover_text(crate::i18n::tr("Click for counter properties. Double-click to set up the CV variable.")).on_hover_text(format!("CD: {} | LD: {}",counter.down,counter.load));
                            if response.double_clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,"CV".into());}
                            if response.clicked(){selection=(index,0,None);ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Counter));ui.ctx().data_mut(|data|data.insert_temp(properties_id,true));if let Some(focus)=ui.memory(|memory|memory.focused()){ui.memory_mut(|memory|memory.surrender_focus(focus));}}
                        }
                        let selected_box=ui.ctx().data(|data| data.get_temp::<usize>(editor_id.with("ladder-box"))).unwrap_or(0);
                        for (position,(block,(block_interface,block_lines))) in rung.boxes().zip(&box_parts).enumerate() {
                            let center_x=right-205.-(150.+BOX_GAP)*(box_count-1-position) as f32;
                            let box_rect=egui::Rect::from_min_size(Pos2::new(center_x-60.,y0-26.),Vec2::new(120.,crate::ladder_blocks::box_height(block_lines.len())));
                            if scroll_to==Some(index) && inspector_part==InspectorPart::Block && selected_box==position {ui.scroll_to_rect(box_rect,Some(egui::Align::Center));}
                            painter.rect_filled(box_rect,3.,crate::theme::panel());
                            let missing=block_interface.is_none();
                            let problems:Vec<&str>=report.all.get(index).map(|issues| issues.iter().filter(|(target,_)| *target==BindingTarget::Block(position)).map(|(_,text)| text.as_str()).collect()).unwrap_or_default();
                            painter.rect_stroke(box_rect,3.,if missing || !problems.is_empty() {Stroke::new(1.5_f32,crate::theme::error())} else if selection.0==index && selection.2.is_none() && inspector_part==InspectorPart::Block && selected_box==position {Stroke::new(2_f32,crate::theme::accent())} else {wire},egui::StrokeKind::Inside);
                            let clipped=painter.with_clip_rect(box_rect.shrink(4.));
                            clipped.text(Pos2::new(center_x,y0-14.),egui::Align2::CENTER_CENTER,block.type_name.trim(),egui::FontId::monospace(13.),if missing {crate::theme::error()} else {crate::theme::text()});
                            let instance=if block.instance.trim().is_empty() {crate::i18n::tr("own instance").to_owned()} else {block.instance.trim().to_owned()};
                            clipped.text(Pos2::new(center_x,y0+3.),egui::Align2::CENTER_CENTER,instance,egui::FontId::proportional(10.),crate::theme::info());
                            let shown=if block_lines.len()>crate::ladder_blocks::BOX_LINES {crate::ladder_blocks::BOX_LINES-1} else {block_lines.len()};
                            for (row,(line,variable)) in block_lines.iter().take(shown).enumerate() {
                                let y=y0+20.+row as f32*crate::ladder_blocks::BOX_ROW;
                                clipped.text(Pos2::new(box_rect.left()+6.,y),egui::Align2::LEFT_CENTER,line,egui::FontId::proportional(10.),crate::theme::text());
                                // The online value sits left of the box, on the row it belongs to.
                                if let Some(value)=variable.as_deref().and_then(|variable| crate::online_values::value(ui.ctx(),variable)) {
                                    let width=crate::online_values::badge_width(ui,&value);
                                    crate::online_values::badge(ui,Pos2::new(box_rect.left()-6.-width,y-8.),&format!("ld-block-{index}-{position}-{row}"),&value);
                                }
                            }
                            if let Some(value)=block.power_out_path(index,position).and_then(|path| crate::online_values::value(ui.ctx(),&path)) {
                                crate::online_values::badge(ui,Pos2::new(box_rect.right()+4.,y0+3.),&format!("ld-block-{index}-{position}-out"),&value);
                            }
                            if shown<block_lines.len() {
                                clipped.text(Pos2::new(box_rect.left()+6.,y0+20.+shown as f32*crate::ladder_blocks::BOX_ROW),egui::Align2::LEFT_CENTER,crate::i18n::format("… {} more",&[&(block_lines.len()-shown).to_string()]),egui::FontId::proportional(10.),crate::theme::info());
                            }
                            painter.text(Pos2::new(box_rect.left()-4.,y0-3.),egui::Align2::RIGHT_BOTTOM,block.power_in_label(),egui::FontId::proportional(10.),crate::theme::text());
                            painter.text(Pos2::new(box_rect.right()+4.,y0-3.),egui::Align2::LEFT_BOTTOM,block.power_out_label(),egui::FontId::proportional(10.),crate::theme::text());
                            let hover=if missing {crate::i18n::format("The function block {} is not in the project.",&[block.type_name.trim()])} else if !problems.is_empty() {problems.join("\n")} else {crate::i18n::tr("Click for the function block's properties.").to_owned()};
                            let response=ui.interact(box_rect,ui.scope_id().with((index,position,"block")),Sense::click()).on_hover_text(hover);
                            if response.clicked() { selection=(index,0,None); ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Block)); ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-box"),position)); ui.ctx().data_mut(|data|data.insert_temp(properties_id,true)); if let Some(focus)=ui.memory(|memory|memory.focused()) { ui.memory_mut(|memory|memory.surrender_focus(focus)); } }
                        }
                        if let Some(timer)=&rung.timer {
                            let center=Pos2::new(right-205.,y0);
                            let box_rect=egui::Rect::from_center_size(center,Vec2::new(110.,52.));
                            if scroll_to==Some(index) && inspector_part==InspectorPart::Timer {ui.scroll_to_rect(box_rect,Some(egui::Align::Center));}
                            painter.rect_filled(box_rect,3.,crate::theme::panel());
                            painter.rect_stroke(box_rect,3.,if report.marks(index,BindingTarget::Timer){Stroke::new(1.5_f32,crate::theme::error())}else if selection.0==index && selection.2.is_none() && inspector_part==InspectorPart::Timer { Stroke::new(2_f32,crate::theme::accent()) } else { wire },egui::StrokeKind::Inside);
                            painter.text(center-Vec2::new(0.,9.),egui::Align2::CENTER_CENTER,timer.kind.label(),egui::FontId::monospace(15.),crate::theme::text());
                            painter.text(center+Vec2::new(0.,13.),egui::Align2::CENTER_CENTER,crate::i18n::format("PT {} ms", &[&timer.preset_ms.to_string()]),egui::FontId::proportional(11.),crate::theme::info());
                            painter.text(box_rect.left_center()-Vec2::new(4.,3.),egui::Align2::RIGHT_BOTTOM,"IN",egui::FontId::proportional(10.),crate::theme::text());
                            painter.text(box_rect.right_center()+Vec2::new(4.,-3.),egui::Align2::LEFT_BOTTOM,"Q",egui::FontId::proportional(10.),crate::theme::text());
                            if !timer.elapsed.is_empty() {
                                let label_rect=egui::Rect::from_min_size(box_rect.left_bottom()+Vec2::new(0.,4.),Vec2::new(110.,18.));
                                painter.with_clip_rect(label_rect).text(label_rect.left_top(),egui::Align2::LEFT_TOP,format!("ET: {}",timer.elapsed),egui::FontId::proportional(10.),crate::theme::info());
                            }
                            let response=ui.interact(box_rect,ui.scope_id().with((index,"timer")),Sense::click()).on_hover_text(crate::i18n::tr("Click for timer properties. Double-click to set up the ET variable."));
                            if response.double_clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,"ET".into());}
                            if response.clicked() { selection=(index,0,None); ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Timer)); ui.ctx().data_mut(|data|data.insert_temp(properties_id,true)); if let Some(focus)=ui.memory(|memory|memory.focused()) { ui.memory_mut(|memory|memory.surrender_focus(focus)); } }
                        }

                        painter.rect_filled(
                            egui::Rect::from_center_size(Pos2::new(x, y0), Vec2::new(45., 42.)),
                            0.,
                            crate::theme::editor(),
                        );
                        let stroke = if selection == (index, selection.1, None) && inspector_part==InspectorPart::Coil {
                            Stroke::new(2_f32, crate::theme::accent())
                        } else {
                            wire
                        };
                        for (cx, start) in [(x - 4., 120f32), (x + 4., -60f32)] {
                            let points = (0..=16)
                                .map(|step| {
                                    let angle = (start + step as f32 * 120. / 16.).to_radians();
                                    Pos2::new(cx + 18. * angle.cos(), y0 + 18. * angle.sin())
                                })
                                .collect();
                            painter.add(egui::Shape::line(points, stroke));
                        }
                        let mark = rung.coil.mark();
                        painter.text(
                            Pos2::new(x, y0),
                            egui::Align2::CENTER_CENTER,
                            mark,
                            egui::FontId::proportional(15.),
                            crate::theme::text(),
                        );
                        let coil_text = match rung.coil {
                            Coil::Jump => format!("→ {}", rung.output),
                            Coil::Return => "RETURN".to_owned(),
                            _ => rung.output.clone(),
                        };
                        painter.text(
                            Pos2::new(x, y0 - 24.),
                            egui::Align2::CENTER_BOTTOM,
                            &coil_text,
                            egui::FontId::proportional(13.),
                            crate::theme::text(),
                        );
                        if !rung.label.is_empty() {
                            painter.text(Pos2::new(x - 60., y0 - 24.), egui::Align2::RIGHT_BOTTOM, format!("{}:", rung.label), egui::FontId::proportional(12.), crate::theme::accent());
                        }
                        if let Some(value)=rung.coil.writes().then(||crate::online_values::value(ui.ctx(),&rung.output)).flatten(){crate::online_values::badge(ui,Pos2::new(x-35.,y0+20.),&format!("ld-coil-{index}"),&value);}
                        // Parallel coils: a branch down from the first coil's input, one coil per row.
                        for (number, parallel) in rung.coils.iter().enumerate() {
                            let y = y0 + (number + 1) as f32 * 76.;
                            let split = x - 50.;
                            painter.line_segment([Pos2::new(split, y0), Pos2::new(split, y)], wire);
                            painter.line_segment([Pos2::new(split, y), Pos2::new(right, y)], wire);
                            painter.rect_filled(egui::Rect::from_center_size(Pos2::new(x, y), Vec2::new(45., 42.)), 0., crate::theme::editor());
                            for (cx, start) in [(x - 4., 120f32), (x + 4., -60f32)] {
                                let points = (0..=16).map(|step| { let angle = (start + step as f32 * 120. / 16.).to_radians(); Pos2::new(cx + 18. * angle.cos(), y + 18. * angle.sin()) }).collect();
                                painter.add(egui::Shape::line(points, stroke));
                            }
                            painter.text(Pos2::new(x, y), egui::Align2::CENTER_CENTER, parallel.coil.mark(), egui::FontId::proportional(15.), crate::theme::text());
                            painter.text(Pos2::new(x, y - 24.), egui::Align2::CENTER_BOTTOM, &parallel.output, egui::FontId::proportional(13.), crate::theme::text());
                            if let Some(value) = crate::online_values::value(ui.ctx(), &parallel.output) { crate::online_values::badge(ui, Pos2::new(x - 35., y + 20.), &format!("ld-coil-{index}-{number}"), &value); }
                            let response = ui.interact(egui::Rect::from_center_size(Pos2::new(x, y), Vec2::new(100., 65.)), ui.scope_id().with((index, number, "parallel-coil")), Sense::click()).on_hover_text(crate::i18n::tr("Parallel coil. Click to select the coils of this network."));
                            procerion_ui::menu::context(&response, |ui| crate::watch_requests::menu(ui, &crate::watch_requests::names_in(&parallel.output), None));
                            if response.clicked() {
                                selection=(index,0,None);
                                ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Coil));
                                ui.ctx().data_mut(|data|data.insert_temp(properties_id,true));
                                if let Some(focus)=ui.memory(|memory| memory.focused()) { ui.memory_mut(|memory| memory.surrender_focus(focus)); }
                            }
                        }
                        if report.marks(index,BindingTarget::Coil) {
                            painter.rect_stroke(egui::Rect::from_center_size(Pos2::new(x,y0),Vec2::new(100.,65.)),3.,Stroke::new(1.5_f32,crate::theme::error()),egui::StrokeKind::Inside);
                        }
                        if scroll_to==Some(index) && inspector_part==InspectorPart::Coil {ui.scroll_to_rect(egui::Rect::from_center_size(Pos2::new(x,y0),Vec2::new(100.,65.)),Some(egui::Align::Center));}
                        let response=ui.interact(egui::Rect::from_center_size(Pos2::new(x,y0),Vec2::new(100.,65.)),ui.scope_id().with((index,"coil")),Sense::click()).on_hover_text(crate::i18n::tr("Click to select. Double-click to set up the coil variable. Right-click to change coil type."));
                        if response.clicked() || response.secondary_clicked() {
                            selection=(index,0,None);
                            ui.ctx().data_mut(|data|data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Coil));
                            ui.ctx().data_mut(|data|data.insert_temp(properties_id,true));
                            if let Some(focus)=ui.memory(|memory| memory.focused()) { ui.memory_mut(|memory| memory.surrender_focus(focus)); }
                        }
                        if response.double_clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,"Coil variable".into());}
                        procerion_ui::menu::context(&response, |ui| {
                            if ui.button(crate::i18n::tr("Variables / declaration…")).clicked() {crate::ladder_variables::request_field(ui.ctx(),editor_id,index,"Coil variable".into());procerion_ui::menu::close(ui);}
                            ui.label(&rung.output);
                            crate::watch_requests::menu(ui,&crate::watch_requests::names_in(&rung.output),None);
                            ui.separator();
                            ui.add_enabled_ui(editable,|ui| {
                            for coil in Coil::ALL {
                                if ui.selectable_label(rung.coil==coil,crate::i18n::tr(coil.label())).clicked() { coil_action=Some((index,coil)); procerion_ui::menu::close(ui); }
                            }
                        }); });
                    })
                    });
                    let frame=network_scope.inner;
                    if network_scope.response.clicked() {
                        selection=(index,0,None);inspector_part=InspectorPart::Network;
                        ui.ctx().data_mut(|data| {data.insert_temp(editor_id.with("ladder-part"),InspectorPart::Network);data.insert_temp(properties_id,true);});
                        if let Some(focus)=ui.memory(|memory|memory.focused()) {ui.memory_mut(|memory|memory.surrender_focus(focus));}
                        ui.ctx().request_repaint();
                    }
                    if editable {
                        if let Some(drag)=egui::DragAndDrop::payload::<PaletteStageDrag>(ui.ctx()).filter(|drag|drag.scope==editor_id && drag.action.stage_label().is_some()) {
                            if ui.input(|input|input.pointer.interact_pos().is_some_and(|pointer|frame.response.rect.intersect(ui.clip_rect()).contains(pointer))) {
                                stage_hover=Some(index);
                                ui.painter().rect_stroke(frame.response.rect,3.,Stroke::new(2_f32,crate::theme::accent()),egui::StrokeKind::Inside);
                                if ui.input(|input|input.pointer.primary_released()) {stage_drop=Some((index,match drag.action {PaletteAction::Timer(kind)=>PaletteAction::NetworkTimer(kind),PaletteAction::Counter(kind)=>PaletteAction::NetworkCounter(kind),PaletteAction::Block=>PaletteAction::NetworkBlock,action=>action}));egui::DragAndDrop::clear_payload(ui.ctx());}
                            }
                        }
                    }
                    if editable && can_duplicate && egui::DragAndDrop::payload::<PaletteNetworkDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id) {
                        if let Some(pointer)=ui.input(|input|input.pointer.interact_pos()).filter(|pointer|frame.response.rect.intersect(ui.clip_rect()).contains(*pointer)) {
                            let before=pointer.y<frame.response.rect.center().y;
                            let position=index+usize::from(!before);network_hover=Some(position);
                            ui.painter().hline(frame.response.rect.x_range(),if before {frame.response.rect.top()} else {frame.response.rect.bottom()},Stroke::new(3_f32,crate::theme::accent()));
                            if ui.input(|input|input.pointer.primary_released()) {insert_rung=Some(position);palette_network_insert=true;egui::DragAndDrop::clear_payload(ui.ctx());}
                        }
                    }
                    if editable && folds.collapsed.contains(&index) {
                        let valid_drag=egui::DragAndDrop::payload::<ContactDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id && drag.snapshot==drag_snapshot) || egui::DragAndDrop::payload::<PaletteContactDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id);
                        let hovered=ui.input(|input|input.pointer.primary_down() && input.pointer.interact_pos().is_some_and(|pointer|frame.response.rect.intersect(ui.clip_rect()).contains(pointer)));
                        if valid_drag && hovered {
                            hover_expand_target=Some(index);
                            contact_feedback=ContactDropFeedback::Expand;
                            ui.painter().rect_stroke(frame.response.rect,3.,Stroke::new(2_f32,crate::theme::accent()),egui::StrokeKind::Inside);
                            frame.response.clone().on_hover_text(crate::i18n::tr("Hold here to expand this network and place the contact in a branch."));
                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(40));
                        }
                    }
                    if editable {
                        if let Some(drag) = frame.response.dnd_hover_payload::<NetworkDrag>() {
                            if drag.scope==editor_id && drag.source!=index {
                                let before=ui.input(|input|input.pointer.interact_pos()).is_some_and(|pos|pos.y<frame.response.rect.center().y);
                                ui.painter().hline(frame.response.rect.x_range(),if before {frame.response.rect.top()}else{frame.response.rect.bottom()},Stroke::new(3_f32,crate::theme::accent()));
                            }
                        }
                        // Only consume this editor's payload; other editors may have active drags.
                        if frame.response.dnd_hover_payload::<NetworkDrag>().is_some_and(|drag|drag.scope==editor_id) {
                            if let Some(drag)=frame.response.dnd_release_payload::<NetworkDrag>() {
                                let before=ui.input(|input|input.pointer.interact_pos()).is_some_and(|pos|pos.y<frame.response.rect.center().y);
                                drop_rung=Some((drag,index,before));
                            }
                        }
                    }
                }
                let footer=crate::theme::add_network(ui,editable && self.rungs.len()<128);
                if footer.clicked() {insert_rung=Some(self.rungs.len());}
                if editable && self.rungs.len()<128 && egui::DragAndDrop::payload::<PaletteNetworkDrag>(ui.ctx()).is_some_and(|drag|drag.scope==editor_id) && ui.input(|input|input.pointer.interact_pos().is_some_and(|pointer|footer.rect.intersect(ui.clip_rect()).contains(pointer))) {
                    network_hover=Some(self.rungs.len());
                    ui.painter().rect_stroke(footer.rect,3.,Stroke::new(2_f32,crate::theme::accent()),egui::StrokeKind::Inside);
                    if ui.input(|input|input.pointer.primary_released()) {insert_rung=Some(self.rungs.len());palette_network_insert=true;egui::DragAndDrop::clear_payload(ui.ctx());}
                }
            });
        if egui::DragAndDrop::payload::<PaletteNetworkDrag>(ui.ctx())
            .is_some_and(|drag| drag.scope == editor_id)
        {
            if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                ui.ctx().set_cursor_icon(if network_hover.is_some() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::NotAllowed
                });
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    editor_id.with("network-insert-preview"),
                ));
                let screen = ui.ctx().content_rect();
                let position = Pos2::new(
                    (pointer.x + 16.)
                        .min(screen.right() - 285.)
                        .max(screen.left()),
                    (pointer.y + 18.)
                        .min(screen.bottom() - 82.)
                        .max(screen.top()),
                );
                let rect = egui::Rect::from_min_size(position, Vec2::new(285., 82.));
                painter.rect_filled(rect, 4., crate::theme::panel().gamma_multiply(0.85));
                painter.rect_stroke(
                    rect,
                    4.,
                    Stroke::new(1_f32, crate::theme::accent()),
                    egui::StrokeKind::Inside,
                );
                let target = if !can_duplicate {
                    crate::i18n::tr("Maximum 128 networks").into()
                } else {
                    network_hover.map_or_else(
                        || crate::i18n::tr("Drop above/below a network or on Add network").into(),
                        |index| crate::i18n::format("Insert at position {}", &[&(index + 1).to_string()]),
                    )
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}\n{target}", crate::i18n::tr("New network")),
                    egui::FontId::proportional(13.),
                    crate::theme::text(),
                );
            }
        }
        if editable {
            if let Some((network, action)) = stage_drop {
                if let Some((target, part)) = self.apply_palette(action, (network, 0, None), false)
                {
                    selection = target;
                    editing = None;
                    folds.reveal(network);
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), part);
                        data.insert_temp(editor_id.with("ladder-scroll"), network);
                        data.insert_temp(properties_id, true);
                    });
                }
            }
        }
        if let Some(drag) = egui::DragAndDrop::payload::<PaletteStageDrag>(ui.ctx())
            .filter(|drag| drag.scope == editor_id)
        {
            if let (Some(pointer), Some(label)) = (
                ui.input(|input| input.pointer.interact_pos()),
                drag.action.stage_label(),
            ) {
                ui.ctx().set_cursor_icon(if stage_hover.is_some() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::NotAllowed
                });
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    editor_id.with("stage-drag-preview"),
                ));
                let screen = ui.ctx().content_rect();
                let position = Pos2::new(
                    (pointer.x + 16.)
                        .min(screen.right() - 285.)
                        .max(screen.left()),
                    (pointer.y + 18.)
                        .min(screen.bottom() - 82.)
                        .max(screen.top()),
                );
                let rect = egui::Rect::from_min_size(position, Vec2::new(285., 82.));
                painter.rect_filled(rect, 4., crate::theme::panel().gamma_multiply(0.85));
                painter.rect_stroke(
                    rect,
                    4.,
                    Stroke::new(1_f32, crate::theme::accent()),
                    egui::StrokeKind::Inside,
                );
                let target = stage_hover.map_or_else(
                    || crate::i18n::tr("Drop on a network · Esc to cancel").into(),
                    |index| crate::i18n::format("Set shared stage · Network {}", &[&(index + 1).to_string()]),
                );
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!(
                        "{label}\n{target}\n{}",
                        crate::i18n::tr("Existing settings are retained where valid")
                    ),
                    egui::FontId::proportional(13.),
                    crate::theme::text(),
                );
            }
        }
        let expand_id = editor_id.with("contact-hover-expand");
        let mut expand = ui
            .ctx()
            .data_mut(|data| data.get_temp::<ContactHoverExpand>(expand_id))
            .unwrap_or_default();
        if let Some(index) = expand.update(hover_expand_target, ui.input(|input| input.time)) {
            folds.reveal(index);
            ui.ctx().request_repaint();
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(expand_id, expand));
        let existing_preview = egui::DragAndDrop::payload::<ContactDrag>(ui.ctx())
            .filter(|drag| drag.scope == editor_id)
            .and_then(|drag| {
                drag.snapshot
                    .copy_contact(drag.source)
                    .map(|contact| (contact, drag.snapshot != drag_snapshot, false))
            });
        let preview = existing_preview.or_else(|| {
            egui::DragAndDrop::payload::<PaletteContactDrag>(ui.ctx())
                .filter(|drag| drag.scope == editor_id)
                .map(|drag| (drag.contact.clone(), false, true))
        });
        if let Some((contact, changed, palette)) = preview {
            if let Some(pointer) = ui.input(|input| input.pointer.interact_pos()) {
                if changed {
                    contact_feedback = ContactDropFeedback::Changed;
                }
                let valid = matches!(contact_feedback, ContactDropFeedback::Ready { .. });
                ui.ctx().set_cursor_icon(if valid {
                    egui::CursorIcon::Grabbing
                } else if contact_feedback == ContactDropFeedback::Expand {
                    egui::CursorIcon::Progress
                } else {
                    egui::CursorIcon::NotAllowed
                });
                let color = if matches!(
                    contact_feedback,
                    ContactDropFeedback::Full | ContactDropFeedback::Changed
                ) {
                    crate::theme::error()
                } else {
                    crate::theme::accent()
                };
                let painter = ui.ctx().layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    editor_id.with("contact-drag-preview"),
                ));
                let screen = ui.ctx().content_rect();
                let position = Pos2::new(
                    (pointer.x + 16.)
                        .min(screen.right() - 285.)
                        .max(screen.left()),
                    (pointer.y + 18.)
                        .min(screen.bottom() - 82.)
                        .max(screen.top()),
                );
                let rect = egui::Rect::from_min_size(position, Vec2::new(285., 82.));
                painter.rect_filled(rect, 4., crate::theme::panel().gamma_multiply(0.85));
                painter.rect_stroke(
                    rect,
                    4.,
                    Stroke::new(1_f32, color),
                    egui::StrokeKind::Inside,
                );
                let symbol = match contact.edge {
                    _ if contact.is_box() => "[ ]",
                    Edge::Rising => "|P|",
                    Edge::Falling => "|N|",
                    Edge::FallingInitialPulse => "|N*|",
                    Edge::Level => {
                        if contact.normally_closed {
                            "|/|"
                        } else {
                            "| |"
                        }
                    }
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!(
                        "{}\n{symbol}  {}\n{}",
                        if palette {
                            crate::i18n::tr("Insert contact")
                        } else if ui.input(|input| input.modifiers.command) {
                            crate::i18n::tr("+ Copy contact")
                        } else {
                            crate::i18n::tr("Move contact · Ctrl to copy")
                        },
                        contact.caption(),
                        contact_feedback.text()
                    ),
                    egui::FontId::proportional(13.),
                    crate::theme::text(),
                );
            }
        }
        if editable {
            if let Some((drag, target, slot, copy)) = drop_contact {
                let result = if copy {
                    self.copy_drag_contact(&drag, editor_id, target, slot)
                } else {
                    self.drop_contact(&drag, editor_id, target, slot)
                };
                if let Some(moved) = result {
                    selection = moved;
                    inspector_part = InspectorPart::Contact;
                    editing = None;
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                        data.insert_temp(properties_id, true);
                        data.insert_temp(editor_id.with("ladder-scroll"), target.0);
                    });
                }
            }
        }
        if editable {
            if let Some(position) = insert_rung {
                if let Some(index) = self.insert_network(position) {
                    selection = (index, 0, None);
                    if palette_network_insert {
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(editor_id.with("ladder-network-variables"), index)
                        });
                    }
                    inspector_part = InspectorPart::Network;
                    editing = None;
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                        data.insert_temp(editor_id.with("ladder-scroll"), index);
                        data.insert_temp(properties_id, true);
                    });
                }
            }
        }
        if let Some((drag, target, before_drop)) = drop_rung {
            if let Some(index) = self.drop_network(&drag, editor_id, target, before_drop) {
                selection = (index, 0, None);
                inspector_part = InspectorPart::Network;
                ui.ctx().data_mut(|data| {
                    data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                    data.insert_temp(properties_id, true);
                });
                editing = None;
            }
        }
        if editable {
            if let Some((target, before_contact)) = paste_contact_target {
                if let Some(contact) = contact_clipboard.clone() {
                    if let Some(index) = self.paste_contact(target, before_contact, contact) {
                        selection = (target.0, target.1, Some(index));
                        inspector_part = InspectorPart::Contact;
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                            data.insert_temp(properties_id, true);
                            data.insert_temp(editor_id.with("ladder-scroll"), target.0);
                        });
                    }
                }
            }
        }
        if editable {
            if let Some(target) = cut_contact_target {
                if let Some(contact) = self.cut_contact(target) {
                    contact_clipboard = Some(contact);
                    selection = (target.0, target.1, None);
                    inspector_part = InspectorPart::Network;
                    editing = None;
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), inspector_part)
                    });
                }
            }
        }
        if editable {
            if let (Some((network, after)), Some(branch)) =
                (paste_branch_target, branch_clipboard.as_ref())
            {
                if let Some(index) = self.paste_branch(network, after, branch) {
                    selection = (network, index, None);
                    inspector_part = InspectorPart::Network;
                    editing = None;
                    folds.reveal(network);
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                        data.insert_temp(editor_id.with("ladder-scroll"), network);
                        data.insert_temp(properties_id, true);
                    });
                }
            }
        }
        if let Some(branch) = branch_clipboard {
            ui.ctx()
                .data_mut(|data| data.insert_temp(branch_clipboard_id(), branch));
        }
        if let Some(contact) = contact_clipboard {
            ui.ctx()
                .data_mut(|data| data.insert_temp(contact_clipboard_id(), contact));
        }
        if editable {
            if let Some((network, branch, position, contact)) = insert_branch_contact {
                let of_box = contact.is_box();
                if let Some(index) = self.insert_branch_contact(network, branch, position, contact)
                {
                    selection = (network, branch, Some(index));
                    inspector_part = InspectorPart::Contact;
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), inspector_part);
                        data.insert_temp(properties_id, true);
                        data.insert_temp(editor_id.with("ladder-scroll"), network);
                    });
                    if !of_box {
                        crate::ladder_variables::request_field(
                            ui.ctx(),
                            editor_id,
                            network,
                            crate::i18n::format("Branch {} · Contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()]),
                        );
                    }
                }
            }
        }
        if let Some((network, branch, index, command)) = contact_action {
            if let Some(contact) = self.edit_contact(network, branch, index, command) {
                selection = (network, branch, contact);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(properties_id, true));
            }
        }
        if let Some((network, branch, command)) = branch_action {
            if let Some(branch) = self.edit_branch(network, branch, command) {
                selection = (network, branch, None);
                ui.ctx()
                    .data_mut(|data| data.insert_temp(properties_id, true));
            }
        }
        if let Some((network, coil)) = coil_action {
            if let Some(rung) = self.rungs.get_mut(network) {
                rung.coil = coil;
                selection = (network, 0, None);
            }
        }
        self.raise_schema();
        if let Some(clipboard) = paste_rung {
            let after = (selection.0 < self.rungs.len()).then_some(selection.0);
            match self.paste_network(after, &clipboard) {
                Ok(index) => {
                    selection = (index, 0, None);
                    clipboard_error = None;
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(editor_id.with("ladder-part"), InspectorPart::Network);
                        data.insert_temp(editor_id.with("ladder-scroll"), index);
                        data.insert_temp(properties_id, true);
                    });
                }
                Err(error) => clipboard_error = Some(error),
            }
        }
        ui.ctx().data_mut(|data| {
            if let Some(error) = clipboard_error {
                data.insert_temp(error_id, error);
            } else {
                data.remove_temp::<String>(error_id);
            }
        });
        if let Some(index) = duplicate_rung {
            if let Some(copy) = self.duplicate_network(index) {
                selection = (copy, 0, None);
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(insert_id, insert_before));
        if let Some(index) = delete_rung {
            self.rungs.remove(index);
            selection = (0, 0, None);
        }
        if let Some((from, to)) = move_rung {
            if let Some(index) = self.move_network(from, to) {
                selection = (index, 0, None);
            }
        }
        if editable {
            self.upgrade_schema();
            // Pointer actions finish typing sessions and form separate undo steps.
            if ui.input(|input| input.pointer.any_click()) {
                editing = None;
            }
            // Preserve inspector typing while the canvas is unchanged; structural
            // canvas edits must finish that typing group and get their own step.
            let editing = if before == *self {
                editing.or_else(|| ui.memory(|memory| memory.focused()))
            } else {
                editing
            };
            history.observe(before, self, editing);
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(selected_id, selection));
        folds.reconcile(&self.rungs);
        ui.ctx().data_mut(|data| data.insert_temp(folds_id, folds));
        match self.compile(name, declarations) {
            Ok(source) => {
                if st_open {
                    let response=egui::Modal::new(st_dialog_id).show(ui.ctx(),|ui| {
                        ui.set_width(680_f32.min((ui.ctx().content_rect().width()-60.).max(200.)));
                        ui.heading(crate::i18n::format("Generated Structured Text · {}", &[name]));
                        ui.weak(crate::i18n::tr("Read-only output generated from this Ladder diagram and its declarations."));
                        egui::ScrollArea::both().max_height((ui.ctx().content_rect().height()*0.6).max(120.)).show(ui,|ui| {ui.monospace(&source);});
                        if ui.button(crate::i18n::tr("Copy ST")).clicked() {ui.ctx().copy_text(source.clone());}
                        if ui.button(crate::i18n::tr("Close")).clicked() {st_open=false;}
                    });
                    if response.should_close() {
                        st_open = false;
                    }
                }
            }
            Err(error) => {
                if st_open {
                    let response = egui::Modal::new(st_dialog_id).show(ui.ctx(), |ui| {
                        ui.heading(crate::i18n::tr("Structured Text unavailable"));
                        ui.colored_label(crate::theme::error(), &error);
                        if ui.button(crate::i18n::tr("Close")).clicked() {
                            st_open = false;
                        }
                    });
                    if response.should_close() {
                        st_open = false;
                    }
                }
            }
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(st_dialog_id, st_open));
    }
}
/// The editor's own work on a Ladder document.
trait LadderInternals: Sized {
    fn edit_contact(
        &mut self,
        network: usize,
        branch: usize,
        index: usize,
        command: ContactCommand,
    ) -> Option<Option<usize>>;
    fn edit_branch(
        &mut self,
        network: usize,
        index: usize,
        command: BranchCommand,
    ) -> Option<usize>;
    fn navigate_contact(
        &self,
        selection: LadderSelection,
        key: egui::Key,
    ) -> Option<LadderSelection>;
    fn paste_branch(&mut self, network: usize, after: usize, branch: &Branch) -> Option<usize>;
    fn copy_network(&self, index: usize) -> Result<NetworkClipboard, String>;
    fn paste_network(
        &mut self,
        after: Option<usize>,
        clipboard: &NetworkClipboard,
    ) -> Result<usize, String>;
    fn preview_rebind(
        &self,
        source: &str,
        destination: &str,
        declarations: &str,
        include_disabled: bool,
    ) -> Result<(Self, Vec<RebindHit>), String>;
    fn rebind_window(
        &mut self,
        ui: &mut egui::Ui,
        declarations: &str,
        editable: bool,
        editor_id: egui::Id,
    ) -> Option<(usize, BindingTarget)>;
    fn insert_network(&mut self, position: usize) -> Option<usize>;
    fn copy_contact(&self, selection: LadderSelection) -> Option<Contact>;
    fn paste_contact(
        &mut self,
        selection: LadderSelection,
        before: bool,
        contact: Contact,
    ) -> Option<usize>;
    fn insert_branch_contact(
        &mut self,
        network: usize,
        branch: usize,
        position: Option<usize>,
        contact: Contact,
    ) -> Option<usize>;
    fn cut_contact(&mut self, selection: LadderSelection) -> Option<Contact>;
    fn copy_drag_contact(
        &mut self,
        drag: &ContactDrag,
        scope: egui::Id,
        target: (usize, usize),
        slot: usize,
    ) -> Option<LadderSelection>;
    fn drop_contact(
        &mut self,
        drag: &ContactDrag,
        scope: egui::Id,
        target: (usize, usize),
        slot: usize,
    ) -> Option<LadderSelection>;
    fn move_network(&mut self, source: usize, destination: usize) -> Option<usize>;
    fn drop_network(
        &mut self,
        drag: &NetworkDrag,
        scope: egui::Id,
        target: usize,
        before: bool,
    ) -> Option<usize>;
    fn duplicate_network(&mut self, index: usize) -> Option<usize>;
    fn network_matches(&self, query: &str) -> Vec<usize>;
    fn network_navigation(
        &self,
        ui: &mut egui::Ui,
        editor_id: egui::Id,
        selected: usize,
    ) -> Option<usize>;
    #[cfg(test)]
    fn search(&self, query: &str) -> Vec<SearchHit>;
    fn search_filtered(&self, query: &str, filter: SearchFilter) -> Vec<SearchHit>;
    fn search_window(
        &self,
        ui: &mut egui::Ui,
        editor_id: egui::Id,
        requested: bool,
    ) -> Option<SearchHit>;
    fn binding_report(&self, declarations: &str) -> BindingReport;
}
impl LadderInternals for Document {
    fn edit_contact(
        &mut self,
        network: usize,
        branch: usize,
        index: usize,
        command: ContactCommand,
    ) -> Option<Option<usize>> {
        let branch = self.rungs.get_mut(network)?.branches.get_mut(branch)?;
        let contact = branch.get(index)?;
        if contact.is_box() && matches!(command, ContactCommand::SetClosed(_) | ContactCommand::SetEdge(_)) {
            return None;
        }
        match command {
            ContactCommand::SetClosed(closed) => {
                branch[index].normally_closed = closed;
                branch[index].edge = Edge::Level;
                Some(Some(index))
            }
            ContactCommand::SetEdge(edge) => {
                branch[index].edge = edge;
                branch[index].normally_closed = false;
                if edge != Edge::Level {
                    self.schema_version = self.schema_version.max(if edge == Edge::FallingInitialPulse { 9 } else { 2 });
                }
                Some(Some(index))
            }
            ContactCommand::Insert { before, closed } => {
                // Beside a box the new contact has no variable to take over.
                let variable = contact.variable.clone();
                branch
                    .insert_contact(
                        Some(index),
                        before,
                        Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                            variable,
                            normally_closed: closed,
                            edge: Default::default(),
                        },
                    )
                    .map(Some)
            }
            ContactCommand::Move(delta) => branch.move_contact(index, delta).map(Some),
            ContactCommand::Duplicate => {
                let mut copy = contact.clone();
                // Two boxes of a network cannot call the same instance.
                if let Some(block) = &mut copy.block {
                    block.instance.clear();
                }
                branch.insert_contact(Some(index), false, copy).map(Some)
            }
            ContactCommand::Delete => {
                branch.contacts.remove(index);
                Some(None)
            }
        }
    }
    fn edit_branch(
        &mut self,
        network: usize,
        index: usize,
        command: BranchCommand,
    ) -> Option<usize> {
        let rung = self.rungs.get_mut(network)?;
        if index >= rung.branches.len() {
            return None;
        }
        match command {
            BranchCommand::Duplicate => {
                if rung.branches.len() >= 16 {
                    return None;
                }
                rung.branches
                    .insert(index + 1, rung.branches[index].clone());
                Some(index + 1)
            }
            BranchCommand::Move(delta) => {
                let target = index.checked_add_signed(delta)?;
                if target >= rung.branches.len() {
                    return None;
                }
                rung.branches.swap(index, target);
                Some(target)
            }
            BranchCommand::Delete => {
                if rung.branches.len() == 1 {
                    return None;
                }
                rung.branches.remove(index);
                Some(index.min(rung.branches.len() - 1))
            }
        }
    }
    fn navigate_contact(
        &self,
        selection: LadderSelection,
        key: egui::Key,
    ) -> Option<LadderSelection> {
        let branch = self.rungs.get(selection.0)?.branches.get(selection.1)?;
        if selection.2.is_some_and(|index| index >= branch.len()) {
            return None;
        }
        let mut target = selection;
        match key {
            egui::Key::Home => target.2 = (!branch.is_empty()).then_some(0),
            egui::Key::End => target.2 = branch.len().checked_sub(1),
            egui::Key::ArrowLeft => {
                target.2 = Some(match selection.2 {
                    Some(index) => index.checked_sub(1)?,
                    None if !branch.is_empty() => 0,
                    _ => return None,
                })
            }
            egui::Key::ArrowRight => {
                target.2 = Some(match selection.2 {
                    Some(index) if index + 1 < branch.len() => index + 1,
                    None if !branch.is_empty() => 0,
                    _ => return None,
                })
            }
            egui::Key::ArrowUp | egui::Key::ArrowDown => {
                let rows = self
                    .rungs
                    .iter()
                    .enumerate()
                    .flat_map(|(network, rung)| {
                        rung.branches
                            .iter()
                            .enumerate()
                            .map(move |(branch, contacts)| ((network, branch), contacts.len()))
                    })
                    .collect::<Vec<_>>();
                let row = rows
                    .iter()
                    .position(|(position, _)| *position == (selection.0, selection.1))?;
                let next =
                    row.checked_add_signed(if key == egui::Key::ArrowUp { -1 } else { 1 })?;
                let ((network, branch), len) = *rows.get(next)?;
                target = (
                    network,
                    branch,
                    if len == 0 {
                        None
                    } else {
                        Some(selection.2.unwrap_or(0).min(len - 1))
                    },
                );
            }
            _ => return None,
        }
        (target != selection).then_some(target)
    }

    fn paste_branch(&mut self, network: usize, after: usize, branch: &Branch) -> Option<usize> {
        let rung = self.rungs.get(network)?;
        if rung.branches.len() >= 16 || after >= rung.branches.len() || branch.len() > 32 {
            return None;
        }
        let mut candidate = self.clone();
        candidate.rungs[network]
            .branches
            .insert(after + 1, branch.clone());
        candidate.upgrade_schema();
        candidate.validate().ok()?;
        *self = candidate;
        Some(after + 1)
    }

    fn copy_network(&self, index: usize) -> Result<NetworkClipboard, String> {
        if !(1..=MAX_SCHEMA).contains(&self.schema_version) {
            return Err(crate::i18n::tr("Unsupported source Ladder schema").into());
        }
        let rung = self
            .rungs
            .get(index)
            .ok_or(crate::i18n::tr("Select a network to copy"))?
            .clone();
        let mut snapshot = Document {
            schema_version: 1,
            rungs: vec![rung.clone()],
        };
        snapshot.upgrade_schema();
        snapshot.validate()?;
        Ok(NetworkClipboard {
            rung,
            schema: snapshot.schema_version,
        })
    }
    fn paste_network(
        &mut self,
        after: Option<usize>,
        clipboard: &NetworkClipboard,
    ) -> Result<usize, String> {
        if !(1..=MAX_SCHEMA).contains(&self.schema_version) {
            return Err(crate::i18n::tr("Unsupported destination Ladder schema").into());
        }
        if self.rungs.len() >= 128 {
            return Err(crate::i18n::tr("A Ladder document can contain at most 128 networks").into());
        }
        let index = match after {
            Some(index) if index < self.rungs.len() => index + 1,
            Some(_) => return Err(crate::i18n::tr("The selected destination network no longer exists").into()),
            None => self.rungs.len(),
        };
        let mut rung = clipboard.rung.clone();
        // A network cut out and put back is the same diagram; a copy is a new one.
        if self.rungs.iter().any(|r| r.uid == rung.uid) {
            rung.uid.clear();
        }
        while rung.name.len() > 121 {
            rung.name.pop();
        }
        rung.name.push_str(" (copy)");
        let schema = self.schema_version.max(clipboard.schema);
        Document {
            schema_version: schema,
            rungs: vec![rung.clone()],
        }
        .validate()?;
        self.rungs.insert(index, rung);
        self.schema_version = schema;
        Ok(index)
    }
    fn preview_rebind(
        &self,
        source: &str,
        destination: &str,
        declarations: &str,
        include_disabled: bool,
    ) -> Result<(Self, Vec<RebindHit>), String> {
        self.validate()?;
        let source = source.trim();
        if source.is_empty()
            || source.eq_ignore_ascii_case("TRUE")
            || source.eq_ignore_ascii_case("FALSE")
        {
            return Err(crate::i18n::tr("Enter a variable name; constants cannot be rebound.").into());
        }
        let variables = members(declarations)?;
        let (destination, _) = variables
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(destination.trim()))
            .ok_or_else(|| crate::i18n::tr("Choose an existing declared destination variable.").to_owned())?;
        if source.eq_ignore_ascii_case(destination) {
            return Err(crate::i18n::tr("Choose a different destination variable.").into());
        }
        let mut candidate = self.clone();
        let mut hits = vec![];
        for (network, rung) in candidate.rungs.iter_mut().enumerate() {
            if !include_disabled && !rung.enabled {
                continue;
            }
            let mut replace = |value: &mut String,
                               mode: BindingMode,
                               field: String,
                               target: BindingTarget|
             -> Result<(), String> {
                if !value.trim().eq_ignore_ascii_case(source) {
                    return Ok(());
                }
                if let Some(error) = mode.error(&variables, destination) {
                    return Err(crate::i18n::format("Network {} - {}: {}", &[&(network + 1).to_string(), &field.to_string(), &error.to_string()]));
                }
                *value = destination.clone();
                hits.push(RebindHit {
                    network,
                    field,
                    target,
                });
                Ok(())
            };
            if rung.coil.writes() {
                replace(
                    &mut rung.output,
                    BindingMode::RequiredBool,
                    crate::i18n::tr("Output coil").to_owned(),
                    BindingTarget::Coil,
                )?;
            }
            for (number, coil) in rung.coils.iter_mut().enumerate() {
                replace(
                    &mut coil.output,
                    BindingMode::RequiredBool,
                    crate::i18n::format("Coil {}", &[&(number + 2).to_string()]),
                    BindingTarget::Coil,
                )?;
            }
            for (branch, contacts) in rung.branches.iter_mut().enumerate() {
                for (contact_index, contact) in contacts.iter_mut().enumerate() {
                    let target = BindingTarget::Contact { branch, index: contact_index };
                    if let Some(counter) = &mut contact.counter {
                        let place = crate::i18n::format("Branch {}, contact {}", &[&(branch + 1).to_string(), &(contact_index + 1).to_string()]);
                        let control = counter.control_label();
                        for (pin, mode, value) in [(control, BindingMode::Control, &mut counter.control), ("CV", BindingMode::OptionalInt, &mut counter.value), ("CD", BindingMode::Control, &mut counter.down), ("LD", BindingMode::Control, &mut counter.load)] {
                            replace(value, mode, format!("{place} {pin}"), target)?;
                        }
                    }
                    if contact.is_box() {
                        continue;
                    }
                    replace(
                        &mut contact.variable,
                        BindingMode::RequiredBool,
                        crate::i18n::format("Branch {}, contact {}", &[&(branch + 1).to_string(), &(contact_index + 1).to_string()]),
                        BindingTarget::Contact {
                            branch,
                            index: contact_index,
                        },
                    )?;
                    contact.for_each_nested_mut(&mut |place, inner| {
                        replace(
                            &mut inner.variable,
                            BindingMode::RequiredBool,
                            crate::i18n::format("Branch {}, contact {}, {}", &[&(branch + 1).to_string(), &(contact_index + 1).to_string(), place]),
                            BindingTarget::Contact { branch, index: contact_index },
                        )
                    })?;
                }
            }
            if let Some(counter) = &mut rung.counter {
                replace(
                    &mut counter.control,
                    BindingMode::Control,
                    if counter.kind == CounterKind::Ctd {
                        "Counter LD"
                    } else {
                        "Counter R"
                    }
                    .into(),
                    BindingTarget::Counter,
                )?;
                replace(
                    &mut counter.value,
                    BindingMode::OptionalInt,
                    "Counter CV".into(),
                    BindingTarget::Counter,
                )?;
                if counter.kind == CounterKind::Ctud {
                    replace(
                        &mut counter.down,
                        BindingMode::Control,
                        "Counter CD".into(),
                        BindingTarget::Counter,
                    )?;
                    replace(
                        &mut counter.load,
                        BindingMode::Control,
                        "Counter LD".into(),
                        BindingTarget::Counter,
                    )?;
                }
            }
            if let Some(comparison) = &mut rung.comparison {
                replace(
                    &mut comparison.left,
                    BindingMode::IntOperand,
                    "Comparison IN1".into(),
                    BindingTarget::ComparisonLeft,
                )?;
                replace(
                    &mut comparison.right,
                    BindingMode::IntOperand,
                    "Comparison IN2".into(),
                    BindingTarget::ComparisonRight,
                )?;
            }
            if let Some(timer) = &mut rung.timer {
                replace(
                    &mut timer.elapsed,
                    BindingMode::OptionalTime,
                    "Timer ET".into(),
                    BindingTarget::Timer,
                )?;
            }
            // A box's instance and its pins: the destination must have the pin's type (the
            // block's type for the instance) when the block's interface is known.
            let destination_type = variables.iter().find(|(name, _)| *name == destination).map(|(_, kind)| kind.trim().to_owned()).unwrap_or_default();
            let mut boxes = Vec::new();
            for (branch, contacts) in rung.branches.iter_mut().enumerate() {
                for (index, block) in contacts.iter_mut().enumerate().filter_map(|(index, contact)| contact.block.as_deref_mut().map(|block| (index, block))) {
                    let place = crate::i18n::format("Branch {}, contact {}", &[&(branch + 1).to_string(), &(index + 1).to_string()]);
                    boxes.push((BindingTarget::Contact { branch, index }, format!("{place}: {}", block.type_name.trim()), block));
                }
            }
            for (position, block) in rung.block.iter_mut().chain(rung.more_blocks.iter_mut()).enumerate() {
                let name = crate::i18n::format("Function block {} {}", &[&(position + 1).to_string(), block.type_name.trim()]);
                boxes.push((BindingTarget::Block(position), name, block));
            }
            for (target, name, block) in boxes {
                let interface = crate::ladder_blocks::find(&block.type_name);
                let type_name = block.type_name.trim().to_owned();
                let mut fields: Vec<(String, Option<String>, &mut String)> = Vec::new();
                fields.push(("instance".into(), Some(type_name.clone()), &mut block.instance));
                for (pin, value) in block.inputs.iter_mut().chain(block.outputs.iter_mut()) {
                    let kind = interface.as_ref().and_then(|i| i.pin(pin)).map(|p| p.datatype.clone());
                    fields.push((pin.clone(), kind, value));
                }
                for (pin, wanted, value) in fields {
                    if !value.trim().eq_ignore_ascii_case(source) || crate::ladder_blocks::literal(value.trim()) {
                        continue;
                    }
                    let field = format!("{name}.{pin}");
                    if let Some(wanted) = wanted.filter(|wanted| !wanted.trim().eq_ignore_ascii_case(&destination_type)) {
                        return Err(crate::i18n::format("Network {} - {}: '{}' is {}, the pin takes {}.", &[&(network + 1).to_string(), &field.to_string(), &destination.to_string(), &destination_type.to_string(), &wanted.to_string()]));
                    }
                    *value = destination.clone();
                    hits.push(RebindHit { network, field, target });
                }
            }
        }
        Ok((candidate, hits))
    }

    fn rebind_window(
        &mut self,
        ui: &mut egui::Ui,
        declarations: &str,
        editable: bool,
        editor_id: egui::Id,
    ) -> Option<(usize, BindingTarget)> {
        let id = editor_id.with("ladder-rebind");
        let mut state = ui
            .ctx()
            .data_mut(|data| data.get_temp::<RebindState>(id))
            .unwrap_or_default();
        if !state.open {
            return None;
        }
        let mut open = true;
        let mut applied = false;
        let mut chosen = None;
        egui::Window::new(crate::i18n::tr("Rebind Ladder variable")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).id(id).open(&mut open).default_width(540.).resizable(true).show(ui.ctx(),|ui| {
            ui.label(crate::i18n::tr("Replace exact variable bindings in this Ladder object. Declarations and ST code are unchanged."));
            ui.label(crate::i18n::tr("Source variable"));ui.add(crate::theme::field(&mut state.source));
            ui.label(crate::i18n::tr("Destination variable"));ui.add(crate::theme::field(&mut state.destination));
            procerion_ui::menu::button(ui, crate::i18n::tr("Choose declared variable"),|ui| {
                let variables=members(declarations).unwrap_or_default();
                let query=state.destination.to_lowercase();
                egui::ScrollArea::vertical().max_height(200.).show(ui,|ui| {
                    for (name,datatype) in variables {
                        if !query.is_empty() && !name.to_lowercase().contains(&query) {continue;}
                        if ui.button(format!("{name} : {datatype}")).clicked() {state.destination=name;procerion_ui::menu::close(ui);}
                    }
                });
            });
            ui.checkbox(&mut state.include_disabled,crate::i18n::tr("Include disabled networks"));
            let mut ready=None;
            match self.preview_rebind(&state.source,&state.destination,declarations,state.include_disabled) {
                Ok((candidate,hits))=> {
                    ui.label(crate::i18n::format("{} binding(s) will change",&[&hits.len().to_string()]));
                    egui::ScrollArea::vertical().max_height(220.).show(ui,|ui| {
                        for hit in &hits {
                            let disabled=if self.rungs[hit.network].enabled {""}else{crate::i18n::tr(" (disabled)")};
                            if ui.link(format!("{}{disabled}",crate::i18n::format("Network {} - {}",&[&(hit.network+1).to_string(),&hit.field]))).on_hover_text(crate::i18n::format("Show current binding: {}. Planned destination: {}. No changes are applied by this link.",&[&state.source.to_string(),&state.destination.to_string()])).clicked() {
                                chosen=Some((hit.network,hit.target));
                            }
                        }
                    });
                    ready=Some((candidate,!hits.is_empty()));
                }
                Err(error)=> {ui.colored_label(crate::theme::error(),error);}
            }
            if !editable {ui.weak(crate::i18n::tr("Read-only target profile"));}
            crate::page::dialog_buttons(ui,|ui| {
                let can=editable && ready.as_ref().is_some_and(|(_,changes)|*changes);
                if crate::page::primary(ui,can,crate::i18n::tr("Apply binding changes")).clicked() {if let Some((candidate,_))=ready {*self=candidate;applied=true;}}
                if ui.button(crate::i18n::tr("Cancel")).clicked() {applied=true;}
            });
        });
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            open = false;
        }
        state.open = open && !applied;
        ui.ctx().data_mut(|data| data.insert_temp(id, state));
        chosen
    }

    fn insert_network(&mut self, position: usize) -> Option<usize> {
        if self.rungs.len() >= 128 || position > self.rungs.len() {
            return None;
        }
        let mut rung = Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            output: String::new(),
            ..Default::default()
        };
        rung.branches[0][0].variable.clear();
        self.rungs.insert(position, rung);
        Some(position)
    }

    fn copy_contact(&self, selection: LadderSelection) -> Option<Contact> {
        self.rungs
            .get(selection.0)?
            .branches
            .get(selection.1)?
            .get(selection.2?)
            .cloned()
    }
    fn paste_contact(
        &mut self,
        selection: LadderSelection,
        before: bool,
        contact: Contact,
    ) -> Option<usize> {
        let branch = self.rungs.get(selection.0)?.branches.get(selection.1)?;
        let position = match selection.2 {
            Some(index) if index < branch.len() => Some(index + usize::from(!before)),
            Some(_) => return None,
            None => None,
        };
        self.insert_branch_contact(selection.0, selection.1, position, contact)
    }
    fn insert_branch_contact(
        &mut self,
        network: usize,
        branch: usize,
        position: Option<usize>,
        contact: Contact,
    ) -> Option<usize> {
        let branch = self.rungs.get_mut(network)?.branches.get_mut(branch)?;
        if position.is_some_and(|position| position > branch.len()) {
            return None;
        }
        let selected = position.filter(|position| *position < branch.len());
        branch.insert_contact(selected, true, contact)
    }

    fn cut_contact(&mut self, selection: LadderSelection) -> Option<Contact> {
        let contact = self.copy_contact(selection)?;
        self.edit_contact(
            selection.0,
            selection.1,
            selection.2?,
            ContactCommand::Delete,
        )?;
        Some(contact)
    }

    fn copy_drag_contact(
        &mut self,
        drag: &ContactDrag,
        scope: egui::Id,
        target: (usize, usize),
        slot: usize,
    ) -> Option<LadderSelection> {
        if drag.scope != scope || drag.snapshot != *self {
            return None;
        }
        let contact = self.copy_contact(drag.source)?;
        self.insert_branch_contact(target.0, target.1, Some(slot), contact)
            .map(|index| (target.0, target.1, Some(index)))
    }

    fn drop_contact(
        &mut self,
        drag: &ContactDrag,
        scope: egui::Id,
        target: (usize, usize),
        slot: usize,
    ) -> Option<LadderSelection> {
        if drag.scope != scope || drag.snapshot != *self {
            return None;
        }
        let source_index = drag.source.2?;
        let contact = self.copy_contact(drag.source)?;
        let destination = self.rungs.get(target.0)?.branches.get(target.1)?;
        let same = (drag.source.0, drag.source.1) == target;
        if slot > destination.len() || (!same && destination.len() >= 32) {
            return None;
        }
        let insertion = slot - usize::from(same && source_index < slot);
        if same && insertion == source_index {
            return None;
        }
        self.rungs[drag.source.0].branches[drag.source.1].remove(source_index);
        self.rungs[target.0].branches[target.1].insert(insertion, contact);
        Some((target.0, target.1, Some(insertion)))
    }

    fn move_network(&mut self, source: usize, destination: usize) -> Option<usize> {
        if source >= self.rungs.len() || destination >= self.rungs.len() || source == destination {
            return None;
        }
        let network = self.rungs.remove(source);
        self.rungs.insert(destination, network);
        Some(destination)
    }

    fn drop_network(
        &mut self,
        drag: &NetworkDrag,
        scope: egui::Id,
        target: usize,
        before: bool,
    ) -> Option<usize> {
        if drag.scope != scope
            || drag.snapshot != *self
            || target >= self.rungs.len()
            || drag.source >= self.rungs.len()
        {
            return None;
        }
        let insertion = target + usize::from(!before);
        let destination = insertion - usize::from(drag.source < insertion);
        self.move_network(drag.source, destination)
    }

    fn duplicate_network(&mut self, index: usize) -> Option<usize> {
        if self.rungs.len() >= 128 {
            return None;
        }
        let mut rung = self.rungs.get(index)?.clone();
        rung.uid.clear();
        while rung.name.len() > 121 {
            rung.name.pop();
        }
        rung.name.push_str(" (copy)");
        self.rungs.insert(index + 1, rung);
        Some(index + 1)
    }
    fn network_matches(&self, query: &str) -> Vec<usize> {
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        self.rungs
            .iter()
            .enumerate()
            .filter_map(|(index, rung)| {
                let text = format!(
                    "{} {} {} {}",
                    index + 1,
                    rung.name,
                    rung.comment,
                    rung.written().collect::<Vec<_>>().join(" ")
                )
                .to_lowercase();
                words
                    .iter()
                    .all(|word| text.contains(word))
                    .then_some(index)
            })
            .collect()
    }

    fn network_navigation(
        &self,
        ui: &mut egui::Ui,
        editor_id: egui::Id,
        selected: usize,
    ) -> Option<usize> {
        let mut target = None;
        let query_id = editor_id.with("ladder-network-query");
        let mut query = ui
            .ctx()
            .data_mut(|data| data.get_temp::<String>(query_id))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let label = self.rungs.get(selected).map_or_else(
                || crate::i18n::tr("No networks").into(),
                |rung| format!("{} / {} - {}", selected + 1, self.rungs.len(), rung.name),
            );
            ui.add_enabled_ui(!self.rungs.is_empty(), |ui| {
                egui::ComboBox::from_id_salt(editor_id.with("ladder-network-picker"))
                    .width(180.)
                    .truncate()
                    .selected_text(label)
                    .show_ui(ui, |ui| {
                        ui.add(
                            crate::theme::field(&mut query)
                                .hint_text(crate::theme::hint(crate::i18n::tr("Search networks…")))
                                .desired_width(272.),
                        );
                        let matches = self.network_matches(&query);
                        if matches.is_empty() {
                            ui.weak(crate::i18n::tr("No matching networks"));
                        }
                        egui::ScrollArea::vertical()
                            .max_height(240.)
                            .show(ui, |ui| {
                                for index in matches {
                                    let rung = &self.rungs[index];
                                    let label = format!(
                                        "{} - {}{}",
                                        index + 1,
                                        rung.name,
                                        if rung.enabled { "" } else { crate::i18n::tr(" (disabled)") }
                                    );
                                    if ui
                                        .selectable_label(selected == index, label)
                                        .on_hover_text(crate::i18n::format("Coil: {}\n{}", &[&rung.output.to_string(), &rung.comment.to_string()]))
                                        .clicked()
                                    {
                                        target = Some(index);
                                        procerion_ui::menu::close(ui);
                                    }
                                }
                            });
                    });
            });
            if ui
                .add_enabled(
                    selected > 0 && selected < self.rungs.len(),
                    crate::icons::ToolButton::new("move-up", crate::i18n::tr("Go to the previous network; does not reorder networks")),
                )
                .clicked()
            {
                target = Some(selected - 1);
            }
            if ui
                .add_enabled(
                    selected.saturating_add(1) < self.rungs.len(),
                    crate::icons::ToolButton::new("move-down", crate::i18n::tr("Go to the next network; does not reorder networks")),
                )
                .clicked()
            {
                target = Some(selected + 1);
            }
        });
        ui.ctx().data_mut(|data| data.insert_temp(query_id, query));
        target
    }

    #[cfg(test)]
    fn search(&self, query: &str) -> Vec<SearchHit> {
        self.search_filtered(query, SearchFilter::default())
    }
    fn search_filtered(&self, query: &str, filter: SearchFilter) -> Vec<SearchHit> {
        let query = query.to_lowercase();
        let words: Vec<_> = query.split_whitespace().collect();
        if words.is_empty() && (filter.part.is_none() || filter.exact_binding) {
            return vec![];
        }
        let mut hits = Vec::new();
        for (network, rung) in self.rungs.iter().enumerate() {
            if !rung.enabled && !filter.include_disabled {
                continue;
            }
            let context = format!(
                "Network {} - {}{}",
                network + 1,
                rung.name,
                if rung.enabled { "" } else { crate::i18n::tr(" (disabled)") }
            );
            let mut candidates = vec![SearchHit {
                network,
                branch: 0,
                contact: None,
                part: InspectorPart::Network,
                label: context.clone(),
            }];
            for (branch, contacts) in rung.branches.iter().enumerate() {
                for (index, contact) in contacts.iter().enumerate() {
                    let kind = match contact.edge {
                        _ if contact.timer.is_some() => crate::i18n::tr("Timer"),
                        _ if contact.counter.is_some() => crate::i18n::tr("Counter"),
                        _ if contact.block.is_some() => crate::i18n::tr("Function block"),
                        Edge::Rising => crate::i18n::tr("Rising P"),
                        Edge::Falling => crate::i18n::tr("Falling N"),
                        Edge::FallingInitialPulse => crate::i18n::tr("Falling N* (initial pulse)"),
                        Edge::Level => {
                            if contact.normally_closed {
                                "NC"
                            } else {
                                "NO"
                            }
                        }
                    };
                    candidates.push(SearchHit {
                        network,
                        branch,
                        contact: Some(index),
                        part: InspectorPart::Contact,
                        label: format!(
                            "{context} / Branch {} / Contact {}: {} ({kind})",
                            branch + 1,
                            index + 1,
                            contact.summary()
                        ),
                    });
                    for (place, inner) in contact.nested() {
                        candidates.push(SearchHit {
                            network,
                            branch,
                            contact: Some(index),
                            part: InspectorPart::Contact,
                            label: format!("{context} / Branch {} / Contact {} / {place}: {}", branch + 1, index + 1, inner.variable),
                        });
                    }
                }
            }
            candidates.push(SearchHit {
                network,
                branch: 0,
                contact: None,
                part: InspectorPart::Coil,
                label: format!("{context} / Coil: {} ({:?})", rung.output, rung.coil),
            });
            if let Some(counter) = &rung.counter {
                candidates.push(SearchHit {
                    network,
                    branch: 0,
                    contact: None,
                    part: InspectorPart::Counter,
                    label: format!(
                        "{context} / {}: PV {}, {} {}, CD {}, LD {}, CV {}",
                        counter.kind.label(),
                        counter.preset,
                        if counter.kind == CounterKind::Ctd {
                            "LD"
                        } else {
                            "R"
                        },
                        counter.control,
                        counter.down,
                        counter.load,
                        counter.value
                    ),
                });
            }
            if let Some(comparison) = &rung.comparison {
                candidates.push(SearchHit {
                    network,
                    branch: 0,
                    contact: None,
                    part: InspectorPart::Comparison,
                    label: format!(
                        "{context} / Comparison: {} {} {}",
                        comparison.left,
                        comparison.operator.symbol(),
                        comparison.right
                    ),
                });
            }
            if let Some(timer) = &rung.timer {
                candidates.push(SearchHit {
                    network,
                    branch: 0,
                    contact: None,
                    part: InspectorPart::Timer,
                    label: format!(
                        "{context} / {}: PT {} ms, ET {}",
                        timer.kind.label(),
                        timer.preset_ms,
                        timer.elapsed
                    ),
                });
            }
            for (position, block) in rung.boxes().enumerate() {
                candidates.push(SearchHit {
                    network,
                    branch: position,
                    contact: None,
                    part: InspectorPart::Block,
                    label: format!("{context} / Function block {}: {}", position + 1, block.summary()),
                });
            }
            for candidate in candidates {
                // A box in a branch is found among the contacts, and under what it is.
                let in_branch = candidate.contact.and_then(|index| rung.branches.get(candidate.branch)?.get(index));
                let is = |part| {
                    part == candidate.part
                        || in_branch.is_some_and(|contact| match part {
                            InspectorPart::Timer => contact.timer.is_some(),
                            InspectorPart::Counter => contact.counter.is_some(),
                            InspectorPart::Block => contact.block.is_some(),
                            _ => false,
                        })
                };
                if filter.part.is_some_and(|part| !is(part)) {
                    continue;
                }
                let matched = if filter.exact_binding {
                    candidate.part != InspectorPart::Network
                        && rung
                            .variable_bindings(candidate.part, candidate.branch, candidate.contact)
                            .iter()
                            .any(|name| name.eq_ignore_ascii_case(query.trim()))
                } else {
                    let haystack = if candidate.part == InspectorPart::Network {
                        format!("{} {}", candidate.label, rung.comment).to_lowercase()
                    } else {
                        candidate.label.to_lowercase()
                    };
                    words.iter().all(|word| haystack.contains(word))
                };
                if matched {
                    hits.push(candidate);
                    if hits.len() == SEARCH_LIMIT {
                        return hits;
                    }
                }
            }
        }
        hits
    }
    fn search_window(
        &self,
        ui: &mut egui::Ui,
        editor_id: egui::Id,
        requested: bool,
    ) -> Option<SearchHit> {
        let id = editor_id.with("ladder-search");
        let mut state = ui
            .ctx()
            .data_mut(|data| data.get_temp::<SearchState>(id))
            .unwrap_or_default();
        if requested {
            state.open = true;
            state.focus = true;
        }
        let mut chosen = None;
        if state.open {
            let mut open = true;
            egui::Window::new(crate::i18n::tr("Find in Ladder")).id(editor_id.with("ladder-search-window")).open(&mut open).default_width(600.).resizable(true).show(ui.ctx(),|ui| {
                ui.weak(crate::i18n::tr("Search network names, contacts, coils, comparisons and timer/counter bindings."));
                let previous_filter=state.filter;
                ui.horizontal_wrapped(|ui| {
                    ui.label(crate::i18n::tr("Type"));
                    egui::ComboBox::from_id_salt("ladder-search-type").selected_text(state.filter.label()).show_ui(ui,|ui| {
                        for (part,label) in [(None,crate::i18n::tr("All elements")),(Some(InspectorPart::Network),crate::i18n::tr("Networks")),(Some(InspectorPart::Contact),crate::i18n::tr("Contacts")),(Some(InspectorPart::Coil),crate::i18n::tr("Coils")),(Some(InspectorPart::Counter),crate::i18n::tr("Counters")),(Some(InspectorPart::Timer),crate::i18n::tr("Timers")),(Some(InspectorPart::Comparison),crate::i18n::tr("Comparisons")),(Some(InspectorPart::Block),crate::i18n::tr("Function blocks"))] {
                            ui.selectable_value(&mut state.filter.part,part,label);
                        }
                    });
                    ui.checkbox(&mut state.filter.include_disabled,crate::i18n::tr("Include disabled networks"));
                    ui.checkbox(&mut state.filter.exact_binding,crate::i18n::tr("Exact variable binding"));
                });
                if previous_filter!=state.filter {state.focus=true;}
                let enter_pressed=ui.input(|input|input.key_pressed(egui::Key::Enter));
                let query_id=editor_id.with("ladder-search-query");
                let navigation=if ui.memory(|memory|memory.focused())==Some(query_id) {
                    ui.input_mut(|input|isize::from(input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowDown))-isize::from(input.consume_key(egui::Modifiers::NONE,egui::Key::ArrowUp)))
                } else {0};
                let response=ui.add(crate::theme::field(&mut state.query).id(query_id).char_limit(256).hint_text(crate::theme::hint(crate::i18n::tr("Search... (all words, case insensitive)"))).desired_width(f32::INFINITY));
                if state.focus {response.request_focus();state.focus=false;}
                let hits=self.search_filtered(&state.query,state.filter);
                let results_changed=state.sync(&hits);
                state.move_selection(navigation,hits.len());
                if state.query.trim().is_empty() && state.filter.exact_binding {ui.weak(crate::i18n::tr("Enter a variable name to find its bindings in this Ladder object."));}
                else if state.query.trim().is_empty() && state.filter.part.is_none() {ui.weak(crate::i18n::tr("Type to find an element, or choose a type to browse. Up/Down selects a result; Enter opens it."));}
                else if hits.is_empty() {ui.weak(crate::i18n::tr("No matches."));}
                else {
                    crate::theme::note(ui, if hits.len()==SEARCH_LIMIT {crate::i18n::format("First {} matches - refine the search for more specific results.",&[&SEARCH_LIMIT.to_string()])}else{crate::i18n::format("{} match(es)",&[&hits.len().to_string()])});
                    if (response.has_focus()||response.lost_focus()) && enter_pressed {ui.input_mut(|input|input.consume_key(egui::Modifiers::NONE,egui::Key::Enter));chosen=hits.get(state.selected).cloned();}
                    egui::ScrollArea::vertical().id_salt("ladder-search-results").max_height(360.).show(ui,|ui| {
                        for (index,hit) in hits.into_iter().enumerate() {
                            let response=ui.selectable_label(index==state.selected,&hit.label);
                            if index==state.selected && (results_changed||navigation!=0) {ui.scroll_to_rect(response.rect,Some(egui::Align::Center));}
                            if response.clicked() {state.selected=index;chosen=Some(hit);}
                        }
                    });
                }
                crate::theme::note(ui, crate::i18n::tr("Up/Down: select result | Enter: open | Esc: close"));
            });
            if ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                open = false;
            }
            state.open = open && chosen.is_none();
        }
        ui.ctx().data_mut(|data| data.insert_temp(id, state));
        chosen
    }
    fn binding_report(&self, declarations: &str) -> BindingReport {
        let mut report = BindingReport {
            networks: vec![None; self.rungs.len()],
            targets: vec![None; self.rungs.len()],
            all: vec![vec![]; self.rungs.len()],
            ..Default::default()
        };
        // Run the same structural/declaration checks as generation before checking rungs.
        if let Err(error) = self.validate() {
            report.global = Some(error);
            return report;
        }
        let empty = Document {
            schema_version: self.schema_version,
            rungs: vec![],
        };
        if let Err(error) = empty.compile("LadderBindingCheck", declarations) {
            report.global = Some(error);
            return report;
        }
        let variables = members(declarations)
            .expect("declarations already checked by generation");
        for (index, rung) in self.rungs.iter().enumerate() {
            if !rung.enabled {
                continue;
            }
            report.all[index] = rung.binding_issues(&variables);
            let single = Document {
                schema_version: self.schema_version,
                rungs: vec![rung.clone()],
            };
            if let Err(error) = single.compile("LadderBindingCheck", declarations) {
                let place = crate::i18n::format("Network {}: {}", &["1", ""]);
                let error = error.strip_prefix(&place).unwrap_or(&error);
                report.targets[index] = Some(rung.binding_target(&variables));
                if report.all[index].is_empty() {
                    report.all[index].push((
                        rung.binding_target(&variables),
                        error.to_owned(),
                    ));
                }
                report.networks[index] = Some(crate::i18n::format("Network {}: {}", &[&(index + 1).to_string(), error]));
            }
        }
        report
    }
}
#[derive(Clone, Copy, Debug)]
enum PaletteAction {
    Network,
    Contact(bool),
    Coil(Coil),
    /// In the selected branch, or after the branches when the network has only one.
    Timer(TimerKind),
    /// After the branches, before the coil.
    NetworkTimer(TimerKind),
    /// In the selected branch, or after the branches, as a timer.
    Counter(CounterKind),
    NetworkCounter(CounterKind),
    Comparison,
    /// A function block of the project (Studio 0.999.211), in the selected branch or after the
    /// branches, as a timer.
    Block,
    NetworkBlock,
}
impl PaletteAction {
    fn stage_label(self) -> Option<&'static str> {
        match self {
            Self::Timer(TimerKind::Ton) => Some(crate::i18n::tr("TON · On-delay timer")),
            Self::Timer(TimerKind::Tof) => Some(crate::i18n::tr("TOF · Off-delay timer")),
            Self::Timer(TimerKind::Tp) => Some(crate::i18n::tr("TP · Pulse timer")),
            Self::Counter(CounterKind::Ctu) => Some(crate::i18n::tr("CTU · Up counter")),
            Self::Counter(CounterKind::Ctd) => Some(crate::i18n::tr("CTD · Down counter")),
            Self::Counter(CounterKind::Ctud) => Some(crate::i18n::tr("CTUD · Up/down counter")),
            Self::Coil(Coil::Normal) => Some(crate::i18n::tr("Normal output coil")),
            Self::Coil(Coil::Negated) => Some(crate::i18n::tr("Negated output coil")),
            Self::Coil(Coil::Set) => Some(crate::i18n::tr("Set output coil")),
            Self::Coil(Coil::Reset) => Some(crate::i18n::tr("Reset output coil")),
            Self::Coil(Coil::Rising) => Some(crate::i18n::tr("Coil TRUE for one scan when the network turns on (P)")),
            Self::Coil(Coil::Falling) => Some(crate::i18n::tr("Coil TRUE for one scan when the network turns off (N)")),
            Self::Coil(Coil::Jump) => Some(crate::i18n::tr("Jump forward to a labelled network")),
            Self::Coil(Coil::Return) => Some(crate::i18n::tr("Return: skip the rest of the program")),
            Self::Comparison => Some(crate::i18n::tr("INT comparison")),
            Self::Block => Some(crate::i18n::tr("Function block of the project")),
            _ => None,
        }
    }
}
type LadderSelection = (usize, usize, Option<usize>);
type PaletteEntry<'a> = (&'a str, &'a str, PaletteAction);
type PaletteGroup<'a> = (&'a str, &'a [PaletteEntry<'a>]);
/// The editor's own work on a Ladder document.
trait LadderPalette: Sized {
    fn apply_palette(
        &mut self,
        action: PaletteAction,
        selection: (usize, usize, Option<usize>),
        before: bool,
    ) -> Option<(LadderSelection, InspectorPart)>;
}
impl LadderPalette for Document {
    /// Reuse the document/history path used by canvas operations. No runtime action.
    fn apply_palette(
        &mut self,
        action: PaletteAction,
        mut selection: (usize, usize, Option<usize>),
        before: bool,
    ) -> Option<(LadderSelection, InspectorPart)> {
        if matches!(action, PaletteAction::Network) {
            let index = self.insert_network(self.rungs.len())?;
            return Some(((index, 0, None), InspectorPart::Network));
        }
        let rung = self.rungs.get_mut(selection.0)?;
        let part = match action {
            PaletteAction::Contact(closed) => {
                let branch = rung.branches.get_mut(selection.1)?;
                selection.2 = Some(branch.insert_contact(
                    selection.2,
                    before,
                    Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                        variable: "Enable".into(),
                        normally_closed: closed,
                        edge: Edge::Level,
                    },
                )?);
                InspectorPart::Contact
            }
            PaletteAction::Coil(coil) => {
                rung.coil = coil;
                selection.2 = None;
                InspectorPart::Coil
            }
            PaletteAction::Timer(kind) if selection.2.is_some() || (rung.branches.len() > 1 && rung.timer.is_none()) => {
                let branch = rung.branches.get_mut(selection.1)?;
                // The selected timer changes its type; otherwise a new one comes in.
                match selection.2.and_then(|index| branch.get_mut(index)).and_then(|contact| contact.timer.as_mut()) {
                    Some(timer) => timer.kind = kind,
                    None => selection.2 = Some(branch.insert_contact(selection.2, before, Contact::of_timer(kind))?),
                }
                InspectorPart::Contact
            }
            PaletteAction::Timer(kind) | PaletteAction::NetworkTimer(kind) => {
                let timer = rung.timer.get_or_insert(Timer {
                    kind,
                    preset_ms: 1000,
                    elapsed: String::new(),
                });
                timer.kind = kind;
                rung.block = None;
                rung.more_blocks.clear();
                selection.2 = None;
                InspectorPart::Timer
            }
            PaletteAction::Counter(kind) if selection.2.is_some() || (rung.branches.len() > 1 && rung.counter.is_none()) => {
                let branch = rung.branches.get_mut(selection.1)?;
                match selection.2.and_then(|index| branch.get_mut(index)).and_then(|contact| contact.counter.as_mut()) {
                    Some(counter) => set_counter_kind(counter, kind),
                    None => selection.2 = Some(branch.insert_contact(selection.2, before, Contact::of_counter(kind))?),
                }
                InspectorPart::Contact
            }
            PaletteAction::Counter(kind) | PaletteAction::NetworkCounter(kind) => {
                let counter = rung.counter.get_or_insert(Counter {
                    kind,
                    preset: 10,
                    control: String::new(),
                    value: String::new(),
                    down: String::new(),
                    load: String::new(),
                    lower_output: false,
                });
                set_counter_kind(counter, kind);
                rung.block = None;
                rung.more_blocks.clear();
                selection.2 = None;
                InspectorPart::Counter
            }
            PaletteAction::Comparison => {
                rung.comparison.get_or_insert_with(Comparison::default);
                selection.2 = None;
                InspectorPart::Comparison
            }
            PaletteAction::Block if selection.2.is_some() || (rung.branches.len() > 1 && rung.block.is_none()) => {
                let interface = crate::ladder_blocks::available().into_iter().next()?;
                selection.2 = Some(rung.branches.get_mut(selection.1)?.insert_contact(selection.2, before, Contact::of_block(interface.new_block()))?);
                InspectorPart::Contact
            }
            PaletteAction::Block | PaletteAction::NetworkBlock => {
                if let Some(interface) = crate::ladder_blocks::available().first() {
                    if rung.block.is_none() {
                        rung.block = Some(interface.new_block());
                        rung.timer = None;
                        rung.counter = None;
                    } else if rung.more_blocks.len() + 1 < crate::ladder_blocks::MAX_BOXES {
                        rung.more_blocks.push(interface.new_block());
                    }
                }
                selection.2 = None;
                InspectorPart::Block
            }
            PaletteAction::Network => unreachable!(),
        };
        self.upgrade_schema();
        Some((selection, part))
    }
}
pub(crate) fn show_palette(ui: &mut egui::Ui, editor: egui::Id, editable: bool) {
    let query_id = editor.with("ladder-palette-query");
    let mut query = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(query_id))
        .unwrap_or_default();
    ui.add(
        crate::theme::field(&mut query)
            .hint_text(crate::theme::hint(crate::i18n::tr("Search instructions…")))
            .desired_width(f32::INFINITY),
    );
    ui.weak(crate::i18n::tr("Drag Network to insert between networks. Drag contacts into a branch and other instructions onto a network. Click also works."));
    let selected = ui
        .ctx()
        .data_mut(|data| data.get_temp::<LadderSelection>(editor.with("ladder-selection")))
        .unwrap_or((0, 0, None));
    ui.strong(crate::i18n::format(
        "Target: Network {} · Branch {}",
        &[&(selected.0 + 1).to_string(), &(selected.1 + 1).to_string()],
    ));
    let filter = query.trim().to_lowercase();
    egui::ScrollArea::vertical().id_salt(editor.with("palette-scroll")).show(ui,|ui| {
        let groups: &[PaletteGroup<'_>]=&[
            (crate::i18n::tr("Networks"),&[(crate::i18n::tr("Network"),"+",PaletteAction::Network)]),
            (crate::i18n::tr("Contacts & coils"),&[
                (crate::i18n::tr("NO contact"),"contact",PaletteAction::Contact(false)),(crate::i18n::tr("NC contact"),"nc",PaletteAction::Contact(true)),
                (crate::i18n::tr("Coil"),"coil",PaletteAction::Coil(Coil::Normal)),(crate::i18n::tr("Negated coil"),"/",PaletteAction::Coil(Coil::Negated)),
                (crate::i18n::tr("Set coil"),"S",PaletteAction::Coil(Coil::Set)),(crate::i18n::tr("Reset coil"),"R",PaletteAction::Coil(Coil::Reset)),
                (crate::i18n::tr("P coil"),"P",PaletteAction::Coil(Coil::Rising)),(crate::i18n::tr("N coil"),"N",PaletteAction::Coil(Coil::Falling)),
            ]),
            (crate::i18n::tr("Program flow"),&[(crate::i18n::tr("Jump"),">>",PaletteAction::Coil(Coil::Jump)),(crate::i18n::tr("Return"),"RET",PaletteAction::Coil(Coil::Return))]),
            (crate::i18n::tr("Timers"),&[("TON",crate::i18n::tr("On-delay"),PaletteAction::Timer(TimerKind::Ton)),("TOF",crate::i18n::tr("Off-delay"),PaletteAction::Timer(TimerKind::Tof)),("TP",crate::i18n::tr("Pulse"),PaletteAction::Timer(TimerKind::Tp))]),
            (crate::i18n::tr("Counters"),&[("CTU",crate::i18n::tr("Up counter"),PaletteAction::Counter(CounterKind::Ctu)),("CTD",crate::i18n::tr("Down counter"),PaletteAction::Counter(CounterKind::Ctd)),("CTUD",crate::i18n::tr("Up / down"),PaletteAction::Counter(CounterKind::Ctud))]),
            (crate::i18n::tr("Comparisons"),&[(crate::i18n::tr("INT comparison"),"=  <>  <  >",PaletteAction::Comparison)]),
            (crate::i18n::tr("Function blocks"),&[(crate::i18n::tr("Function block"),"FB · FUN  ST · SFC",PaletteAction::Block)]),
        ];
        for (heading,items) in groups {
            let visible=items.iter().filter(|(label,symbol,_)|format!("{heading} {label} {symbol}").to_lowercase().contains(&filter)).collect::<Vec<_>>();
            if visible.is_empty() {continue;}
            egui::CollapsingHeader::new(*heading).default_open(true).show(ui,|ui| {
                for row in visible.chunks(2) {
                    ui.horizontal(|ui| {
                        let width=((ui.available_width()-6.)/2.).max(80.);
                        for (label,symbol,action) in row {
                            let response=ui.add_enabled_ui(editable,|ui| {
                                let (rect,response)=ui.allocate_exact_size(Vec2::new(width,67.),Sense::click_and_drag());
                                let color=if response.hovered(){crate::theme::accent()}else{crate::theme::wire()};
                                ui.painter().rect_filled(rect,4.,crate::theme::toolbar());
                                ui.painter().rect_stroke(rect,4.,Stroke::new(1_f32,color),egui::StrokeKind::Inside);
                                ui.painter().text(rect.center_top()+Vec2::new(0.,14.),egui::Align2::CENTER_CENTER,*label,egui::FontId::proportional(13.),ui.visuals().text_color());
                                let center=rect.center()+Vec2::new(0.,12.);
                                let line=|a,b| {ui.painter().line_segment([center+a,center+b],Stroke::new(1.5_f32,color));};
                                if matches!(*symbol,"contact"|"nc") {
                                    for x in [-7.,7.] {line(Vec2::new(x,-10.),Vec2::new(x,10.));}
                                    line(Vec2::new(-27.,0.),Vec2::new(-10.,0.));line(Vec2::new(10.,0.),Vec2::new(27.,0.));
                                    if *symbol=="nc" {line(Vec2::new(-10.,12.),Vec2::new(10.,-12.));}
                                } else if matches!(action,PaletteAction::Coil(_)) {
                                    line(Vec2::new(-27.,0.),Vec2::new(-16.,0.));line(Vec2::new(16.,0.),Vec2::new(27.,0.));
                                    ui.painter().text(center,egui::Align2::CENTER_CENTER,format!("( {} )",if *symbol=="coil"{" "}else{symbol}),egui::FontId::monospace(20.),color);
                                } else {ui.painter().text(center,egui::Align2::CENTER_CENTER,*symbol,egui::FontId::proportional(12.),color);}
                                response
                            }).inner.on_hover_text(crate::i18n::format("{}: applies to the selected network. No runtime operation.",&[label]));
                            if editable && response.drag_started() {
                                if let PaletteAction::Contact(closed)=action {
                                    response.dnd_set_drag_payload(PaletteContactDrag {scope:editor,contact:Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),variable:String::new(),normally_closed:*closed,edge:Edge::Level}});
                                } else if action.stage_label().is_some() {response.dnd_set_drag_payload(PaletteStageDrag {scope:editor,action:*action});}
                                else if matches!(action,PaletteAction::Network) {response.dnd_set_drag_payload(PaletteNetworkDrag {scope:editor});}
                            }
                            if response.clicked() {ui.ctx().data_mut(|data|data.insert_temp(editor.with("ladder-palette-action"),*action));}
                        }
                    });
                }
            });
        }
    });
    ui.ctx().data_mut(|data| data.insert_temp(query_id, query));
}
/// The bindings of a counter: reset, value, and for a CTUD the other inputs and which output.
fn counter_fields(ui: &mut egui::Ui, counter: &mut Counter, declarations: &str, editing: &mut Option<egui::Id>) {
    ui.weak(crate::i18n::tr("Empty control input = FALSE"));
    let control = if counter.kind != CounterKind::Ctd { crate::i18n::tr("Reset / R (BOOL)") } else { crate::i18n::tr("Load / LD (BOOL)") };
    *editing = binding_field(ui, control, &mut counter.control, declarations, BindingMode::Control).or(*editing);
    *editing = binding_field(ui, crate::i18n::tr("CV variable (INT, optional)"), &mut counter.value, declarations, BindingMode::OptionalInt).or(*editing);
    if counter.kind == CounterKind::Ctud {
        *editing = binding_field(ui, crate::i18n::tr("Count down / CD (BOOL)"), &mut counter.down, declarations, BindingMode::Control).or(*editing);
        *editing = binding_field(ui, crate::i18n::tr("Load / LD (BOOL)"), &mut counter.load, declarations, BindingMode::Control).or(*editing);
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::tr("Output"));
            ui.selectable_value(&mut counter.lower_output, false, "QU: CV >= PV");
            ui.selectable_value(&mut counter.lower_output, true, "QD: CV <= 0");
        });
        ui.weak(crate::i18n::tr("Rung drives CU. Reset takes priority over Load. Simultaneous rising CU/CD edges cancel."));
    }
    if counter.kind == CounterKind::Ctd {
        ui.weak(crate::i18n::tr("CTD starts at CV = 0 (Q = TRUE). Use Load to copy PV into CV."));
    }
}
/// Changes the type of a counter; only a CTUD has the count-down and load inputs.
fn set_counter_kind(counter: &mut Counter, kind: CounterKind) {
    counter.kind = kind;
    if kind != CounterKind::Ctud {
        counter.down.clear();
        counter.load.clear();
        counter.lower_output = false;
    }
}
/// The value lines of a counter or a function block in a branch, each with its variable.
fn branch_box_lines(contact: &Contact) -> Vec<(String, Option<String>)> {
    if let Some(counter) = &contact.counter {
        let mut lines = vec![(format!("PV: {}", counter.preset), None)];
        lines.extend(counter.lines().into_iter().map(|(pin, value)| (if pin == "CV" { format!("CV → {value}") } else { format!("{pin}: {value}") }, Some(value.to_owned()))));
        lines
    } else if let Some(block) = &contact.block {
        let mut lines = block.lines(crate::ladder_blocks::find(&block.type_name).as_ref());
        if lines.len() > crate::ladder_blocks::BOX_LINES {
            let more = lines.len() - crate::ladder_blocks::BOX_LINES + 1;
            lines.truncate(crate::ladder_blocks::BOX_LINES - 1);
            lines.push((crate::i18n::format("… {} more", &[&more.to_string()]), None));
        }
        lines
    } else {
        Vec::new()
    }
}
/// What a branch takes below its line: nested parallel branches, or the lines of its boxes.
fn room_below(contacts: &[Contact]) -> f32 {
    let lines = contacts.iter().map(|contact| branch_box_lines(contact).len()).max().unwrap_or(0);
    (rows_below(contacts) as f32 * NEST_ROW).max(lines as f32 * crate::ladder_blocks::BOX_ROW)
}
/// A counter or a function block in a branch, as the frame of its box on the line at `center`.
fn branch_box_frame(contact: &Contact, center: Pos2) -> egui::Rect {
    let lines = branch_box_lines(contact).len() as f32 * crate::ladder_blocks::BOX_ROW;
    egui::Rect::from_min_size(center - Vec2::new(62., 24.), Vec2::new(124., 42. + lines))
}
fn paint_branch_box(ui: &egui::Ui, painter: &egui::Painter, contact: &Contact, center: Pos2, stroke: Stroke) {
    let (title, input, output) = match (&contact.counter, &contact.block) {
        (Some(counter), _) => (counter.kind.label(), counter.input(), counter.output()),
        (_, Some(block)) => (block.type_name.trim(), block.power_in_label(), block.power_out_label()),
        _ => return,
    };
    let frame = branch_box_frame(contact, center);
    painter.rect_filled(frame, 3., crate::theme::panel());
    painter.rect_stroke(frame, 3., stroke, egui::StrokeKind::Inside);
    let inside = painter.with_clip_rect(frame.shrink(3.).intersect(painter.clip_rect()));
    inside.text(Pos2::new(center.x, frame.top() + 11.), egui::Align2::CENTER_CENTER, title, egui::FontId::monospace(13.), crate::theme::text());
    let pin = egui::FontId::proportional(10.);
    inside.text(Pos2::new(frame.left() + 6., center.y + 5.), egui::Align2::LEFT_CENTER, input, pin.clone(), crate::theme::info());
    inside.text(Pos2::new(frame.right() - 6., center.y + 5.), egui::Align2::RIGHT_CENTER, output, pin.clone(), crate::theme::info());
    for (row, (line, variable)) in branch_box_lines(contact).into_iter().enumerate() {
        // Online the value follows its variable on the line.
        let line = match variable.and_then(|variable| crate::online_values::value(ui.ctx(), &variable)) {
            Some(value) => format!("{line} = {}", value.raw),
            None => line,
        };
        inside.text(Pos2::new(frame.left() + 6., center.y + 23. + row as f32 * crate::ladder_blocks::BOX_ROW), egui::Align2::LEFT_CENTER, line, pin.clone(), crate::theme::text());
    }
}
/// A compact insertion point under each branch marker; independent of icon fonts.
fn branch_contact_button(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    editable: bool,
    title: &str,
) -> Option<Contact> {
    let mut button_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    button_ui.spacing_mut().button_padding = Vec2::new(4., 2.);
    let mut contact = None;
    button_ui.add_enabled_ui(editable, |ui| {
        procerion_ui::menu::button(ui, "+", |ui| {
            ui.strong(title);
            for (label, closed, edge) in [
                (crate::i18n::tr("Add NO contact"), false, Edge::Level),
                (crate::i18n::tr("Add NC contact"), true, Edge::Level),
                (crate::i18n::tr("Add rising-edge contact"), false, Edge::Rising),
                (crate::i18n::tr("Add falling-edge contact"), false, Edge::Falling),
            ] {
                if ui.button(label).clicked() {
                    contact = Some(Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                        variable: String::new(),
                        normally_closed: closed,
                        edge,
                    });
                    procerion_ui::menu::close(ui);
                }
            }
            ui.separator();
            for kind in [TimerKind::Ton, TimerKind::Tof, TimerKind::Tp] {
                if ui.button(crate::i18n::format("Add timer {}", &[kind.label()])).clicked() {
                    contact = Some(Contact::of_timer(kind));
                    procerion_ui::menu::close(ui);
                }
            }
            for kind in [CounterKind::Ctu, CounterKind::Ctd, CounterKind::Ctud] {
                if ui.button(crate::i18n::format("Add counter {}", &[kind.label()])).clicked() {
                    contact = Some(Contact::of_counter(kind));
                    procerion_ui::menu::close(ui);
                }
            }
            let blocks = crate::ladder_blocks::available();
            if !blocks.is_empty() {
                procerion_ui::menu::button(ui, crate::i18n::tr("Add function block"), |ui| {
                    egui::ScrollArea::vertical().max_height(320.).show(ui, |ui| {
                        for interface in &blocks {
                            if ui.button(&interface.name).clicked() {
                                contact = Some(Contact::of_block(interface.new_block()));
                                procerion_ui::menu::close(ui);
                            }
                        }
                    });
                });
            }
        })
        .response
        .on_hover_text(if editable {
            crate::i18n::tr("Insert a contact, a timer, a counter or a function block here.")
        } else {
            crate::i18n::tr("Read-only target or maximum 32 contacts reached")
        });
    });
    contact
}

/// Edits a contact's nested parallel connection in Properties: how many of the `room` contacts
/// after it the branches also go round, each branch's contacts, and connections nested in them.
fn parallel_editor(ui: &mut egui::Ui, contact: &mut Contact, room: usize, depth: usize, declarations: &str, editing: &mut Option<egui::Id>) {
    ui.push_id(("ladder-parallel", depth), |ui| {
        if contact.parallel.is_empty() {
            if depth < MAX_NESTING
                && ui
                    .button(crate::i18n::tr("Add parallel branch"))
                    .on_hover_text(crate::i18n::tr("A branch in parallel with this contact: a nested parallel connection (Ladder schema 12)."))
                    .clicked()
            {
                contact.parallel.push(vec![Contact::on("", false)].into());
            }
            return;
        }
        ui.strong(crate::i18n::tr("Parallel branches"));
        if room > 0 {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tr("Also goes round the next contacts"));
                ui.add(egui::DragValue::new(&mut contact.bridges).range(0..=room));
            });
        }
        contact.bridges = contact.bridges.min(room);
        let mut remove_branch = None;
        for (number, branch) in contact.parallel.iter_mut().enumerate() {
            ui.push_id(number, |ui| {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::format("Branch P{}", &[&(number + 1).to_string()]));
                    if ui.small_button("×").on_hover_text(crate::i18n::tr("Remove parallel branch")).clicked() {
                        remove_branch = Some(number);
                    }
                });
                let mut remove_contact = None;
                let count = branch.len();
                ui.indent("contacts", |ui| {
                    for (index, inner) in branch.iter_mut().enumerate() {
                        ui.push_id(index, |ui| {
                            *editing = binding_field(ui, &crate::i18n::format("Contact {}", &[&(index + 1).to_string()]), &mut inner.variable, declarations, BindingMode::RequiredBool).or(*editing);
                            ui.horizontal_wrapped(|ui| {
                                ui.add_enabled(inner.edge == Edge::Level, egui::Checkbox::new(&mut inner.normally_closed, crate::i18n::tr("Normally closed")));
                                egui::ComboBox::from_id_salt("edge")
                                    .selected_text(match inner.edge {
                                        Edge::Level => crate::i18n::tr("Level"),
                                        Edge::Rising => crate::i18n::tr("Rising (P)"),
                                        Edge::Falling => crate::i18n::tr("Falling (N)"),
                                        Edge::FallingInitialPulse => crate::i18n::tr("Falling (N*, initial pulse)"),
                                    })
                                    .show_ui(ui, |ui| {
                                        for (label, edge) in [
                                            (crate::i18n::tr("Level"), Edge::Level),
                                            (crate::i18n::tr("Rising (P)"), Edge::Rising),
                                            (crate::i18n::tr("Falling (N)"), Edge::Falling),
                                            (crate::i18n::tr("Falling (N*, initial pulse)"), Edge::FallingInitialPulse),
                                        ] {
                                            if ui.selectable_value(&mut inner.edge, edge, label).changed() && edge != Edge::Level {
                                                inner.normally_closed = false;
                                            }
                                        }
                                    });
                                if ui.small_button("×").on_hover_text(crate::i18n::tr("Remove contact")).clicked() {
                                    remove_contact = Some(index);
                                }
                            });
                            parallel_editor(ui, inner, count - 1 - index, depth + 1, declarations, editing);
                        });
                    }
                    if branch.len() < 32 && ui.small_button(crate::i18n::tr("+ Contact")).clicked() {
                        branch.push(Contact::on("", false));
                    }
                });
                if let Some(index) = remove_contact {
                    branch.remove(index);
                }
            });
        }
        if let Some(number) = remove_branch {
            contact.parallel.remove(number);
        }
        contact.parallel.retain(|branch| !branch.is_empty());
        if contact.parallel.is_empty() {
            contact.bridges = 0;
        } else if contact.parallel.len() < MAX_NESTED_BRANCHES && ui.button(crate::i18n::tr("Add parallel branch")).clicked() {
            contact.parallel.push(vec![Contact::on("", false)].into());
        }
    });
}
/// The height of one nested parallel branch below the line it goes round.
const NEST_ROW: f32 = 56.;
/// The rows of nested parallel branches a series needs below its line.
fn rows_below(contacts: &[Contact]) -> usize {
    let mut most = 0;
    let mut index = 0;
    while index < contacts.len() {
        if contacts[index].parallel.is_empty() {
            index += 1;
            continue;
        }
        most = most.max(group_rows(contacts, index));
        index = (index + contacts[index].bridges).min(contacts.len() - 1) + 1;
    }
    most
}
/// The rows the parallel connection of `contacts[index]` uses below the line: the connections
/// inside the contacts it goes round first, then its own branches.
fn group_rows(contacts: &[Contact], index: usize) -> usize {
    let last = (index + contacts[index].bridges).min(contacts.len() - 1);
    rows_below(&contacts[index + 1..=last]) + contacts[index].parallel.iter().map(|branch| 1 + rows_below(branch)).sum::<usize>()
}
/// Draws the nested parallel branches of a series whose contact `i` sits at `x(i)` on line `y`,
/// `half` being half the room of one contact.
fn paint_nested(painter: &egui::Painter, contacts: &[Contact], x: &dyn Fn(usize) -> f32, half: f32, y: f32, wire: Stroke) {
    let mut index = 0;
    while index < contacts.len() {
        let contact = &contacts[index];
        if contact.parallel.is_empty() {
            index += 1;
            continue;
        }
        let last = (index + contact.bridges).min(contacts.len() - 1);
        let start = index + 1;
        paint_nested(painter, &contacts[start..=last], &|i| x(start + i), half, y, wire);
        let mut row = y + (1 + rows_below(&contacts[start..=last])) as f32 * NEST_ROW;
        let (from, to) = (x(index) - half, x(last) + half);
        for branch in &contact.parallel {
            for line in [[Pos2::new(from, y), Pos2::new(from, row)], [Pos2::new(to, y), Pos2::new(to, row)], [Pos2::new(from, row), Pos2::new(to, row)]] {
                painter.line_segment(line, wire);
            }
            let step = (to - from) / branch.len().max(1) as f32;
            let at = |i: usize| from + step * (i as f32 + 0.5);
            for (i, inner) in branch.iter().enumerate() {
                paint_small_contact(painter, Pos2::new(at(i), row), inner, step, wire);
            }
            paint_nested(painter, branch, &at, step / 2., row, wire);
            row += (1 + rows_below(branch)) as f32 * NEST_ROW;
        }
        index = last + 1;
    }
}
/// A contact in a nested parallel branch, in `room` points of width.
fn paint_small_contact(painter: &egui::Painter, center: Pos2, contact: &Contact, room: f32, wire: Stroke) {
    painter.rect_filled(egui::Rect::from_center_size(center, Vec2::new(22., 28.)), 0., crate::theme::editor());
    for dx in [-7., 7.] {
        painter.line_segment([center + Vec2::new(dx, -12.), center + Vec2::new(dx, 12.)], wire);
    }
    if contact.normally_closed {
        painter.line_segment([center + Vec2::new(-11., 13.), center + Vec2::new(11., -13.)], wire);
    }
    if contact.edge != Edge::Level {
        let mark = match contact.edge {
            Edge::Rising => "P",
            Edge::FallingInitialPulse => "N*",
            _ => "N",
        };
        painter.text(center, egui::Align2::CENTER_CENTER, mark, egui::FontId::monospace(11.), crate::theme::text());
    }
    let fits = ((room - 6.) / 6.5).max(3.) as usize;
    let name: String = if contact.variable.chars().count() > fits {
        contact.variable.chars().take(fits.saturating_sub(1)).chain(std::iter::once('…')).collect()
    } else {
        contact.variable.clone()
    };
    painter.text(center - Vec2::new(0., 16.), egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(11.), crate::theme::text());
}
/// The declared variables, and the members of those that are structures (Studio 0.999.382).
fn members(declarations: &str) -> Result<std::collections::BTreeMap<String, String>, String> {
    crate::bindings::variables(declarations).map(crate::bindings::with_members)
}
fn typed_variables(declarations: &str, query: &str, datatype: &str) -> Vec<String> {
    let words = query
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    members(declarations)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, ty)| {
            ty.eq_ignore_ascii_case(datatype)
                && words.iter().all(|word| name.to_lowercase().contains(word))
        })
        .map(|(name, _)| name)
        .collect()
}
#[cfg(test)]
fn bool_variables(declarations: &str, query: &str) -> Vec<String> {
    typed_variables(declarations, query, "BOOL")
}
#[derive(Clone, Copy, Debug)]
enum BindingMode {
    IntOperand,
    RequiredBool,
    Control,
    OptionalInt,
    OptionalTime,
}
impl BindingMode {
    fn datatype(self) -> &'static str {
        match self {
            Self::OptionalInt | Self::IntOperand => "INT",
            Self::OptionalTime => "TIME",
            _ => "BOOL",
        }
    }
    fn choices(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::RequiredBool | Self::IntOperand => &[],
            Self::Control => &[
                ("", "Unconnected (FALSE)"),
                ("FALSE", "FALSE"),
                ("TRUE", "TRUE"),
            ],
            Self::OptionalInt => &[("", "Unbound CV")],
            Self::OptionalTime => &[("", "Unbound ET")],
        }
    }
    fn error(
        self,
        variables: &std::collections::BTreeMap<String, String>,
        value: &str,
    ) -> Option<String> {
        let datatype = self.datatype();
        if matches!(self, Self::IntOperand) {
            return int_operand(variables, value).err();
        }

        let value = if matches!(self, Self::Control) {
            value.trim()
        } else {
            value
        };
        if !matches!(self, Self::RequiredBool) && value.trim().is_empty() {
            return None;
        }
        if matches!(self, Self::Control)
            && (value.eq_ignore_ascii_case("TRUE") || value.eq_ignore_ascii_case("FALSE"))
        {
            return None;
        }
        if binding_name(variables, value, datatype).is_some() {
            return None;
        }
        if value.is_empty() {
            return Some(crate::i18n::format("A declared {} variable is required.", &[datatype]));
        }
        if let Some((name, ty)) = variables
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(value))
        {
            Some(crate::i18n::format("Expected {}; {} is {}.", &[datatype, name, ty]))
        } else {
            Some(crate::i18n::format("Unknown {} variable: {}", &[datatype, value]))
        }
    }
}
#[derive(Clone, Default)]
struct DeclarationCache {
    source: Option<String>,
    language: usize,
    structures: u64,
    variables: Option<Result<std::collections::BTreeMap<String, String>, String>>,
}
impl DeclarationCache {
    fn refresh(&mut self, source: &str) -> bool {
        let structures = procerion_codegen::structures::version();
        if self.source.as_deref() == Some(source) && self.language == crate::i18n::index() && self.structures == structures {
            return false;
        }
        self.language = crate::i18n::index();
        self.structures = structures;
        self.source = Some(source.into());
        self.variables = Some(members(source));
        true
    }
}
fn binding_field(
    ui: &mut egui::Ui,
    label: &str,
    variable: &mut String,
    declarations: &str,
    mode: BindingMode,
) -> Option<egui::Id> {
    binding_field_with_focus(ui, label, variable, declarations, mode, false)
}
fn binding_field_with_focus(
    ui: &mut egui::Ui,
    label: &str,
    variable: &mut String,
    declarations: &str,
    mode: BindingMode,
    focus: bool,
) -> Option<egui::Id> {
    let error = ui.ctx().data_mut(|data| {
        let cache = data
            .get_temp_mut_or_default::<DeclarationCache>(ui.scope_id().with("ladder-declaration-fields"));
        cache.refresh(declarations);
        cache
            .variables
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .and_then(|variables| mode.error(variables, variable))
    });
    let label = egui::RichText::new(label).color(if error.is_some() {
        crate::theme::error()
    } else {
        ui.visuals().text_color()
    });
    let response = ui.label(label);
    if let Some(error) = error {
        response.on_hover_text(crate::i18n::format("{} See Messages for source navigation.", &[&error.to_string()]));
    }
    ui.horizontal(|ui| variable_picker_typed(ui, variable, declarations, mode, focus))
        .inner
}
#[derive(Clone, Default)]
pub(crate) struct PickerNavigation {
    pub(crate) selected: usize,
    query: String,
    matches: Vec<String>,
    pub(crate) was_open: bool,
}
impl PickerNavigation {
    pub(crate) fn sync(&mut self, query: &str, matches: &[String]) {
        if self.query != query || self.matches != matches {
            self.selected = 0;
            self.query = query.into();
            self.matches = matches.to_vec();
        }
        self.selected = self.selected.min(matches.len().saturating_sub(1));
    }
    pub(crate) fn step(&mut self, direction: i32) {
        if direction < 0 {
            self.selected = self.selected.saturating_sub(1);
        } else if direction > 0 {
            self.selected = (self.selected + 1).min(self.matches.len().saturating_sub(1));
        }
    }
}
fn variable_picker_typed(
    ui: &mut egui::Ui,
    variable: &mut String,
    declarations: &str,
    mode: BindingMode,
    focus: bool,
) -> Option<egui::Id> {
    let datatype = mode.datatype();
    let response = ui.add(
        crate::theme::field(variable)
            .desired_width((ui.available_width() - 150.).clamp(80., 320.)),
    );
    if focus && ui.is_enabled() {
        response.request_focus();
    }
    let search_id = response.id.with(("typed-search", datatype));
    let mut search = ui
        .ctx()
        .data_mut(|data| data.get_temp::<String>(search_id))
        .unwrap_or_default();
    let navigation_id = search_id.with("navigation");
    let query_id = search_id.with("query");
    let mut navigation = ui
        .ctx()
        .data_mut(|data| data.get_temp::<PickerNavigation>(navigation_id))
        .unwrap_or_default();
    let mut open = false;
    egui::ComboBox::from_id_salt(response.id.with(("ladder-variable", datatype)))
        .width(110.)
        .selected_text(crate::i18n::format("{} variables", &[datatype]))
        .show_ui(ui, |ui| {
            open = true;
            let focused = ui.memory(|memory| memory.has_focus(query_id));
            let (direction, enter, escape) = if focused {
                ui.input_mut(|input| {
                    let direction =
                        if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            1
                        } else if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            -1
                        } else {
                            0
                        };
                    (
                        direction,
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
                    )
                })
            } else {
                (0, false, false)
            };
            for (value, label) in mode.choices() {
                if ui
                    .selectable_value(variable, (*value).into(), crate::i18n::tr(label))
                    .clicked()
                {
                    egui::Popup::close_all(ui.ctx());
                    open = false;
                }
            }
            if !mode.choices().is_empty() {
                ui.separator();
            }
            let query = ui.add(
                crate::theme::field(&mut search)
                    .id(query_id)
                    .hint_text(crate::theme::hint(crate::i18n::format("Search {} variables…", &[datatype]))),
            );
            if !navigation.was_open {
                query.request_focus();
            }
            let variables = typed_variables(declarations, &search, datatype);
            navigation.sync(&search, &variables);
            navigation.step(direction);
            if variables.is_empty() {
                ui.weak(crate::i18n::format("No matching {} variables in declarations.", &[datatype]));
            }
            let mut chosen = None;
            egui::ScrollArea::vertical()
                .max_height(240.)
                .show(ui, |ui| {
                    for (index, name) in variables.iter().enumerate() {
                        let row = ui.selectable_label(navigation.selected == index, name);
                        if direction != 0 && navigation.selected == index {
                            ui.scroll_to_rect(row.rect, Some(egui::Align::Center));
                        }
                        if row.clicked() {
                            chosen = Some(name.clone());
                        }
                    }
                });
            crate::theme::note(ui, crate::i18n::tr("Up/Down: select variable | Enter: use | Esc: cancel"));
            if enter && !escape {
                chosen = variables.get(navigation.selected).cloned();
            }
            if let Some(chosen) = chosen.filter(|_| !escape) {
                *variable = chosen;
                ui.memory_mut(|memory| memory.surrender_focus(query_id));
                egui::Popup::close_all(ui.ctx());
                open = false;
            }
            if escape {
                ui.memory_mut(|memory| memory.surrender_focus(query_id));
                egui::Popup::close_all(ui.ctx());
                open = false;
            }
        });
    navigation.was_open = open;
    ui.ctx()
        .data_mut(|data| data.insert_temp(navigation_id, navigation));
    ui.ctx()
        .data_mut(|data| data.insert_temp(search_id, search));
    response.has_focus().then_some(response.id)
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    fn contact(name: &str) -> Contact {
        Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
            variable: name.into(),
            normally_closed: false,
            edge: Default::default(),
        }
    }
    fn flow_rung(output: &str, coil: Coil, gate: &str, label: &str) -> Rung {
        Rung {
            label: label.into(),
            output: output.into(),
            coil,
            branches: vec![vec![contact(gate)].into()],
            ..Default::default()
        }
    }
    const FLOW_DECLARATIONS: &str = "VAR Skip, Stop, Gate, A, B, C, Pulse, Drop : BOOL; END_VAR";
    #[test]
    fn a_jump_guards_the_networks_up_to_its_label_and_a_return_the_rest() {
        let doc = Document {
            schema_version: 10,
            rungs: vec![
                flow_rung("Later", Coil::Jump, "Skip", ""),
                flow_rung("A", Coil::Normal, "Gate", ""),
                flow_rung("B", Coil::Normal, "Gate", "Later"),
                flow_rung("", Coil::Return, "Stop", ""),
                flow_rung("C", Coil::Normal, "Gate", ""),
            ],
        };
        let source = doc.compile("Flow", FLOW_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_Jump1 : BOOL;"), "{source}");
        assert!(source.contains("ProcerionLdState_Jump1 := FALSE;"), "{source}");
        assert!(source.contains("ProcerionLdState_Jump1 := (((Skip)));") || source.contains("ProcerionLdState_Jump1 := ((Skip));"), "{source}");
        // Network 2 is skipped by the jump; network 3 carries the label and runs.
        let second = source.find("(* Ladder network 2 *)").unwrap();
        let third = source.find("(* Ladder network 3 *)").unwrap();
        assert!(source[second..third].contains("IF NOT (ProcerionLdState_Jump1) THEN
A := "), "{source}");
        let fifth = source.find("(* Ladder network 5 *)").unwrap();
        assert!(!source[third..source.find("(* Ladder network 4 *)").unwrap()].contains("IF NOT"), "{source}");
        assert!(source[fifth..].contains("IF NOT (ProcerionLdState_Jump4) THEN
C := "), "{source}");
    }
    /// Jumps, a return and an edge coil built with STruC++ and run on the runtime:
    /// `cargo test ladder::tests::program_flow_runs -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn program_flow_runs_on_the_procerion_runtime() {
        let doc = Document {
            schema_version: 10,
            rungs: vec![
                flow_rung("Later", Coil::Jump, "Skip", ""),
                flow_rung("A", Coil::Normal, "Gate", ""),
                flow_rung("B", Coil::Normal, "Gate", "Later"),
                flow_rung("Pulse", Coil::Rising, "Gate", ""),
                Rung { coils: vec![ParallelCoil { output: "Twin".into(), coil: Coil::Normal }, ParallelCoil { output: "Off".into(), coil: Coil::Negated }], ..flow_rung("Seen", Coil::Set, "Pulse", "") },
                flow_rung("", Coil::Return, "Stop", ""),
                flow_rung("C", Coil::Normal, "Gate", ""),
            ],
        };
        let declarations = "VAR
    Skip : BOOL := TRUE;
    Stop : BOOL := TRUE;
    Gate : BOOL := TRUE;
    A, B, C, Pulse, Seen, Twin : BOOL;
    Off : BOOL := FALSE;
END_VAR";
        let mut doc = doc;
        doc.raise_schema();
        let source = doc.compile("Flow", declarations).unwrap();
        let values = crate::sfc::tests::run_native(&source, 5, "MAININSTANCE.A,MAININSTANCE.B,MAININSTANCE.C,MAININSTANCE.PULSE,MAININSTANCE.SEEN,MAININSTANCE.TWIN,MAININSTANCE.OFF");
        assert_eq!(values["MAININSTANCE.TWIN"], false, "a parallel coil follows the pulse: {values}");
        assert_eq!(values["MAININSTANCE.OFF"], true, "a negated parallel coil: {values}");
        assert_eq!(values["MAININSTANCE.A"], false, "skipped by the jump: {values}");
        assert_eq!(values["MAININSTANCE.B"], true, "the label runs: {values}");
        assert_eq!(values["MAININSTANCE.PULSE"], false, "one scan only: {values}");
        assert_eq!(values["MAININSTANCE.SEEN"], true, "the pulse came: {values}");
        assert_eq!(values["MAININSTANCE.C"], false, "after the return: {values}");
    }
    const BLOCK_DECLARATIONS: &str = "VAR\n    Gate : BOOL := TRUE;\n    Off : BOOL := FALSE;\n    Adder : FB_Add;\n    Lamp1, Ran, Ran2 : BOOL;\n    CountA, Sum, Sum2 : DINT;\nEND_VAR";
    pub(crate) const ADD_BLOCK: &str = "FUNCTION_BLOCK FB_Add\nVAR_INPUT\n    Step : DINT;\nEND_VAR\nVAR_OUTPUT\n    Total : DINT;\nEND_VAR\nTotal := Total + Step;\nEND_FUNCTION_BLOCK\n";
    /// Two FB_Add boxes in series, both with EN/ENO and their own instances: the second gets
    /// the ENO of the first.
    pub(crate) fn chain_rung() -> Rung {
        let add = |step: &str, total: &str| crate::ladder_blocks::LdBlock {
            type_name: "FB_Add".into(),
            inputs: [("Step".to_owned(), step.to_owned())].into(),
            outputs: [("Total".to_owned(), total.to_owned())].into(),
            ..Default::default()
        };
        Rung { block: Some(add("1", "Sum3")), more_blocks: vec![add("2", "Sum4")], ..flow_rung("Ran3", Coil::Normal, "Gate", "") }
    }
    pub(crate) const CHAIN_DECLARATIONS: &str = "VAR\n    Gate : BOOL := TRUE;\n    Off : BOOL := FALSE;\n    Adder : FB_Add;\n    Lamp1, Ran, Ran2, Ran3 : BOOL;\n    CountA, Sum, Sum2, Sum3, Sum4 : DINT;\nEND_VAR";
    /// Boxes in series: each is called with the power the one before it gives, a generated
    /// instance per place, schema 14, and at most four boxes.
    #[test]
    fn boxes_in_series_pass_the_power_on() {
        let mut doc = Document { schema_version: 13, rungs: vec![chain_rung()] };
        assert!(doc.compile("Chain", CHAIN_DECLARATIONS).unwrap_err().contains("schema 14"));
        doc.raise_schema();
        assert_eq!(doc.schema_version, 14);
        let source = doc.compile("Chain", CHAIN_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_N1_Block : FB_Add;\n    ProcerionLdState_N1_Block2 : FB_Add;"), "{source}");
        assert!(source.contains("IF ((Gate)) THEN\n    ProcerionLdState_N1_Block(Step := 1);\n    Sum3 := ProcerionLdState_N1_Block.Total;\nEND_IF;\nIF ((Gate)) THEN\n    ProcerionLdState_N1_Block2(Step := 2);"), "{source}");
        assert_eq!(doc.online_paths(), Vec::<String>::new(), "ENO has no member");
        let saved = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&saved).unwrap(), doc);
        // Adding, inserting and removing keep the order.
        let mut rung = chain_rung();
        let mut named = rung.more_blocks[0].clone();
        named.instance = "Adder".into();
        rung.insert_box(1, named);
        assert_eq!(rung.boxes().map(|b| b.instance.as_str()).collect::<Vec<_>>(), ["", "Adder", ""]);
        rung.remove_box(0);
        assert_eq!(rung.block.as_ref().unwrap().instance, "Adder");
        assert_eq!(rung.more_blocks.len(), 1);
        // Too many boxes, two on one instance, or more boxes without a first are refused.
        let mut doc = Document { schema_version: 14, rungs: vec![chain_rung()] };
        doc.rungs[0].more_blocks = vec![doc.rungs[0].more_blocks[0].clone(); 4];
        assert!(doc.validate().unwrap_err().contains("at most"));
        doc.rungs[0].more_blocks.truncate(1);
        doc.rungs[0].block.as_mut().unwrap().instance = "Adder".into();
        doc.rungs[0].more_blocks[0].instance = "adder".into();
        assert!(doc.validate().unwrap_err().contains("same instance"));
        doc.rungs[0].block = None;
        assert!(doc.validate().is_err());
    }
    /// Search finds the boxes and opens the right one; Rebind changes their pins and instances,
    /// with the pin's type when the block is known.
    #[test]
    fn search_and_rebind_reach_the_boxes() {
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", ADD_BLOCK)]);
        let mut doc = block_document();
        doc.rungs.push(chain_rung());
        doc.raise_schema();
        let hits = doc.search("fb_add sum4");
        assert_eq!(hits.len(), 1, "{:?}", hits.iter().map(|h| &h.label).collect::<Vec<_>>());
        assert_eq!((hits[0].network, hits[0].branch, hits[0].part), (3, 1, InspectorPart::Block), "the second box of network 4");
        assert!(hits[0].label.contains("FB_Add (own instance) EN → ENO · Step = 2 · Total → Sum4"), "{}", hits[0].label);
        let only = doc.search_filtered("", SearchFilter { part: Some(InspectorPart::Block), ..Default::default() });
        assert_eq!(only.len(), 5, "every box, the chain's two included");
        // A DINT pin takes a DINT variable, an instance a variable of the block's type.
        let (changed, hits) = doc.preview_rebind("Sum4", "Sum3", CHAIN_DECLARATIONS, false).unwrap();
        assert_eq!(changed.rungs[3].more_blocks[0].outputs["Total"], "Sum3");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].target, BindingTarget::Block(1));
        assert!(doc.preview_rebind("Sum4", "Ran3", CHAIN_DECLARATIONS, false).unwrap_err().contains("the pin takes DINT"));
        let declarations = CHAIN_DECLARATIONS.replace("Adder : FB_Add;", "Adder, Other : FB_Add;");
        let (changed, _) = doc.preview_rebind("Adder", "Other", &declarations, true).unwrap();
        assert_eq!(changed.rungs[1].block.as_ref().unwrap().instance, "Other");
        assert!(doc.preview_rebind("Adder", "Sum", &declarations, true).unwrap_err().contains("the pin takes FB_Add"));
        // Constants on pins are never rebound.
        assert!(doc.preview_rebind("2", "Sum", CHAIN_DECLARATIONS, false).unwrap().1.is_empty());
    }
    /// The editor marks a box red with what is wrong: a variable of another type than its pin,
    /// a pin the block no longer has, a VAR_IN_OUT pin without a variable, a power pin that is
    /// not BOOL, and a block that is not in the project.
    #[test]
    fn a_box_with_wrong_pins_is_marked_with_its_problems() {
        const SHARED: &str = "FUNCTION_BLOCK FB_Shared\nVAR_INPUT\n    Level : INT;\nEND_VAR\nVAR_IN_OUT\n    Data : DINT;\nEND_VAR\nVAR_OUTPUT\n    Busy : BOOL;\nEND_VAR\nEND_FUNCTION_BLOCK\n";
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", ADD_BLOCK), crate::ladder_blocks::parse("FB_Shared", SHARED)]);
        let mut doc = Document { schema_version: 14, rungs: vec![chain_rung()] };
        assert!(doc.binding_report(CHAIN_DECLARATIONS).all[0].is_empty(), "the chain is right");
        // Total (DINT) copied to a BOOL, and a pin FB_Add does not have, on the second box.
        let second = &mut doc.rungs[0].more_blocks[0];
        second.outputs.insert("Total".into(), "Ran".into());
        second.inputs.insert("Gone".into(), "Sum".into());
        let report = doc.binding_report(CHAIN_DECLARATIONS);
        assert!(report.marks(0, BindingTarget::Block(1)));
        assert!(!report.marks(0, BindingTarget::Block(0)), "the first box is right");
        let texts: Vec<&str> = report.all[0].iter().map(|(_, text)| text.as_str()).collect();
        assert!(texts.iter().any(|t| t.contains("Function block 2 FB_Add") && t.contains("'Ran' is BOOL, the pin is DINT")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("the block has no pin Gone")), "{texts:?}");
        // A VAR_IN_OUT pin without a variable, and a power pin that is not BOOL.
        let mut doc = Document { schema_version: 14, rungs: vec![chain_rung()] };
        doc.rungs[0].more_blocks.clear();
        doc.rungs[0].block = Some(crate::ladder_blocks::LdBlock { type_name: "FB_Shared".into(), power_in: "Level".into(), ..Default::default() });
        let texts: Vec<String> = doc.binding_report(CHAIN_DECLARATIONS).all[0].iter().map(|(_, text)| text.clone()).collect();
        assert!(texts.iter().any(|t| t.contains("the VAR_IN_OUT pin Data needs a variable")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("the power pin Level is INT, not BOOL")), "{texts:?}");
        // A block that is not in the project.
        doc.rungs[0].block = Some(crate::ladder_blocks::LdBlock { type_name: "FB_Missing".into(), ..Default::default() });
        let report = doc.binding_report(CHAIN_DECLARATIONS);
        assert!(report.all[0].iter().any(|(target, text)| *target == BindingTarget::Block(0) && text.contains("not in the project")), "{:?}", report.all[0]);
    }
    /// Network 1 calls the SFC block PlantFb with the power on Start, network 2 and 3
    /// the ST block FB_Add with EN/ENO (a declared instance and a generated one).
    pub(crate) fn block_document() -> Document {
        let plant = crate::ladder_blocks::LdBlock {
            type_name: "PlantFb".into(),
            power_in: "Start".into(),
            power_out: "Lamp".into(),
            outputs: [("Count".to_owned(), "CountA".to_owned())].into(),
            ..Default::default()
        };
        let add = |instance: &str, step: &str, total: &str| crate::ladder_blocks::LdBlock {
            type_name: "FB_Add".into(),
            instance: instance.into(),
            inputs: [("Step".to_owned(), step.to_owned())].into(),
            outputs: [("Total".to_owned(), total.to_owned())].into(),
            ..Default::default()
        };
        Document {
            schema_version: 12,
            rungs: vec![
                Rung { block: Some(plant), ..flow_rung("Lamp1", Coil::Normal, "Gate", "") },
                Rung { block: Some(add("Adder", "2", "Sum")), ..flow_rung("Ran", Coil::Normal, "Off", "") },
                Rung { block: Some(add("", "3", "Sum2")), ..flow_rung("Ran2", Coil::Normal, "Gate", "") },
            ],
        }
    }
    #[test]
    fn a_network_calls_a_function_block_of_the_project() {
        let mut doc = block_document();
        assert!(doc.compile("Blocks", BLOCK_DECLARATIONS).unwrap_err().contains("schema 13"));
        doc.raise_schema();
        assert_eq!(doc.schema_version, 13);
        let source = doc.compile("Blocks", BLOCK_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_N1_Block : PlantFb;"), "{source}");
        assert!(source.contains("ProcerionLdState_N3_Block : FB_Add;"), "{source}");
        assert!(!source.contains("ProcerionLdState_N2_Block"), "a declared instance: {source}");
        assert!(source.contains("ProcerionLdState_N1_Block(Start := ((Gate)));\nCountA := ProcerionLdState_N1_Block.Count;\nLamp1 := ProcerionLdState_N1_Block.Lamp;"), "{source}");
        assert!(source.contains("IF ((Off)) THEN\n    Adder(Step := 2);\n    Sum := Adder.Total;\nEND_IF;\nRan := ((Off));"), "{source}");
        let saved = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&saved).unwrap(), doc);
        // One box per network: a block, a timer or a counter.
        doc.rungs[0].timer = Some(Timer { kind: TimerKind::Ton, preset_ms: 100, elapsed: String::new() });
        assert!(doc.validate().is_err());
        doc.rungs[0].timer = None;
        // The instance and the values are checked.
        doc.rungs[1].block.as_mut().unwrap().instance = "Lamp1".into();
        assert!(doc.compile("Blocks", BLOCK_DECLARATIONS).unwrap_err().contains("Network 2"));
        doc.rungs[1].block.as_mut().unwrap().instance = "Adder".into();
        doc.rungs[2].block.as_mut().unwrap().outputs.insert("Total".into(), "Missing".into());
        assert!(doc.compile("Blocks", BLOCK_DECLARATIONS).unwrap_err().contains("Network 3"));
    }
    /// Native LD XML carries the boxes: the pin the power goes to, the values, the copied
    /// outputs and the output the coils read; a box without an instance gets a declared one.
    #[test]
    fn function_block_boxes_travel_through_native_ld() {
        const ACC_BLOCK: &str = "FUNCTION_BLOCK FB_Acc\nVAR_IN_OUT\n    Store : DINT;\nEND_VAR\nVAR_INPUT\n    Go : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Done : BOOL;\nEND_VAR\nIF Go THEN Store := Store + 1; END_IF;\nDone := Go;\nEND_FUNCTION_BLOCK\n";
        const PLANT_BLOCK: &str = "FUNCTION_BLOCK PlantFb\nVAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR\nLamp := Start;\nEND_FUNCTION_BLOCK\n";
        crate::ladder_blocks::set_for_test(vec![
            crate::ladder_blocks::parse("FB_Add", ADD_BLOCK),
            crate::ladder_blocks::parse("PlantFb", PLANT_BLOCK),
            crate::ladder_blocks::parse("FB_Acc", ACC_BLOCK),
        ]);
        let mut doc = block_document();
        let accumulate = crate::ladder_blocks::LdBlock {
            type_name: "FB_Acc".into(),
            power_in: "Go".into(),
            power_out: "Done".into(),
            inputs: [("Store".to_owned(), "Sum".to_owned())].into(),
            ..Default::default()
        };
        doc.rungs.push(chain_rung());
        doc.rungs.push(Rung {
            block: Some(accumulate),
            coils: vec![ParallelCoil { output: "Off".into(), coil: Coil::Negated }],
            ..flow_rung("Lamp1", Coil::Set, "Gate", "")
        });
        doc.raise_schema();
        let (native, declarations) = crate::plcopen_ld::portable_body(&doc, "Blocks", CHAIN_DECLARATIONS).unwrap();
        assert!(declarations.contains("PLCopenLdBlock_1 : PlantFb;"), "{declarations}");
        assert!(declarations.contains("PLCopenLdBlock_2 : FB_Add;"), "{declarations}");
        assert!(declarations.contains("PLCopenLdBlock_4 : FB_Add;"), "the second box of the chain: {declarations}");
        assert!(declarations.contains("PLCopenLdBlock_5 : FB_Acc;"), "{declarations}");
        assert!(native.contains("formalParameter=\"ENO\"><position"), "the chain's power from ENO: {native}");
        assert!(native.contains("<variable formalParameter=\"EN\">"), "{native}");
        assert!(native.contains("<inOutVariables><variable formalParameter=\"Store\">"), "the VAR_IN_OUT pin: {native}");
        let source = format!("{ADD_BLOCK}{PLANT_BLOCK}{ACC_BLOCK}PROGRAM Blocks\n{declarations}\nEND_PROGRAM\n");
        let xml = crate::plcopen::export_graphical(&source, "2026-12-07T12:00:00Z", "Blocks", &native).unwrap();
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/plcopen-tests");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ld-blocks.xml"), &xml).unwrap();
        let imported = crate::plcopen_import::parse(&xml).unwrap();
        let program = imported.iter().find(|pou| pou.name == "Blocks").unwrap();
        let mut expected = doc.clone();
        expected.rungs[0].block.as_mut().unwrap().instance = "PLCopenLdBlock_1".into();
        expected.rungs[2].block.as_mut().unwrap().instance = "PLCopenLdBlock_2".into();
        expected.rungs[3].block.as_mut().unwrap().instance = "PLCopenLdBlock_3".into();
        expected.rungs[3].more_blocks[0].instance = "PLCopenLdBlock_4".into();
        expected.rungs[4].block.as_mut().unwrap().instance = "PLCopenLdBlock_5".into();
        assert_eq!(program.ladder.as_ref().unwrap(), &expected);
        // Two boxes on one instance are refused, not misread.
        let shared = native.replacen("instanceName=\"Adder\"", "instanceName=\"PLCopenLdBlock_2\"", 1);
        let xml = crate::plcopen::export_graphical(&source, "2026-12-07T12:00:00Z", "Blocks", &shared).unwrap();
        assert!(crate::plcopen_import::parse(&xml).err().unwrap().contains("Shared LD function block"));
    }
    /// Online, the box shows the value of each variable on its row and the output that drives
    /// the coils; the editor asks Watch for that output.
    #[test]
    fn a_box_shows_its_online_values() {
        let mut doc = block_document();
        doc.raise_schema();
        assert_eq!(doc.online_paths(), ["ProcerionLdState_N1_Block.Lamp"]);
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", ADD_BLOCK)]);
        let ctx = egui::Context::default();
        crate::online_values::set_for_test(&ctx, &[("ProcerionLdState_N1_Block.Lamp", "BOOL", "TRUE"), ("CountA", "DINT", "17"), ("Sum2", "DINT", "300")]);
        let id = egui::Id::unique("ladder-block-online");
        let mut history = History::default();
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(1200., 800.))), ..Default::default() };
            shapes = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| doc.show_with_id(ui, false, BLOCK_DECLARATIONS, "Blocks", &mut history, id));
            }).shapes;
        }
        let found = |label: &str| shapes.iter().find_map(|s| polished_position(&s.shape, label));
        let lamp = found("● TRUE").expect("the output that drives the coils");
        let count = found("● 17").expect("the value of the output's variable");
        let sum2 = found("● 300").expect("network 3");
        let count_line = found("Count → CountA").unwrap();
        assert!(count.x < count_line.x && (count.y - count_line.y).abs() < 6., "left of its row: {count:?} {count_line:?}");
        assert!(lamp.x > count_line.x, "right of the box: {lamp:?}");
        assert!(sum2.y > lamp.y);
        assert!(found("● 0").is_none(), "no value for Sum, none is invented");
    }
    /// SVG of the networks with their boxes and the box's properties (PROCERION_UI_PREVIEW).
    #[test]
    #[ignore = "writes previews to PROCERION_UI_PREVIEW"]
    fn write_a_preview_of_function_blocks_in_ladder() {
        let Some(folder) = crate::ui_preview::folder() else { return };
        crate::ladder_blocks::set_for_test(vec![
            crate::ladder_blocks::parse("PlantFb", "VAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR"),
            crate::ladder_blocks::parse("FB_Add", ADD_BLOCK),
        ]);
        let mut doc = block_document();
        doc.rungs.push(chain_rung());
        doc.raise_schema();
        let ctx = egui::Context::default();
        let id = egui::Id::unique("ladder-block-preview");
        ctx.data_mut(|data| {
            data.insert_temp(id.with("ladder-selection"), (3usize, 0usize, None::<usize>));
            data.insert_temp(id.with("ladder-part"), InspectorPart::Block);
            data.insert_temp(id.with("ladder-box"), 1usize);
        });
        crate::online_values::set_for_test(&ctx, &[("ProcerionLdState_N1_Block.Lamp", "BOOL", "TRUE"), ("CountA", "DINT", "17"), ("Sum", "DINT", "0"), ("Sum2", "DINT", "300"), ("Gate", "BOOL", "TRUE"), ("Sum3", "DINT", "100"), ("Sum4", "DINT", "200")]);
        let mut history = History::default();
        let svg = crate::ui_preview::render(&ctx, Vec2::new(1400., 960.), |ctx| {
            egui::Panel::right("properties").exact_size(360.).show(ctx, |ui| {
                doc.show_properties(ui, true, CHAIN_DECLARATIONS, &mut history, id);
            });
            egui::CentralPanel::default().show(ctx, |ui| {
                doc.show_with_id(ui, true, CHAIN_DECLARATIONS, "Blocks", &mut history, id);
            });
        });
        std::fs::write(folder.join("ladder-blocks.svg"), svg).unwrap();
    }
    #[test]
    #[ignore = "needs the Procerion runtime, STruC++ and a C++ compiler"]
    fn function_blocks_in_ladder_run_on_the_procerion_runtime() {
        let plant = crate::sfc::tests::plant()
            .compile_as(procerion_codegen::PouKind::FunctionBlock, "PlantFb", "VAR_INPUT\n    Start : BOOL;\nEND_VAR\nVAR_OUTPUT\n    Lamp : BOOL;\n    Alarm : BOOL;\n    Count : DINT;\nEND_VAR")
            .unwrap();
        let mut doc = block_document();
        doc.rungs.push(chain_rung());
        doc.raise_schema();
        let program = doc.compile("Blocks", CHAIN_DECLARATIONS).unwrap();
        let source = format!("{plant}\n{ADD_BLOCK}\n{program}");
        let values = crate::sfc::tests::run_native(&source, 100, "MAININSTANCE.COUNTA,MAININSTANCE.SUM,MAININSTANCE.SUM2,MAININSTANCE.RAN,MAININSTANCE.RAN2,MAININSTANCE.SUM3,MAININSTANCE.SUM4,MAININSTANCE.RAN3");
        assert_eq!(values["MAININSTANCE.SUM3"], 100, "the first box of the chain: {values}");
        assert_eq!(values["MAININSTANCE.SUM4"], 200, "the second box got the power: {values}");
        assert_eq!(values["MAININSTANCE.RAN3"], true, "{values}");
        let count = values["MAININSTANCE.COUNTA"].as_i64().unwrap();
        assert!((10..=50).contains(&count), "the SFC block ran its chart: {values}");
        assert_eq!(values["MAININSTANCE.SUM"], 0, "EN FALSE: not called: {values}");
        assert_eq!(values["MAININSTANCE.RAN"], false, "ENO follows EN: {values}");
        assert_eq!(values["MAININSTANCE.SUM2"], 300, "called every scan: {values}");
        assert_eq!(values["MAININSTANCE.RAN2"], true, "{values}");
    }
    const FUNCTIONS: &str = "FUNCTION FC_Scale : DINT\nVAR_INPUT\n    Raw : DINT;\n    Gain : DINT;\nEND_VAR\nFC_Scale := Raw * Gain;\nEND_FUNCTION\n\nFUNCTION FC_Above : BOOL\nVAR_INPUT\n    Value, Limit : DINT;\nEND_VAR\nFC_Above := Value > Limit;\nEND_FUNCTION\n\nFUNCTION FC_Pick : DINT\nVAR_INPUT\n    On : BOOL;\n    A : DINT;\n    B : DINT;\nEND_VAR\nIF On THEN FC_Pick := B; ELSE FC_Pick := A; END_IF;\nEND_FUNCTION\n";
    const FUNCTION_DECLARATIONS: &str = "VAR\n    Gate : BOOL := TRUE;\n    Raw : DINT := 50;\n    Scaled, Picked : DINT;\n    High, Ran : BOOL;\nEND_VAR";
    fn set_functions() {
        crate::ladder_blocks::set_for_test(["FC_Scale", "FC_Above", "FC_Pick"].iter().map(|name| {
            let start = FUNCTIONS.find(&format!("FUNCTION {name}")).unwrap();
            let end = start + FUNCTIONS[start..].find("END_FUNCTION").unwrap();
            crate::ladder_blocks::parse(name, &FUNCTIONS[start..end])
        }).collect());
    }
    /// Network 1: FC_Scale with EN, its result copied to Scaled, then FC_Above in series with
    /// its BOOL result driving the coil. Network 2: FC_Pick with the power on its BOOL input.
    fn function_document() -> Document {
        let function = |name: &str, inputs: &[(&str, &str)]| crate::ladder_blocks::LdBlock {
            type_name: name.into(),
            inputs: inputs.iter().map(|(pin, value)| (pin.to_string(), value.to_string())).collect(),
            ..Default::default()
        };
        let mut scale = function("FC_Scale", &[("Raw", "Raw"), ("Gain", "3")]);
        scale.outputs.insert("OUT".into(), "Scaled".into());
        let mut above = function("FC_Above", &[("Value", "Scaled"), ("Limit", "100")]);
        above.power_out = "OUT".into();
        let mut pick = function("FC_Pick", &[("A", "1"), ("B", "2")]);
        pick.power_in = "On".into();
        pick.outputs.insert("OUT".into(), "Picked".into());
        Document {
            schema_version: 14,
            rungs: vec![
                Rung { block: Some(scale), more_blocks: vec![above], ..flow_rung("High", Coil::Normal, "Gate", "") },
                Rung { block: Some(pick), ..flow_rung("Ran", Coil::Normal, "Gate", "") },
            ],
        }
    }
    /// A function in a box: called with every input in order, its result kept in the
    /// network's own variable of the result type, copied to OUT's target or driving the coils.
    #[test]
    fn a_function_of_the_project_stands_in_a_box() {
        set_functions();
        let scale = crate::ladder_blocks::find("FC_Scale").unwrap();
        assert_eq!(scale.result.as_deref(), Some("DINT"));
        assert_eq!(scale.pins.last().map(|p| (p.name.as_str(), p.direction)), Some(("OUT", crate::user_fb::Direction::Output)));
        let doc = function_document();
        let source = doc.compile("Functions", FUNCTION_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_N1_Block : DINT;\n    ProcerionLdState_N1_Block2 : BOOL;"), "{source}");
        assert!(source.contains("IF ((Gate)) THEN\n    ProcerionLdState_N1_Block := FC_Scale(Raw, 3);\n    Scaled := ProcerionLdState_N1_Block;\nEND_IF;"), "{source}");
        assert!(source.contains("ProcerionLdState_N1_Block2 := FC_Above(Scaled, 100);"), "{source}");
        assert!(source.contains("High := ProcerionLdState_N1_Block2;"), "{source}");
        assert!(source.contains("ProcerionLdState_N2_Block := FC_Pick(((Gate)), 1, 2);\nPicked := ProcerionLdState_N2_Block;"), "{source}");
        assert_eq!(doc.online_paths(), ["ProcerionLdState_N1_Block2"]);
        assert!(doc.binding_report(FUNCTION_DECLARATIONS).all.iter().all(Vec::is_empty));
        // A missing input, or an instance, is refused and marked.
        let mut wrong = doc.clone();
        wrong.rungs[0].block.as_mut().unwrap().inputs.remove("Gain");
        assert!(wrong.compile("Functions", FUNCTION_DECLARATIONS).unwrap_err().contains("the input Gain needs a value"));
        assert!(wrong.binding_report(FUNCTION_DECLARATIONS).marks(0, BindingTarget::Block(0)));
        wrong.rungs[0].block.as_mut().unwrap().instance = "Scaled".into();
        assert!(wrong.compile("Functions", FUNCTION_DECLARATIONS).unwrap_err().contains("has no instance"));
        // Native LD does not carry a function yet.
        assert!(crate::plcopen_ld::portable_body(&doc, "Functions", FUNCTION_DECLARATIONS).err().unwrap().contains("function FC_Scale"));
    }
    #[test]
    #[ignore = "needs PROCERION_COMPILER and a C++ compiler"]
    fn functions_in_ladder_run_on_the_procerion_runtime() {
        set_functions();
        let program = function_document().compile("Functions", FUNCTION_DECLARATIONS).unwrap();
        let values = crate::sfc::tests::run_native(&format!("{FUNCTIONS}\n{program}"), 5, "MAININSTANCE.SCALED,MAININSTANCE.HIGH,MAININSTANCE.PICKED,MAININSTANCE.RAN");
        assert_eq!(values["MAININSTANCE.SCALED"], 150, "{values}");
        assert_eq!(values["MAININSTANCE.HIGH"], true, "the BOOL result drives the coil: {values}");
        assert_eq!(values["MAININSTANCE.PICKED"], 2, "the power went to On: {values}");
        assert_eq!(values["MAININSTANCE.RAN"], true, "{values}");
    }
    #[test]
    fn parallel_coils_share_the_power_of_the_first() {
        let mut rung = flow_rung("Pulse", Coil::Normal, "Gate", "");
        rung.coils = vec![
            ParallelCoil { output: "A".into(), coil: Coil::Set },
            ParallelCoil { output: "B".into(), coil: Coil::Rising },
        ];
        let mut doc = Document { schema_version: 10, rungs: vec![rung] };
        let error = doc.compile("Coils", FLOW_DECLARATIONS).unwrap_err();
        assert!(error.contains("schema 11"), "{error}");
        doc.raise_schema();
        assert_eq!(doc.schema_version, 11);
        let source = doc.compile("Coils", FLOW_DECLARATIONS).unwrap();
        assert!(source.contains("Pulse := ((Gate));"), "{source}");
        assert!(source.contains("IF ((Gate)) THEN A := TRUE; END_IF;"), "{source}");
        assert!(source.contains("ProcerionLdState_N1_Coil3_Sample : BOOL;"), "{source}");
        assert!(source.contains("B := ProcerionLdState_N1_Coil3_Sample AND NOT ProcerionLdState_N1_Coil3_Previous;"), "{source}");
        // Every coil's variable is checked and saved.
        doc.rungs[0].coils[0].output = "Missing".into();
        assert!(doc.compile("Coils", FLOW_DECLARATIONS).unwrap_err().contains("Coil 2"));
        doc.rungs[0].coils[0].output = "A".into();
        let saved = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&saved).unwrap(), doc);
        // A parallel coil writes a variable; jumps stay on the first coil.
        doc.rungs[0].coils[1].coil = Coil::Jump;
        assert!(doc.compile("Coils", FLOW_DECLARATIONS).unwrap_err().contains("parallel coils"));
        doc.rungs[0].coils[1].coil = Coil::Normal;
        doc.rungs[0].coils.resize(MAX_PARALLEL_COILS + 1, ParallelCoil { output: "C".into(), coil: Coil::Normal });
        assert!(doc.validate().is_err());
        // In PLCopen the parallel coils share the first coil's connections.
        doc.rungs[0].coils.truncate(2);
        doc.rungs.push(flow_rung("C", Coil::Normal, "Gate", ""));
        let xml = crate::plcopen_ld::body(&doc, "Coils", FLOW_DECLARATIONS).unwrap();
        assert_eq!(xml.matches("<coil ").count(), 4, "{xml}");
        assert_eq!(through_plcopen(&doc, FLOW_DECLARATIONS), doc);
    }
    /// `Start{parallel: [[Motor]]}, NOT Stop → Motor` in front of a timer-free coil.
    fn nested_rung() -> Rung {
        let mut start = contact("Start");
        start.parallel = vec![vec![contact("Motor")].into()];
        let mut stop = contact("Stop");
        stop.normally_closed = true;
        Rung { branches: vec![vec![start, stop].into()], ..flow_rung("Motor", Coil::Normal, "Gate", "") }
    }
    /// Contacts and coils name members of the project's structures, as FBD's pins do.
    #[test]
    fn contacts_and_coils_name_the_members_of_structures() {
        procerion_codegen::structures::set_for_test(&["TYPE ST_Pump : STRUCT Start, Run : BOOL; Speed : INT; END_STRUCT END_TYPE"]);
        let declarations = "VAR_EXTERNAL Pump : ST_Pump; END_VAR VAR Lamp : BOOL; END_VAR";
        let mut doc = Document { schema_version: 1, rungs: vec![flow_rung("Pump.Run", Coil::Normal, "pump.start", "")] };
        doc.raise_schema();
        let source = doc.compile("Feed", declarations).unwrap();
        assert!(source.contains("Pump.Run := ((Pump.Start));"), "{source}");
        assert!(doc.binding_report(declarations).all.iter().all(Vec::is_empty));
        assert_eq!(typed_variables(declarations, "", "BOOL"), ["Lamp", "Pump.Run", "Pump.Start"]);
        assert_eq!(doc.preview_rebind("Pump.Start", "Lamp", declarations, true).map(|(_, hits)| hits.len()).unwrap(), 1);
        doc.rungs[0].output = "Pump.Speed".into();
        assert!(doc.compile("Feed", declarations).is_err());
        assert!(!doc.binding_report(declarations).all[0].is_empty());
    }
    const NESTED_DECLARATIONS: &str = "VAR Start, Stop, Motor, A, B, C, D, E, Pulse, Out : BOOL; END_VAR";
    #[test]
    fn a_nested_parallel_connection_is_compiled_validated_and_saved() {
        let mut doc = Document { schema_version: 11, rungs: vec![nested_rung()] };
        assert!(doc.compile("Latch", NESTED_DECLARATIONS).unwrap_err().contains("schema 12"));
        doc.raise_schema();
        assert_eq!(doc.schema_version, 12);
        let source = doc.compile("Latch", NESTED_DECLARATIONS).unwrap();
        assert!(source.contains("Motor := ((((Start) OR (Motor)) AND NOT Stop));"), "{source}");
        // Going round two contacts, with an edge contact inside the branch.
        let mut rung = flow_rung("Out", Coil::Normal, "A", "");
        let mut pulse = contact("Pulse");
        pulse.edge = Edge::Rising;
        rung.branches[0].contacts = vec![contact("A"), contact("B"), contact("C")];
        rung.branches[0].contacts[0].bridges = 1;
        rung.branches[0].contacts[0].parallel = vec![vec![contact("D"), pulse].into(), vec![contact("E")].into()];
        doc.rungs.push(rung);
        let source = doc.compile("Latch", NESTED_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_N2_B1_C1_P1_C2_Sample : BOOL := FALSE;"), "{source}");
        assert!(source.contains("Out := ((((A AND B) OR (D AND ProcerionLdState_N2_B1_C1_P1_C2_Pulse) OR (E)) AND C));"), "{source}");
        let saved = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&saved).unwrap(), doc);
        assert_eq!(doc.rungs[1].contacts().len(), 6);
        // Rebinding and search reach the nested contacts.
        let found = doc.search("Pulse");
        assert!(!found.is_empty());
        // Wrong shapes are refused.
        let mut wrong = doc.clone();
        wrong.rungs[1].branches[0].contacts[0].bridges = 3;
        assert!(wrong.validate().is_err(), "bridges past the end");
        let mut wrong = doc.clone();
        wrong.rungs[1].branches[0].contacts[1].parallel = vec![vec![contact("E")].into()];
        wrong.rungs[1].branches[0].contacts[1].bridges = 1;
        assert!(wrong.validate().is_err(), "overlapping groups");
        let mut wrong = doc.clone();
        wrong.rungs[1].branches[0].contacts[2].bridges = 1;
        assert!(wrong.validate().is_err(), "bridges without branches");
        let mut wrong = doc.clone();
        wrong.rungs[1].branches[0].contacts[0].parallel.push(Branch { contacts: Vec::new() });
        assert!(wrong.validate().is_err(), "an empty branch");
        wrong.upgrade_schema();
        assert!(wrong.validate().is_ok(), "repaired");
        assert_eq!(wrong.rungs[1].branches[0].contacts[0].parallel.len(), 2);
        // Through PLCopen the structure comes back, also when it is edge-expanded.
        assert_eq!(through_plcopen(&doc, NESTED_DECLARATIONS), doc);
        let (native, declarations) = crate::plcopen_ld::portable_body(&doc, "Flow", NESTED_DECLARATIONS).unwrap();
        assert!(native.contains("PLCopenLdEdge_3"), "{native}");
        let file = crate::plcopen::export_graphical(&format!("PROGRAM Flow {declarations} END_PROGRAM"), "2026-12-05T12:00:00Z", "Flow", &native).unwrap();
        let expanded = crate::plcopen_import::parse(&file).unwrap()[0].ladder.clone().unwrap();
        assert!(expanded.rungs.last().unwrap().nests(), "{expanded:?}");
    }
    /// The latch `Start || Motor, NOT Stop → Motor` built with STruC++ and run on the runtime:
    /// `cargo test ladder::tests::a_nested_latch -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn a_nested_latch_runs_on_the_procerion_runtime() {
        let mut doc = Document { schema_version: 12, rungs: vec![nested_rung()] };
        // Start is pulsed by the first scan only: Pulse goes TRUE after it.
        doc.rungs.insert(0, flow_rung("Start", Coil::Normal, "Pulse", ""));
        doc.rungs[0].branches[0].contacts[0].normally_closed = true;
        doc.rungs.push(flow_rung("Pulse", Coil::Set, "Gate", ""));
        let declarations = "VAR Start, Stop, Motor, Pulse : BOOL; Gate : BOOL := TRUE; END_VAR";
        let source = doc.compile("Latch", declarations).unwrap();
        let values = crate::sfc::tests::run_native(&source, 4, "MAININSTANCE.START,MAININSTANCE.MOTOR");
        assert_eq!(values["MAININSTANCE.START"], false, "{values}");
        assert_eq!(values["MAININSTANCE.MOTOR"], true, "the motor holds itself: {values}");
    }
    /// Two branches, each with a timer of its own: «Start, TON 20 ms, NOT Stop» and «Hold, TOF 40 ms».
    fn timed_rung() -> Rung {
        let timer = |kind, preset_ms| {
            let mut contact = Contact::of_timer(kind);
            contact.timer.as_mut().unwrap().preset_ms = preset_ms;
            contact
        };
        let mut rung = flow_rung("Motor", Coil::Normal, "Start", "");
        rung.branches = vec![
            vec![Contact::on("Start", false), timer(TimerKind::Ton, 20), Contact::on("Stop", true)].into(),
            vec![Contact::on("Hold", false), timer(TimerKind::Tof, 40)].into(),
        ];
        rung
    }
    #[test]
    fn a_timer_stands_in_a_branch_among_its_contacts() {
        let declarations = "VAR Start, Stop, Hold, Motor : BOOL; END_VAR";
        let mut doc = Document { schema_version: 14, rungs: vec![timed_rung()] };
        assert!(doc.compile("Timed", declarations).unwrap_err().contains("schema 15"));
        doc.upgrade_schema();
        assert_eq!(doc.schema_version, 15);
        let source = doc.compile("Timed", declarations).unwrap();
        for line in [
            "    ProcerionLdState_N1_B1_C2_Timer : TON;",
            "    ProcerionLdState_N1_B2_C2_Timer : TOF;",
            "ProcerionLdState_N1_B1_C2_Timer(IN := Start, PT := T#20ms);",
            "ProcerionLdState_N1_B2_C2_Timer(IN := Hold, PT := T#40ms);",
            "Motor := ((ProcerionLdState_N1_B1_C2_Timer.Q AND NOT Stop) OR (ProcerionLdState_N1_B2_C2_Timer.Q));",
        ] {
            assert!(source.contains(line), "{line} in\n{source}");
        }
        assert_eq!(doc.online_paths(), ["ProcerionLdState_N1_B1_C2_Timer.ET", "ProcerionLdState_N1_B2_C2_Timer.ET"]);
        // It is saved with the project, has no variable to bind, and is found as a timer.
        let saved: Document = toml::from_str(&toml::to_string(&doc).unwrap()).unwrap();
        assert_eq!(saved, doc);
        let json = crate::diagram_json::ladder(&doc);
        assert_eq!(crate::diagram_json::ladder_from(&json, &Document::default()).unwrap().rungs, doc.rungs);
        assert!(doc.binding_report(declarations).all.iter().all(Vec::is_empty));
        assert_eq!(doc.search("timer ton")[0].contact, Some(1));
        assert!(crate::plcopen_ld::body(&doc, "Timed", declarations).unwrap_err().contains("in a branch"));
        // Not inside a parallel connection in the branch.
        let mut inside = doc.clone();
        inside.rungs[0].branches[0][0].parallel = vec![vec![Contact::on("Hold", false)].into()];
        assert!(inside.compile("Timed", declarations).is_ok(), "after the connection it may stand");
        inside.rungs[0].branches[0][0].bridges = 1;
        assert!(inside.compile("Timed", declarations).unwrap_err().contains("inside a parallel connection"));
    }
    #[test]
    fn the_toolbox_puts_a_timer_in_the_selected_branch() {
        let mut doc = Document { schema_version: 7, rungs: vec![flow_rung("Motor", Coil::Normal, "Start", "")] };
        // With one branch and nothing selected the timer stands after the branches, as before.
        doc.apply_palette(PaletteAction::Timer(TimerKind::Ton), (0, 0, None), false).unwrap();
        assert!(doc.rungs[0].timer.is_some() && !doc.rungs[0].times_in_branch());
        doc.rungs[0].timer = None;
        doc.rungs[0].branches.push(vec![Contact::on("Hold", false)].into());
        let (selection, part) = doc.apply_palette(PaletteAction::Timer(TimerKind::Ton), (0, 1, None), false).unwrap();
        assert_eq!((selection, part), ((0, 1, Some(1)), InspectorPart::Contact));
        assert!(doc.rungs[0].timer.is_none());
        // Chosen again with the timer selected, the type changes.
        doc.apply_palette(PaletteAction::Timer(TimerKind::Tof), selection, false).unwrap();
        assert_eq!(doc.rungs[0].branches[1].len(), 2);
        assert_eq!(doc.rungs[0].branches[1][1].caption(), "TOF 1000 ms");
        // Beside a selected contact, and dropped on the network it is the network's.
        doc.apply_palette(PaletteAction::Timer(TimerKind::Tp), (0, 0, Some(0)), true).unwrap();
        assert!(doc.rungs[0].branches[0][0].timer.is_some());
        doc.apply_palette(PaletteAction::NetworkTimer(TimerKind::Ton), (0, 0, None), false).unwrap();
        assert!(doc.rungs[0].timer.is_some());
        assert_eq!(doc.schema_version, 15);
    }
    /// Start and Hold are on for 30 ms: the on-delay (20 ms) has run out then, and the off-delay
    /// holds the motor for 40 ms more.
    #[test]
    #[ignore]
    fn timers_in_branches_run_on_the_procerion_runtime() {
        let mut doc = Document { schema_version: 15, rungs: vec![timed_rung()] };
        doc.rungs[0].branches[1].contacts[0].variable = "Never".into();
        let declarations = "VAR Start : BOOL := TRUE; Stop, Never, Motor : BOOL; END_VAR";
        let source = doc.compile("Timed", declarations).unwrap();
        let motor = |source: &str, scans| crate::sfc::tests::run_native(source, scans, "MAININSTANCE.MOTOR")["MAININSTANCE.MOTOR"].clone();
        assert_eq!(motor(&source, 1), false, "the on-delay has just begun");
        assert_eq!(motor(&source, 100), true, "it has run out");
        // The off-delay gives power though the contact before it is open.
        doc.rungs[0].branches = vec![vec![Contact::on("Start", false), Contact::of_timer(TimerKind::Tof)].into()];
        doc.rungs[0].branches[0][1].timer.as_mut().unwrap().preset_ms = 3_600_000;
        doc.rungs.push(flow_rung("Start", Coil::Reset, "Motor", ""));
        let source = doc.compile("Timed", declarations).unwrap();
        let values = crate::sfc::tests::run_native(&source, 5, "MAININSTANCE.START,MAININSTANCE.MOTOR");
        assert_eq!((values["MAININSTANCE.START"].clone(), values["MAININSTANCE.MOTOR"].clone()), (false.into(), true.into()), "{values}");
    }
    const BRANCH_DECLARATIONS: &str = "VAR\n    Gate : BOOL := TRUE;\n    Pulse, Off, Reset, Full, Ran : BOOL;\n    Count : INT;\n    Sum : DINT;\nEND_VAR";
    /// Network 1 makes a pulse every other scan; network 2 counts the pulses in one branch, and
    /// calls a function block with EN/ENO in the other, followed by a contact.
    fn boxed_rungs() -> Document {
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", ADD_BLOCK)]);
        let mut counter = Contact::of_counter(CounterKind::Ctu);
        let inner = counter.counter.as_mut().unwrap();
        (inner.preset, inner.control, inner.value) = (5, "Reset".into(), "Count".into());
        let add = crate::ladder_blocks::LdBlock {
            type_name: "FB_Add".into(),
            inputs: [("Step".to_owned(), "2".to_owned())].into(),
            outputs: [("Total".to_owned(), "Sum".to_owned())].into(),
            ..Default::default()
        };
        let mut flip = flow_rung("Pulse", Coil::Normal, "Pulse", "");
        flip.branches[0][0].normally_closed = true;
        let mut rung = flow_rung("Full", Coil::Normal, "Pulse", "");
        rung.branches = vec![
            vec![Contact::on("Pulse", false), counter, Contact::on("Gate", false)].into(),
            vec![Contact::on("Gate", false), Contact::of_block(add), Contact::on("Off", false)].into(),
        ];
        let mut doc = Document { schema_version: 7, rungs: vec![flip, rung] };
        doc.upgrade_schema();
        doc
    }
    #[test]
    fn counters_and_function_blocks_stand_in_a_branch() {
        let doc = boxed_rungs();
        assert_eq!(doc.schema_version, 16);
        let source = doc.compile("Boxes", BRANCH_DECLARATIONS).unwrap();
        for line in [
            "    ProcerionLdState_N2_B1_C2_Counter : CTU;",
            "    ProcerionLdState_N2_B2_C2_Block : FB_Add;",
            "ProcerionLdState_N2_B1_C2_Counter(CU := Pulse, R := Reset, PV := 5);\nCount := ProcerionLdState_N2_B1_C2_Counter.CV;\nProcerionLdState_N2_B1_Power := (ProcerionLdState_N2_B1_C2_Counter.Q AND Gate);",
            "ProcerionLdState_N2_B2_C2_Power := Gate;\nIF ProcerionLdState_N2_B2_C2_Power THEN\n    ProcerionLdState_N2_B2_C2_Block(Step := 2);\n    Sum := ProcerionLdState_N2_B2_C2_Block.Total;\nEND_IF;",
            "Full := (ProcerionLdState_N2_B1_Power OR ProcerionLdState_N2_B2_Power);",
        ] {
            assert!(source.contains(line), "{line} in\n{source}");
        }
        assert_eq!(doc.online_paths(), ["ProcerionLdState_N2_B1_C2_Counter.CV"]);
        // Saved with the project, and read and written by an agent.
        assert_eq!(toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(), doc);
        let json = crate::diagram_json::ladder(&doc);
        assert_eq!(crate::diagram_json::ladder_from(&json, &Document::default()).unwrap().rungs, doc.rungs);
        // Found as what they are, and by the variables they use.
        let filter = |part, exact_binding| SearchFilter { part: Some(part), exact_binding, include_disabled: true };
        assert_eq!(doc.search_filtered("", filter(InspectorPart::Counter, false))[0].contact, Some(1));
        assert_eq!(doc.search_filtered("fb_add", filter(InspectorPart::Block, false))[0].branch, 1);
        assert_eq!(doc.search_filtered("sum", filter(InspectorPart::Contact, true)).len(), 1);
        // A wrong value marks the place.
        assert!(doc.binding_report(BRANCH_DECLARATIONS).all.iter().all(Vec::is_empty));
        let mut wrong = doc.clone();
        wrong.rungs[1].branches[0][1].counter.as_mut().unwrap().value = "Sum".into();
        wrong.rungs[1].branches[1][1].block.as_mut().unwrap().inputs.insert("Step".into(), "Missing".into());
        let report = wrong.binding_report(BRANCH_DECLARATIONS);
        for branch in 0..2 {
            assert!(report.marks(1, BindingTarget::Contact { branch, index: 1 }), "{:?}", report.all);
        }
        // Only one of them in a place, and not with a variable.
        wrong = doc.clone();
        wrong.rungs[1].branches[0][1].variable = "Gate".into();
        assert!(wrong.validate().unwrap_err().contains("not more than one"));
        assert!(Document { schema_version: 15, ..doc }.validate().unwrap_err().contains("schema 16"));
    }
    #[test]
    fn a_variable_is_replaced_in_the_boxes_of_the_branches_too() {
        let doc = boxed_rungs();
        let declarations = BRANCH_DECLARATIONS.replace("Count : INT;", "Count, Other : INT;");
        let (replaced, hits) = doc.preview_rebind("Count", "Other", &declarations, true).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(replaced.rungs[1].branches[0][1].counter.as_ref().unwrap().value, "Other");
        assert!(doc.preview_rebind("Sum", "Count", &declarations, true).is_err(), "the pin is a DINT");
    }
    #[test]
    fn the_toolbox_puts_counters_and_blocks_in_the_selected_branch() {
        crate::ladder_blocks::set_for_test(vec![crate::ladder_blocks::parse("FB_Add", ADD_BLOCK)]);
        let mut doc = Document { schema_version: 7, rungs: vec![flow_rung("Motor", Coil::Normal, "Start", "")] };
        let (selection, _) = doc.apply_palette(PaletteAction::Counter(CounterKind::Ctud), (0, 0, Some(0)), false).unwrap();
        assert_eq!(selection, (0, 0, Some(1)));
        doc.apply_palette(PaletteAction::Counter(CounterKind::Ctd), selection, false).unwrap();
        assert_eq!(doc.rungs[0].branches[0][1].caption(), "CTD PV 10");
        let (selection, part) = doc.apply_palette(PaletteAction::Block, selection, false).unwrap();
        assert_eq!((selection, part), ((0, 0, Some(2)), InspectorPart::Contact));
        assert!(doc.rungs[0].counter.is_none() && doc.rungs[0].block.is_none());
        // Dropped on the network they are the network's, as before.
        doc.apply_palette(PaletteAction::NetworkBlock, selection, false).unwrap();
        assert!(doc.rungs[0].block.is_some());
        assert_eq!(doc.schema_version, 16);
    }
    /// Native LD has no boxes in branches: each becomes a network before its own.
    #[test]
    fn boxes_in_branches_travel_through_plcopen_as_networks() {
        let doc = boxed_rungs();
        let (native, declarations) = crate::plcopen_ld::portable_body(&doc, "Boxes", BRANCH_DECLARATIONS).unwrap();
        let file = crate::plcopen::export_graphical(&format!("{ADD_BLOCK}PROGRAM Boxes\n{declarations}\nEND_PROGRAM\n"), "2027-01-02T12:00:00Z", "Boxes", &native).unwrap();
        let pous = crate::plcopen_import::parse(&file).unwrap();
        let imported = pous.iter().find(|pou| pou.name == "Boxes").unwrap().ladder.clone().unwrap();
        // The pulse, the counter, its branch, the block, its branch, and the network itself.
        assert_eq!(imported.rungs.len(), 6, "{imported:?}");
        assert!(imported.rungs[1].counter.is_some() && imported.rungs[3].block.is_some());
        assert!(imported.rungs.iter().all(|rung| rung.contacts().iter().all(|contact| !contact.is_box())));
        // Two timers the same way, without reading the branches in turn.
        let timed = Document { schema_version: 15, rungs: vec![timed_rung()] };
        let (_, declarations) = crate::plcopen_ld::portable_body(&timed, "Timed", "VAR Start, Stop, Hold, Motor : BOOL; END_VAR").unwrap();
        assert!(declarations.contains("PLCopenLdPower_2 : BOOL;") && !declarations.contains("PLCopenLdPower_3"), "{declarations}");
    }
    /// The program and its PLCopen form do the same on the runtime.
    #[test]
    #[ignore]
    fn counters_and_blocks_in_branches_run_on_the_procerion_runtime() {
        let doc = boxed_rungs();
        let (native, declarations) = crate::plcopen_ld::portable_body(&doc, "Boxes", BRANCH_DECLARATIONS).unwrap();
        let file = crate::plcopen::export_graphical(&format!("{ADD_BLOCK}PROGRAM Boxes\n{declarations}\nEND_PROGRAM\n"), "2027-01-02T12:00:00Z", "Boxes", &native).unwrap();
        let pous = crate::plcopen_import::parse(&file).unwrap();
        let imported = pous.iter().find(|pou| pou.name == "Boxes").unwrap();
        for program in [
            doc.compile("Boxes", BRANCH_DECLARATIONS).unwrap(),
            imported.ladder.as_ref().unwrap().compile("Boxes", &imported.declarations).unwrap(),
        ] {
            let run = |scans| crate::sfc::tests::run_native(&format!("{ADD_BLOCK}\n{program}"), scans, "MAININSTANCE.COUNT,MAININSTANCE.SUM,MAININSTANCE.FULL");
            let values = run(8);
            assert_eq!((values["MAININSTANCE.COUNT"].clone(), values["MAININSTANCE.SUM"].clone(), values["MAININSTANCE.FULL"].clone()), (4.into(), 16.into(), false.into()), "{values}");
            let values = run(9);
            assert_eq!((values["MAININSTANCE.COUNT"].clone(), values["MAININSTANCE.FULL"].clone()), (5.into(), true.into()), "{values}");
        }
    }
    #[test]
    #[ignore = "writes a picture when PROCERION_UI_PREVIEW is set"]
    fn write_a_preview_of_boxes_in_branches() {
        let Some(folder) = crate::ui_preview::folder() else { return };
        let mut doc = boxed_rungs();
        std::fs::write(folder.join("ladder-branch-page.svg"), &crate::diagram_pages::ladder_pages("Boxes", 2, &doc.rungs[1], crate::diagram_pages::Paper::A4)[0]).unwrap();
        doc.rungs.push(timed_rung());
        doc.upgrade_schema();
        let declarations = BRANCH_DECLARATIONS.replace("Full, Ran", "Full, Ran, Start, Stop, Hold, Motor");
        for (name, selection) in [("counter", (1usize, 0usize, Some(1usize))), ("block", (1, 1, Some(1)))] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("ladder-branch-preview");
            ctx.data_mut(|data| {
                data.insert_temp(id.with("ladder-selection"), selection);
                data.insert_temp(id.with("ladder-part"), InspectorPart::Contact);
            });
            crate::online_values::set_for_test(&ctx, &[("ProcerionLdState_N2_B1_C2_Counter.CV", "INT", "3"), ("Count", "INT", "3"), ("Sum", "DINT", "16"), ("Gate", "BOOL", "TRUE")]);
            let mut history = History::default();
            let svg = crate::ui_preview::render(&ctx, Vec2::new(1300., 900.), |ctx| {
                egui::Panel::right("properties").exact_size(340.).show(ctx, |ui| doc.show_properties(ui, true, &declarations, &mut history, id));
                egui::CentralPanel::default().show(ctx, |ui| { doc.show_with_id(ui, true, &declarations, "Boxes", &mut history, id); });
            });
            std::fs::write(folder.join(format!("ladder-branch-{name}.svg")), svg).unwrap();
        }
    }
    /// Export to PLCopen XML and import again.
    fn through_plcopen(doc: &Document, declarations: &str) -> Document {
        let xml = crate::plcopen_ld::body(doc, "Flow", declarations).unwrap();
        let file = crate::plcopen::export_graphical(&format!("PROGRAM Flow {declarations} END_PROGRAM"), "2026-12-05T12:00:00Z", "Flow", &xml).unwrap();
        crate::plcopen_import::parse(&file).unwrap()[0].ladder.clone().unwrap()
    }
    /// A jump back runs networks 1–3 twice in each scan: `Seen` is only set in the second pass.
    /// `cargo test ladder::tests::a_jump_back -- --ignored` (needs a release runtime).
    #[test]
    #[ignore]
    fn a_jump_back_runs_on_the_procerion_runtime() {
        let mut flip = flow_rung("Pass2", Coil::Normal, "Pass", "");
        flip.branches[0].contacts[0].normally_closed = true;
        let doc = Document {
            schema_version: 10,
            rungs: vec![
                flow_rung("Seen", Coil::Set, "Pass", "Top"),
                flip,
                flow_rung("Pass", Coil::Set, "Pass2", ""),
                flow_rung("Top", Coil::Jump, "Pass2", ""),
                flow_rung("Pass", Coil::Reset, "Pass", ""),
            ],
        };
        let source = doc.compile("Loop", "VAR Pass, Pass2, Seen : BOOL; END_VAR").unwrap();
        let values = crate::sfc::tests::run_native(&source, 3, "MAININSTANCE.SEEN,MAININSTANCE.PASS,MAININSTANCE.PASS2");
        assert_eq!(values["MAININSTANCE.SEEN"], true, "the second pass ran: {values}");
        assert_eq!(values["MAININSTANCE.PASS"], false, "the scan ended: {values}");
        assert_eq!(values["MAININSTANCE.PASS2"], false, "{values}");
    }
    #[test]
    fn edge_coils_give_one_scan_pulses() {
        let doc = Document {
            schema_version: 10,
            rungs: vec![
                flow_rung("Pulse", Coil::Rising, "Gate", ""),
                flow_rung("Drop", Coil::Falling, "Gate", ""),
            ],
        };
        let source = doc.compile("Edges", FLOW_DECLARATIONS).unwrap();
        assert!(source.contains("Pulse := ProcerionLdState_N1_Coil_Sample AND NOT ProcerionLdState_N1_Coil_Previous;"), "{source}");
        assert!(source.contains("Drop := ProcerionLdState_N2_Coil_Previous AND NOT ProcerionLdState_N2_Coil_Sample;"), "{source}");
        assert!(source.contains("ProcerionLdState_N2_Coil_Previous := ProcerionLdState_N2_Coil_Sample;"), "{source}");
    }
    #[test]
    fn jumps_must_go_forward_to_one_label_and_need_schema_10() {
        let compile = |rungs: Vec<Rung>, schema| Document { schema_version: schema, rungs }.compile("Flow", FLOW_DECLARATIONS).unwrap_err();
        // A jump back makes the networks a loop on a program counter.
        let source = Document { schema_version: 10, rungs: vec![flow_rung("A", Coil::Normal, "Gate", "Top"), flow_rung("Top", Coil::Jump, "Skip", "")] }.compile("Flow", FLOW_DECLARATIONS).unwrap();
        assert!(source.contains("ProcerionLdState_Pc : DINT;"), "{source}");
        assert!(source.contains("WHILE ProcerionLdState_Pc <> 0 DO"), "{source}");
        assert!(source.contains("        IF ProcerionLdState_Jump2 THEN\n            ProcerionLdState_Pc := 1;"), "{source}");
        let error = compile(vec![flow_rung("Nowhere", Coil::Jump, "Skip", ""), flow_rung("A", Coil::Normal, "Gate", "")], 10);
        assert!(error.contains("no network has the label"), "{error}");
        let error = compile(vec![flow_rung("A", Coil::Normal, "Gate", "Same"), flow_rung("B", Coil::Normal, "Gate", "same")], 10);
        assert!(error.contains("used twice"), "{error}");
        let error = compile(vec![flow_rung("A", Coil::Normal, "Gate", "Not a name")], 10);
        assert!(error.contains("must be a name"), "{error}");
        let error = compile(vec![flow_rung("Pulse", Coil::Rising, "Gate", "")], 9);
        assert!(error.contains("schema 10"), "{error}");
        let mut doc = Document { schema_version: 7, rungs: vec![flow_rung("", Coil::Return, "Stop", "")] };
        doc.raise_schema();
        assert_eq!(doc.schema_version, 10);
        assert!(doc.compile("Flow", FLOW_DECLARATIONS).is_ok());
    }
    #[test]
    fn edge_coils_jumps_labels_and_returns_travel_through_plcopen() {
        let decl = FLOW_DECLARATIONS;
        let doc = Document { schema_version: 10, rungs: vec![flow_rung("Pulse", Coil::Rising, "Gate", ""), flow_rung("Drop", Coil::Falling, "Gate", "")] };
        let xml = crate::plcopen_ld::body(&doc, "Edges", decl).unwrap();
        assert!(xml.contains("edge=\"rising\"") && xml.contains("edge=\"falling\""), "{xml}");
        let file = crate::plcopen::export_graphical(&format!("PROGRAM Edges {decl} END_PROGRAM"), "2026-12-05T12:00:00Z", "Edges", &xml).unwrap();
        let imported = crate::plcopen_import::parse(&file).unwrap();
        let model = imported[0].ladder.as_ref().unwrap();
        assert_eq!(model.schema_version, 10);
        assert_eq!(model.rungs.iter().map(|r| r.coil).collect::<Vec<_>>(), [Coil::Rising, Coil::Falling]);
        // Jumps (forward and back), labels and returns are TC6 jump, label and return elements.
        let mut back = flow_rung("Top", Coil::Jump, "Stop", "");
        back.name = "Again".into();
        back.comment = "Back to the top".into();
        let jump = Document {
            schema_version: 10,
            rungs: vec![
                flow_rung("Later", Coil::Jump, "Skip", "Top"),
                flow_rung("A", Coil::Normal, "Gate", ""),
                back,
                flow_rung("", Coil::Return, "Stop", "Later"),
                flow_rung("B", Coil::Normal, "Gate", ""),
            ],
        };
        let xml = crate::plcopen_ld::body(&jump, "Flow", decl).unwrap();
        assert!(xml.contains("<label localId=\"1\" executionOrderId=\"1\" label=\"Top\""), "{xml}");
        assert!(xml.contains(" label=\"Later\" height=\"40\""), "{xml}");
        assert_eq!(xml.matches("<return ").count(), 1, "{xml}");
        let imported = through_plcopen(&jump, decl);
        assert_eq!(imported, jump);
        assert_eq!(imported.compile("Flow", decl).unwrap(), jump.compile("Flow", decl).unwrap());
        // A label on a network with an edge contact moves to its edge-state networks.
        let mut edged = jump.clone();
        edged.rungs[1].label = "Edge".into();
        edged.rungs[1].branches[0].contacts[0].edge = Edge::Rising;
        edged.rungs[2].output = "Edge".into();
        let (xml, declarations) = crate::plcopen_ld::portable_body(&edged, "Flow", decl).unwrap();
        let file = crate::plcopen::export_graphical(&format!("PROGRAM Flow {declarations} END_PROGRAM"), "2026-12-05T12:00:00Z", "Flow", &xml).unwrap();
        let portable = crate::plcopen_import::parse(&file).unwrap()[0].ladder.clone().unwrap();
        assert_eq!(portable.rungs[1].label, "Edge");
        assert_eq!(portable.rungs[1].name, "Edge sample");
        assert!(portable.rungs[4].label.is_empty());
    }
    fn comparison_fixture() -> (Document, String) {
        let mut doc = Document {
            schema_version: 8,
            rungs: vec![],
        };
        for (operator, output) in [
            (CompareOp::Eq, "ResultEQ"),
            (CompareOp::Ne, "ResultNE"),
            (CompareOp::Lt, "ResultLT"),
            (CompareOp::Le, "ResultLE"),
            (CompareOp::Gt, "ResultGT"),
            (CompareOp::Ge, "ResultGE"),
        ] {
            doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                output: output.into(),
                branches: vec![vec![contact("Gate")].into()],
                comparison: Some(Comparison {
                    operator,
                    left: "Measured".into(),
                    right: "Limit".into(),
                }),
                ..Default::default()
            });
        }
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            output: "ConstantRange".into(),
            branches: vec![vec![contact("Gate")].into()],
            comparison: Some(Comparison {
                operator: CompareOp::Le,
                left: "-32768".into(),
                right: "32767".into(),
            }),
            ..Default::default()
        });
        (doc,"VAR Gate,ResultEQ,ResultNE,ResultLT,ResultLE,ResultGT,ResultGE,ConstantRange : BOOL; Measured,Limit,Other : INT; END_VAR".into())
    }
    fn comparison_pipeline_fixture() -> (Document, String) {
        let mut doc = Document::default();
        let rung = &mut doc.rungs[0];
        rung.branches = vec![vec![contact("Enable")].into()];
        rung.comparison = Some(Comparison {
            operator: CompareOp::Ge,
            left: "Measured".into(),
            right: "Limit".into(),
        });
        rung.counter = Some(Counter {
            kind: CounterKind::Ctu,
            preset: 2,
            control: "ResetCount".into(),
            value: "CountValue".into(),
            down: String::new(),
            load: String::new(),
            lower_output: false,
        });
        rung.timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        doc.upgrade_schema();
        (doc,"VAR Enable,ResetCount,Lamp : BOOL; Measured,Limit,CountValue : INT; Elapsed : TIME; END_VAR".into())
    }
    #[test]
    fn palette_network_drag_inserts_before_after_or_at_footer_with_one_undo() {
        for (editable, foreign, count, after, footer) in [
            (true, false, 1, false, false),
            (true, false, 1, true, false),
            (true, false, 0, false, true),
            (true, false, 1, false, true),
            (false, false, 1, false, false),
            (true, true, 1, false, false),
            (true, false, 128, false, false),
        ] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("network-insert-drag");
            let palette_id = if foreign { egui::Id::unique("other") } else { id };
            let mut doc = Document {
                rungs: (0..count)
                    .map(|index| Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                        name: if index == 0 {
                            "Target network".into()
                        } else {
                            format!("N{index}")
                        },
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1400.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Panel::right("network-insert-palette")
                            .exact_size(320.)
                            .show(ctx, |ui| show_palette(ui, palette_id, editable));
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let find = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
            };
            let source = find("Network") + Vec2::new(0., 20.);
            let target = if footer {
                find("+  Add network")
            } else if after {
                find("B1") + Vec2::new(80., 55.)
            } else {
                find("Target network")
            };
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(-16., 0.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ] {
                let _ = render(&mut doc, &mut history, events);
            }
            if editable && !foreign && count < 128 {
                let index = usize::from(after || (footer && count > 0));
                assert_eq!(doc.rungs.len(), count + 1);
                assert!(doc.rungs[index].output.is_empty());
                assert!(doc.rungs[index].branches[0][0].variable.is_empty());
                assert_eq!(ctx.data_mut(|data|data.get_temp::<usize>(id.with("ladder-network-variables"))),Some(index));
                let mut remaining = doc.clone();
                remaining.rungs.remove(index);
                assert_eq!(remaining, original);
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn comparison_palette_keeps_existing_operator_operands_and_other_stages() {
        let mut doc = Document::default();
        doc.rungs[0].comparison = Some(Comparison {
            operator: CompareOp::Ge,
            left: "Measured".into(),
            right: "Threshold".into(),
        });
        doc.upgrade_schema();
        let original = doc.clone();
        assert_eq!(
            doc.apply_palette(PaletteAction::Comparison, (0, 0, None), false),
            Some(((0, 0, None), InspectorPart::Comparison))
        );
        assert_eq!(doc, original);
    }

    #[test]
    fn dragging_palette_coils_and_comparison_preserves_binding_and_other_stages() {
        for (label, editable, foreign) in [
            ("Coil", true, false),
            ("Negated coil", true, false),
            ("Set coil", true, false),
            ("Reset coil", true, false),
            ("INT comparison", true, false),
            ("Set coil", false, false),
            ("INT comparison", true, true),
        ] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("other-stage-drop");
            let palette_id = if foreign { egui::Id::unique("other") } else { id };
            let mut doc = Document::default();
            doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                name: "Target network".into(),
                output: "Result".into(),
                coil: if label == "Coil" {
                    Coil::Negated
                } else {
                    Coil::Normal
                },
                timer: Some(Timer {
                    kind: TimerKind::Ton,
                    preset_ms: 250,
                    elapsed: "Elapsed".into(),
                }),
                counter: Some(Counter {
                    kind: CounterKind::Ctu,
                    preset: 5,
                    control: "Reset".into(),
                    value: "CV".into(),
                    down: String::new(),
                    load: String::new(),
                    lower_output: false,
                }),
                ..Default::default()
            });
            doc.upgrade_schema();
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1800.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Panel::right("other-stage-palette")
                            .exact_size(320.)
                            .show(ctx, |ui| show_palette(ui, palette_id, editable));
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp,Result:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let find = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
            };
            let source = find(label) + Vec2::new(0., 20.);
            let target = find("Target network");
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(-16., 0.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ] {
                let _ = render(&mut doc, &mut history, events);
            }
            if editable && !foreign {
                assert_eq!(doc.rungs[0], original.rungs[0]);
                let target = &doc.rungs[1];
                let expected_part = if label == "INT comparison" {
                    assert!(target.comparison.is_some());
                    InspectorPart::Comparison
                } else {
                    assert_eq!(
                        target.coil,
                        match label {
                            "Coil" => Coil::Normal,
                            "Negated coil" => Coil::Negated,
                            "Set coil" => Coil::Set,
                            _ => Coil::Reset,
                        }
                    );
                    InspectorPart::Coil
                };
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<InspectorPart>(id.with("ladder-part"))),
                    Some(expected_part)
                );
                assert_eq!(target.output, "Result");
                assert_eq!(target.timer, original.rungs[1].timer);
                assert_eq!(target.counter, original.rungs[1].counter);
                assert_eq!(target.branches, original.rungs[1].branches);
                assert!(doc.validate().is_ok());
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn timer_palette_switch_preserves_preset_elapsed_and_other_stages() {
        let mut doc = Document::default();
        doc.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 2750,
            elapsed: "Elapsed".into(),
        });
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctu,
            preset: 7,
            control: "Reset".into(),
            value: "Count".into(),
            down: String::new(),
            load: String::new(),
            lower_output: false,
        });
        doc.upgrade_schema();
        let original = doc.clone();
        doc.apply_palette(PaletteAction::Timer(TimerKind::Tof), (0, 0, None), false)
            .unwrap();
        let timer = doc.rungs[0].timer.as_ref().unwrap();
        assert_eq!(timer.kind, TimerKind::Tof);
        assert_eq!(timer.preset_ms, 2750);
        assert_eq!(timer.elapsed, "Elapsed");
        assert_eq!(doc.rungs[0].counter, original.rungs[0].counter);
        assert_eq!(doc.rungs[0].branches, original.rungs[0].branches);
        assert!(doc.validate().is_ok());
    }

    #[test]
    fn counter_palette_switch_retains_common_settings_and_removes_ctud_only_fields() {
        let mut doc = Document::default();
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 42,
            control: "Reset".into(),
            value: "CV".into(),
            down: "Down".into(),
            load: "Load".into(),
            lower_output: true,
        });
        doc.upgrade_schema();
        let original = doc.clone();
        doc.apply_palette(
            PaletteAction::Counter(CounterKind::Ctu),
            (0, 0, None),
            false,
        )
        .unwrap();
        let counter = doc.rungs[0].counter.as_ref().unwrap();
        assert_eq!(counter.preset, 42);
        assert_eq!(counter.control, "Reset");
        assert_eq!(counter.value, "CV");
        assert!(counter.down.is_empty() && counter.load.is_empty() && !counter.lower_output);
        assert!(doc.validate().is_ok());
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
    }

    #[test]
    fn dragging_palette_timer_or_counter_sets_only_target_network_stage() {
        for (label, editable, foreign) in [
            ("TON", true, false),
            ("TOF", true, false),
            ("TP", true, false),
            ("CTU", true, false),
            ("CTD", true, false),
            ("CTUD", true, false),
            ("TON", false, false),
            ("CTU", true, true),
        ] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("stage-drop");
            let palette_id = if foreign { egui::Id::unique("other") } else { id };
            let mut doc = Document::default();
            doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                name: "Target network".into(),
                ..Default::default()
            });
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1800.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Panel::right("stage-palette")
                            .exact_size(320.)
                            .show(ctx, |ui| show_palette(ui, palette_id, editable));
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let find = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
            };
            let source = find(label) + Vec2::new(0., 20.);
            let target = find("Target network");
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(-16., 0.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ] {
                let _ = render(&mut doc, &mut history, events);
            }
            if editable && !foreign {
                assert_eq!(doc.rungs[0], original.rungs[0]);
                if label.starts_with('T') {
                    assert_eq!(
                        format!("{:?}", doc.rungs[1].timer.as_ref().unwrap().kind).to_uppercase(),
                        label
                    );
                } else {
                    assert_eq!(
                        format!("{:?}", doc.rungs[1].counter.as_ref().unwrap().kind).to_uppercase(),
                        label
                    );
                }
                assert_eq!(doc.rungs[1].branches, original.rungs[1].branches);
                assert_eq!(doc.rungs[1].output, original.rungs[1].output);
                assert!(doc.validate().is_ok());
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn palette_contact_drag_places_at_pointer_opens_setup_and_undoes_once() {
        for (closed, editable, len, foreign) in [
            (false, true, 1, false),
            (true, true, 1, false),
            (false, true, 0, false),
            (false, false, 1, false),
            (false, true, 32, false),
            (false, true, 1, true),
        ] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("palette-drop");
            let palette_id = if foreign { egui::Id::unique("other") } else { id };
            let mut doc = Document::default();
            doc.rungs[0].branches[0] = vec![contact("Enable"); len].into();
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::Panel::right("palette-test")
                            .exact_size(320.)
                            .show(ctx, |ui| show_palette(ui, palette_id, editable));
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let find = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
            };
            let source =
                find(if closed { "NC contact" } else { "NO contact" }) + Vec2::new(0., 20.);
            let target = find("B1") + Vec2::new(105., 18.);
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(-16., 0.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ] {
                let _ = render(&mut doc, &mut history, events);
            }
            if editable && len < 32 && !foreign {
                assert_eq!(doc.rungs[0].branches[0].len(), len + 1);
                let index = usize::from(len > 0);
                let contact = &doc.rungs[0].branches[0][index];
                assert!(contact.variable.is_empty());
                assert_eq!(contact.normally_closed, closed);
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<String>(
                        id.with("ladder-network-variables").with("focus-field")
                    )),
                    Some(format!("Branch 1 · Contact {}", index + 1))
                );
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn keyboard_enter_and_insert_open_contextual_setup_and_obey_capacity_and_readonly() {
        for (key, editable, len) in [
            (egui::Key::Enter, true, 1),
            (egui::Key::Enter, false, 1),
            (egui::Key::Enter, true, 0),
            (egui::Key::Insert, true, 1),
            (egui::Key::Insert, true, 0),
            (egui::Key::Insert, false, 1),
            (egui::Key::Insert, true, 32),
        ] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("keyboard-setup");
            let mut doc = Document::default();
            doc.rungs[0].branches[0] = vec![contact("Enable"); len].into();
            let original = doc.clone();
            let mut history = History::default();
            ctx.data_mut(|data| {
                data.insert_temp(
                    id.with("ladder-selection"),
                    (0usize, 0usize, (len > 0).then_some(0usize)),
                );
                data.insert_temp(id.with("ladder-part"), InspectorPart::Contact);
            });
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let _ = render(
                &mut doc,
                &mut history,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            let requested =
                ctx.data_mut(|data| data.get_temp::<usize>(id.with("ladder-network-variables")));
            let inserted = key == egui::Key::Insert && editable && len < 32;
            assert_eq!(
                requested.is_some(),
                key == egui::Key::Enter || inserted,
                "{key:?} editable={editable} len={len}"
            );
            if inserted {
                let index = usize::from(len > 0);
                assert_eq!(doc.rungs[0].branches[0].len(), len + 1);
                assert!(doc.rungs[0].branches[0][index].variable.is_empty());
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<String>(
                        id.with("ladder-network-variables").with("focus-field")
                    )),
                    Some(format!("Branch 1 · Contact {}", index + 1))
                );
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn contact_navigation_handles_branches_networks_empty_rows_and_boundaries() {
        let mut doc = Document::default();
        doc.rungs[0].branches = vec![
            vec![contact("A"), contact("B"), contact("C")].into(),
            Vec::new().into(),
            vec![contact("D")].into(),
        ];
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            branches: vec![vec![contact("E"), contact("F")].into()],
            ..Default::default()
        });
        use egui::Key::*;
        assert_eq!(
            doc.navigate_contact((0, 0, Some(1)), Home),
            Some((0, 0, Some(0)))
        );
        assert_eq!(
            doc.navigate_contact((0, 0, Some(1)), End),
            Some((0, 0, Some(2)))
        );
        assert_eq!(
            doc.navigate_contact((0, 0, Some(1)), ArrowLeft),
            Some((0, 0, Some(0)))
        );
        assert_eq!(
            doc.navigate_contact((0, 0, Some(1)), ArrowRight),
            Some((0, 0, Some(2)))
        );
        assert_eq!(
            doc.navigate_contact((0, 0, Some(2)), ArrowDown),
            Some((0, 1, None))
        );
        assert_eq!(
            doc.navigate_contact((0, 1, None), ArrowDown),
            Some((0, 2, Some(0)))
        );
        assert_eq!(
            doc.navigate_contact((0, 2, Some(0)), ArrowDown),
            Some((1, 0, Some(0)))
        );
        assert_eq!(
            doc.navigate_contact((1, 0, Some(1)), ArrowUp),
            Some((0, 2, Some(0)))
        );
        for (selection, key) in [
            ((0, 0, Some(0)), ArrowLeft),
            ((0, 0, Some(0)), ArrowUp),
            ((1, 0, Some(1)), ArrowDown),
            ((99, 0, None), Home),
            ((0, 0, Some(99)), End),
            ((0, 1, None), End),
        ] {
            assert_eq!(doc.navigate_contact(selection, key), None);
        }
    }

    #[test]
    fn keyboard_navigation_reveals_target_without_modifying_diagram_or_history() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("contact-navigation");
            let mut doc = Document::default();
            doc.rungs[0].branches[0].push(contact("Second"));
            doc.rungs.push(Rung::default());
            let original = doc.clone();
            let mut history = History::default();
            let mut folds = NetworkFolds::default();
            folds.reconcile(&doc.rungs);
            folds.collapsed.insert(1);
            ctx.data_mut(|data| {
                data.insert_temp(id.with("ladder-selection"), (0usize, 0usize, Some(0usize)));
                data.insert_temp(id.with("ladder-part"), InspectorPart::Contact);
                data.insert_temp(id.with("ladder-network-folds"), folds);
            });
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Second,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            for (key, expected) in [
                (egui::Key::ArrowRight, (0, 0, Some(1))),
                (egui::Key::ArrowDown, (1, 0, Some(0))),
                (egui::Key::ArrowUp, (0, 0, Some(0))),
            ] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Default::default(),
                    }],
                );
                assert_eq!(
                    ctx.data_mut(
                        |data| data.get_temp::<LadderSelection>(id.with("ladder-selection"))
                    ),
                    Some(expected)
                );
            }
            assert!(!ctx
                .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
                .unwrap()
                .collapsed
                .contains(&1));
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }

    #[test]
    fn branch_paste_preserves_contacts_other_network_fields_and_undoes_once() {
        let source: Branch = vec![
            Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Shared".into(),
                normally_closed: false,
                edge: Edge::Falling,
            },
            contact("Other"),
        ]
        .into();
        let mut doc = Document::default();
        let original = doc.clone();
        assert_eq!(doc.paste_branch(0, 0, &source), Some(1));
        assert_eq!(doc.rungs[0].branches[1], source);
        let mut expected = original.clone();
        expected.rungs[0].branches.push(source.clone());
        expected.upgrade_schema();
        assert_eq!(doc, expected);
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
        for (network, after) in [(99, 0), (0, 99)] {
            assert_eq!(doc.paste_branch(network, after, &source), None);
            assert_eq!(doc, original);
        }
        assert!(doc
            .paste_branch(0, 0, &vec![contact("TooMany"); 33].into())
            .is_none());
        assert!(doc
            .paste_branch(0, 0, &vec![contact(&"x".repeat(129))].into())
            .is_none());
        assert_eq!(doc, original);
        doc.rungs[0].branches = vec![source.clone(); 16];
        let full = doc.clone();
        assert!(doc.paste_branch(0, 0, &source).is_none());
        assert_eq!(doc, full);
        doc = original;
        assert_eq!(doc.paste_branch(0, 0, &Vec::new().into()), Some(1));
        assert!(doc.rungs[0].branches[1].is_empty());
    }

    #[test]
    fn a_branch_is_pasted_from_the_ribbon_only_in_an_editable_view() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("branch-paste-ui");
            let mut doc = Document::default();
            let original = doc.clone();
            let mut history = History::default();
            let copied: Branch = vec![contact("Shared"), contact("Other")].into();
            ctx.data_mut(|data| data.insert_temp(branch_clipboard_id(), copied.clone()));
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            crate::diagram_tools::ask(&ctx, id, Tool::PasteBranch);
            let _ = render(&mut doc, &mut history, vec![]);
            let _ = render(&mut doc, &mut history, vec![]);
            if editable {
                assert_eq!(doc.rungs[0].branches[1], copied);
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn cutting_contact_preserves_clipboard_details_and_undoes_without_declarations() {
        let mut doc = Document::default();
        let original = doc.clone();
        let selected = doc.rungs[0].branches[0][0].clone();
        assert!(doc.cut_contact((0, 0, None)).is_none());
        assert!(doc.cut_contact((0, 0, Some(99))).is_none());
        assert_eq!(doc, original);
        let copied = doc.cut_contact((0, 0, Some(0))).unwrap();
        assert_eq!(copied, selected);
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
        assert_eq!(copied, selected);
    }

    #[test]
    fn cut_shortcut_and_native_cut_respect_readonly_and_support_cross_editor_paste() {
        for (native, editable) in [(true, true), (false, true), (true, false), (false, false)] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("cut-source");
            let mut doc = Document::default();
            doc.rungs[0].branches[0] = vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Shared".into(),
                normally_closed: true,
                edge: Edge::Falling,
            }]
            .into();
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, id, editable, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Shared,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            ctx.data_mut(|data| {
                data.insert_temp(id.with("ladder-selection"), (0usize, 0usize, Some(0usize)))
            });
            let _ = render(&mut doc, &mut history, id, editable, vec![]);
            let _ = render(
                &mut doc,
                &mut history,
                id,
                editable,
                vec![if native {
                    egui::Event::Cut
                } else {
                    egui::Event::Key {
                        key: egui::Key::X,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::COMMAND,
                    }
                }],
            );
            if editable {
                assert!(doc.rungs[0].branches[0].is_empty());
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<Contact>(contact_clipboard_id())),
                    Some(original.rungs[0].branches[0][0].clone())
                );
                let mut dest = Document::default();
                let mut dest_history = History::default();
                let dest_id = egui::Id::unique("cut-destination");
                let initial = dest.clone();
                let _ = render(&mut dest, &mut dest_history, dest_id, true, vec![]);
                let _ = render(
                    &mut dest,
                    &mut dest_history,
                    dest_id,
                    true,
                    vec![egui::Event::Paste(String::new())],
                );
                assert_eq!(
                    dest.rungs[0].branches[0].last(),
                    Some(&original.rungs[0].branches[0][0])
                );
                assert!(dest_history.undo(&mut dest));
                assert_eq!(dest, initial);
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
                assert!(ctx
                    .data_mut(|data| data.get_temp::<Contact>(contact_clipboard_id()))
                    .is_none());
            }
        }
    }

    #[test]
    fn contact_clipboard_copies_readonly_and_pastes_across_editors_with_one_undo() {
        for native in [true, false] {
            let ctx = egui::Context::default();
            let src_id = egui::Id::unique("contact-source");
            let dest_id = egui::Id::unique("contact-destination");
            let mut source = Document::default();
            source.rungs[0].branches[0][0] = Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Shared".into(),
                normally_closed: false,
                edge: Edge::Falling,
            };
            source.upgrade_schema();
            let original_source = source.clone();
            let mut source_history = History::default();
            let mut dest = Document::default();
            dest.rungs[0]
                .branches
                .push(vec![contact("Destination")].into());
            let original_dest = dest.clone();
            let mut dest_history = History::default();
            ctx.data_mut(|data| {
                data.insert_temp(
                    src_id.with("ladder-selection"),
                    (0usize, 0usize, Some(0usize)),
                );
                data.insert_temp(
                    dest_id.with("ladder-selection"),
                    (0usize, 1usize, Some(0usize)),
                );
            });
            let render = |doc: &mut Document, history: &mut History, id, editable, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp,Destination:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let key = |key| egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            };
            let _ = render(&mut source, &mut source_history, src_id, false, vec![]);
            let _ = render(
                &mut source,
                &mut source_history,
                src_id,
                false,
                vec![if native {
                    egui::Event::Copy
                } else {
                    key(egui::Key::C)
                }],
            );
            assert_eq!(
                ctx.data_mut(|data| data.get_temp::<Contact>(contact_clipboard_id())),
                Some(source.rungs[0].branches[0][0].clone())
            );
            let _ = render(&mut dest, &mut dest_history, dest_id, true, vec![]);
            let _ = render(
                &mut dest,
                &mut dest_history,
                dest_id,
                true,
                vec![if native {
                    egui::Event::Paste("ignored OS text".into())
                } else {
                    key(egui::Key::V)
                }],
            );
            assert_eq!(dest.rungs[0].branches[1].len(), 2);
            assert_eq!(dest.rungs[0].branches[1][1], source.rungs[0].branches[0][0]);
            assert_eq!(
                dest.rungs[0].branches[0],
                original_dest.rungs[0].branches[0]
            );
            assert!(dest
                .binding_report("VAR Enable,Lamp,Destination:BOOL; END_VAR")
                .networks[0]
                .is_some());
            assert!(dest_history.undo(&mut dest));
            assert_eq!(dest, original_dest);
            assert!(!dest_history.can_undo(&dest));
            let _ = render(
                &mut dest,
                &mut dest_history,
                dest_id,
                false,
                vec![egui::Event::Paste(String::new())],
            );
            assert_eq!(dest, original_dest);
            assert_eq!(source, original_source);
            assert!(!source_history.can_undo(&source));
        }
    }
    #[test]
    fn contact_clipboard_shortcuts_leave_focused_text_edit_alone() {
        let ctx = egui::Context::default();
        let editor = egui::Id::unique("clipboard-text-guard");
        let text_id = egui::Id::unique("editing-name");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let mut text = "Name".to_owned();
        let copied = contact("ClipboardSignal");
        ctx.data_mut(|data| data.insert_temp(contact_clipboard_id(), copied.clone()));
        let render = |doc: &mut Document, history: &mut History, text: &mut String, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1600., 1100.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add(crate::theme::field(text).id(text_id));
                        doc.show_with_id(
                            ui,
                            true,
                            "VAR Enable,Lamp:BOOL; END_VAR",
                            "Demo",
                            history,
                            editor,
                        );
                    });
                },
            )
        };
        let _ = render(&mut doc, &mut history, &mut text, vec![]);
        ctx.memory_mut(|memory| memory.request_focus(text_id));
        let _ = render(
            &mut doc,
            &mut history,
            &mut text,
            vec![egui::Event::Paste("TextPaste".into())],
        );
        assert!(text.contains("TextPaste"));
        assert_eq!(doc, original);
        let selected =
            ctx.data_mut(|data| data.get_temp::<LadderSelection>(editor.with("ladder-selection")));
        for key in [
            egui::Key::ArrowRight,
            egui::Key::Home,
            egui::Key::End,
            egui::Key::ArrowDown,
        ] {
            let _ = render(
                &mut doc,
                &mut history,
                &mut text,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            assert_eq!(
                ctx.data_mut(
                    |data| data.get_temp::<LadderSelection>(editor.with("ladder-selection"))
                ),
                selected
            );
        }
        for key in [egui::Key::Enter, egui::Key::Insert] {
            ctx.memory_mut(|memory| memory.request_focus(text_id));
            let _ = render(
                &mut doc,
                &mut history,
                &mut text,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                }],
            );
            assert_eq!(doc, original);
            assert!(ctx
                .data_mut(|data| data.get_temp::<usize>(editor.with("ladder-network-variables")))
                .is_none());
        }
        ctx.memory_mut(|memory| memory.request_focus(text_id));
        let _ = render(&mut doc, &mut history, &mut text, vec![egui::Event::Copy]);
        let _ = render(&mut doc, &mut history, &mut text, vec![egui::Event::Cut]);
        assert_eq!(doc, original);
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<Contact>(contact_clipboard_id())),
            Some(copied)
        );
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn paste_contact_rejects_stale_selection_and_preserves_boundaries() {
        let mut doc = Document::default();
        let original = doc.clone();
        assert!(doc
            .paste_contact((0, 0, Some(9)), false, contact("Copied"))
            .is_none());
        assert_eq!(doc, original);
        assert_eq!(
            doc.paste_contact((0, 0, Some(0)), true, contact("Before")),
            Some(0)
        );
        assert_eq!(doc.rungs[0].branches[0][0].variable, "Before");
        assert_eq!(
            doc.paste_contact((0, 0, None), false, contact("End")),
            Some(2)
        );
        doc.rungs[0].branches[0] = vec![contact("Enable"); 32].into();
        let full = doc.clone();
        assert!(doc
            .paste_contact((0, 0, Some(0)), false, contact("TooMany"))
            .is_none());
        assert_eq!(doc, full);
    }
    #[test]
    fn wire_insertion_keeps_existing_contact_order_and_respects_readonly() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let editor = egui::Id::unique("wire-insertion-ui");
            let mut doc = Document::default();
            doc.rungs[0].branches[0] =
                vec![contact("First"), contact("Second"), contact("Third")].into();
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1100.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR First,Second,Third,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                editor,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let a = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "First"))
                .unwrap();
            let b = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "Second"))
                .unwrap();
            let pos = a + (b - a) * 0.5 + Vec2::new(0., 30.);
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            let output = render(&mut doc, &mut history, vec![]);
            let choice = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "Add NC contact"));
            if editable {
                let pos = choice.expect("wire insertion menu");
                for pressed in [true, false] {
                    let _ = render(
                        &mut doc,
                        &mut history,
                        vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                    );
                }
                let branch = &doc.rungs[0].branches[0];
                assert_eq!(
                    branch
                        .iter()
                        .map(|item| item.variable.as_str())
                        .collect::<Vec<_>>(),
                    vec!["First", "", "Second", "Third"]
                );
                assert!(branch[1].normally_closed);
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<String>(
                        editor.with("ladder-network-variables").with("focus-field")
                    ))
                    .as_deref(),
                    Some("Branch 1 · Contact 2")
                );
                assert!(history.undo(&mut doc));
            } else {
                assert!(choice.is_none());
            }
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }
    #[test]
    fn insertion_rejects_stale_positions_and_keeps_capacity_limit() {
        let mut doc = Document::default();
        let original = doc.clone();
        assert!(doc
            .insert_branch_contact(0, 0, Some(2), contact("New"))
            .is_none());
        assert!(doc
            .insert_branch_contact(1, 0, Some(0), contact("New"))
            .is_none());
        assert_eq!(doc, original);
        assert_eq!(
            doc.insert_branch_contact(0, 0, Some(0), contact("Before")),
            Some(0)
        );
        assert_eq!(doc.rungs[0].branches[0][0].variable, "Before");
        doc.rungs[0].branches[0] = vec![contact("Enable"); 32].into();
        let full = doc.clone();
        assert!(doc
            .insert_branch_contact(0, 0, Some(1), contact("New"))
            .is_none());
        assert_eq!(doc, full);
    }
    #[test]
    fn branch_insert_menu_targets_empty_branch_and_undoes_as_one_edit() {
        for (label, closed, edge) in [
            ("Add NO contact", false, Edge::Level),
            ("Add NC contact", true, Edge::Level),
            ("Add rising-edge contact", false, Edge::Rising),
            ("Add falling-edge contact", false, Edge::Falling),
        ] {
            let ctx = egui::Context::default();
            let editor = egui::Id::unique("append-branch-ui");
            let mut doc = Document::default();
            doc.rungs[0].branches.push(Vec::<Contact>::new().into());
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                true,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                editor,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "B2"))
                .unwrap()
                + Vec2::new(0., 34.);
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            let output = render(&mut doc, &mut history, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, label))
                .expect("contact insertion menu");
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            assert_eq!(doc.rungs[0].branches[0], original.rungs[0].branches[0]);
            assert_eq!(doc.rungs[0].branches[1].len(), 1);
            let contact = &doc.rungs[0].branches[1][0];
            assert!(contact.variable.is_empty());
            assert_eq!(contact.normally_closed, closed);
            assert_eq!(contact.edge, edge);
            assert_eq!(
                ctx.data_mut(|data| data.get_temp::<String>(
                    editor.with("ladder-network-variables").with("focus-field")
                ))
                .as_deref(),
                Some("Branch 2 · Contact 1")
            );
            assert!(history.undo(&mut doc));
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }
    #[test]
    fn branch_insert_menu_is_disabled_for_readonly_and_full_branches() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let editor = egui::Id::unique("append-branch-limit");
            let mut doc = Document::default();
            if editable {
                doc.rungs[0].branches[0] = vec![contact("Enable"); 32].into();
            }
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1000.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp:BOOL; END_VAR",
                                "Demo",
                                history,
                                editor,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "B1"))
                .unwrap()
                + Vec2::new(0., 34.);
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            let output = render(&mut doc, &mut history, vec![]);
            assert!(!output
                .shapes
                .iter()
                .any(|s| polished_position(&s.shape, "Add NO contact").is_some()));
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }
    #[test]
    fn double_click_routes_each_canvas_element_without_modifying_document() {
        for editable in [true, false] {
            for (label, offset, expected) in [
                ("SecondContact", 30., "Branch 2 · Contact 1"),
                ("Lamp", 30., "Coil variable"),
                ("CTU", 20., "CV"),
                ("TON", 9., "ET"),
                (">=", 22., "Comparison IN1"),
            ] {
                let ctx = egui::Context::default();
                let editor = egui::Id::unique("canvas-variable-route");
                let mut doc = Document::default();
                doc.rungs[0]
                    .branches
                    .push(vec![contact("SecondContact")].into());
                doc.rungs[0].counter = Some(Counter {
                    kind: CounterKind::Ctu,
                    preset: 3,
                    control: String::new(),
                    value: String::new(),
                    down: String::new(),
                    load: String::new(),
                    lower_output: false,
                });
                doc.rungs[0].timer = Some(Timer {
                    kind: TimerKind::Ton,
                    preset_ms: 1000,
                    elapsed: String::new(),
                });
                doc.rungs[0].comparison = Some(Comparison {
                    operator: CompareOp::Ge,
                    left: "1".into(),
                    right: "0".into(),
                });
                doc.upgrade_schema();
                let original = doc.clone();
                let mut history = History::default();
                let mut now = 0.;
                let mut render = |doc: &mut Document, history: &mut History, events| {
                    now += 0.04;
                    procerion_ui::preview::run(&ctx, 
                        egui::RawInput {
                            time: Some(now),
                            screen_rect: Some(egui::Rect::from_min_size(
                                Pos2::ZERO,
                                Vec2::new(1600., 1200.),
                            )),
                            events,
                            ..Default::default()
                        },
                        |ctx| {
                            egui::CentralPanel::default().show(ctx, |ui| {
                                doc.show_with_id(
                                    ui,
                                    editable,
                                    "VAR Enable,Lamp,SecondContact:BOOL; END_VAR",
                                    "Demo",
                                    history,
                                    editor,
                                )
                            });
                        },
                    )
                };
                let _ = render(&mut doc, &mut history, vec![]);
                let output = render(&mut doc, &mut history, vec![]);
                let pos = output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
                    + Vec2::new(0., offset);
                for click in 0..2 {
                    for pressed in [true, false] {
                        let _ = render(
                            &mut doc,
                            &mut history,
                            vec![
                                egui::Event::PointerMoved(pos),
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: Default::default(),
                                },
                            ],
                        );
                    }
                    if click == 0 {
                        assert!(ctx
                            .data_mut(|data| data
                                .get_temp::<usize>(editor.with("ladder-network-variables")))
                            .is_none());
                    }
                }
                assert_eq!(
                    ctx.data_mut(
                        |data| data.get_temp::<usize>(editor.with("ladder-network-variables"))
                    ),
                    Some(0),
                    "{label}"
                );
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<String>(
                        editor.with("ladder-network-variables").with("focus-field")
                    ))
                    .as_deref(),
                    Some(expected),
                    "{label}"
                );
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }
    #[test]
    fn visible_branch_button_adds_only_to_target_network_and_undoes_once() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("inline-branch-test");
            let mut doc = Document::default();
            doc.rungs.push(Rung::default());
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1400., 1000.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp : BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "+ Branch"))
                .unwrap();
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            if editable {
                assert_eq!(doc.rungs[0].branches.len(), 2);
                assert_eq!(doc.rungs[1], original.rungs[1]);
                assert!(doc.rungs[0].branches[1][0].variable.is_empty());
                assert_eq!(
                    ctx.data_mut(
                        |data| data.get_temp::<LadderSelection>(id.with("ladder-selection"))
                    ),
                    Some((0, 1, Some(0)))
                );
                assert!(history.undo(&mut doc));
                assert!(!history.can_undo(&doc));
            }
            assert_eq!(doc, original);
        }
    }
    #[test]
    fn network_variables_button_requests_its_context_without_editing_diagram() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("inline-variables-test");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1400., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            true,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            "Demo",
                            history,
                            id,
                        )
                    });
                },
            )
        };
        let _ = render(&mut doc, &mut history, vec![]);
        let _ = render(&mut doc, &mut history, vec![]);
        let pos = crate::icons::tool_position(
            &ctx,
            crate::i18n::tr("Choose or declare the variables used in this network"),
        )
        .unwrap();
        for pressed in [true, false] {
            let _ = render(
                &mut doc,
                &mut history,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<usize>(id.with("ladder-network-variables"))),
            Some(0)
        );
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn palette_commands_respect_readonly_and_undo_as_one_canvas_edit() {
        for editable in [true, false] {
            for action in [
                PaletteAction::Contact(true),
                PaletteAction::Coil(Coil::Set),
                PaletteAction::Timer(TimerKind::Ton),
                PaletteAction::Counter(CounterKind::Ctu),
                PaletteAction::Comparison,
                PaletteAction::Network,
            ] {
                let ctx = egui::Context::default();
                let id = egui::Id::unique("palette-history");
                let mut doc = Document::default();
                let original = doc.clone();
                let mut history = History::default();
                ctx.data_mut(|data| data.insert_temp(id.with("ladder-palette-action"), action));
                let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            editable,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            "Demo",
                            &mut history,
                            id,
                        )
                    });
                });
                if editable {
                    assert_ne!(doc, original);
                    assert!(history.undo(&mut doc));
                    assert_eq!(doc, original);
                    assert!(!history.can_undo(&doc));
                } else {
                    assert_eq!(doc, original);
                    assert!(!history.can_undo(&doc));
                }
            }
        }
    }
    #[test]
    fn palette_type_changes_keep_existing_timer_and_counter_bindings() {
        let (mut doc, _) = comparison_pipeline_fixture();
        let timer = doc.rungs[0].timer.clone().unwrap();
        let counter = doc.rungs[0].counter.clone().unwrap();
        doc.apply_palette(PaletteAction::Timer(TimerKind::Tp), (0, 0, None), false)
            .unwrap();
        doc.apply_palette(
            PaletteAction::Counter(CounterKind::Ctud),
            (0, 0, None),
            false,
        )
        .unwrap();
        assert_eq!(doc.rungs[0].timer.as_ref().unwrap().elapsed, timer.elapsed);
        assert_eq!(
            doc.rungs[0].timer.as_ref().unwrap().preset_ms,
            timer.preset_ms
        );
        assert_eq!(
            doc.rungs[0].counter.as_ref().unwrap().control,
            counter.control
        );
        assert_eq!(doc.rungs[0].counter.as_ref().unwrap().value, counter.value);
        assert_eq!(
            doc.rungs[0].counter.as_ref().unwrap().preset,
            counter.preset
        );
    }
    fn polished_position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
        match shape {
            egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() / 2.)
            }
            egui::epaint::Shape::Vec(shapes) => {
                shapes.iter().find_map(|s| polished_position(s, label))
            }
            _ => None,
        }
    }
    #[test]
    fn full_width_footer_adds_network_and_undo_restores_document() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("footer-test");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1300., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            true,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            "Demo",
                            history,
                            id,
                        )
                    });
                },
            )
        };
        let _ = render(&mut doc, &mut history, vec![]);
        let output = render(&mut doc, &mut history, vec![]);
        let pos = output
            .shapes
            .iter()
            .find_map(|s| polished_position(&s.shape, "+  Add network"))
            .unwrap();
        for pressed in [true, false] {
            let _ = render(
                &mut doc,
                &mut history,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(doc.rungs.len(), 2);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
    }
    #[test]
    fn generated_st_appears_only_when_dialog_is_requested() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("st-modal-test");
        let mut doc = Document::default();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1300., 900.),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            false,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            "Demo",
                            history,
                            id,
                        )
                    });
                },
            )
        };
        let _ = render(&mut doc, &mut history);
        let output = render(&mut doc, &mut history);
        assert!(!output.shapes.iter().any(|s| polished_position(
            &s.shape,
            "Generated Structured Text · Demo"
        )
        .is_some()));
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-st-dialog"), true));
        let _ = render(&mut doc, &mut history);
        let output = render(&mut doc, &mut history);
        assert!(output.shapes.iter().any(|s| polished_position(
            &s.shape,
            "Generated Structured Text · Demo"
        )
        .is_some()));
        assert_eq!(doc, Document::default());
    }
    #[test]
    fn comparison_counter_timer_pipeline_generates_in_order_and_roundtrips() {
        let (doc, declarations) = comparison_pipeline_fixture();
        let source = doc.compile("CompareChain", &declarations).unwrap();
        assert!(source.contains("Measured >= Limit"));
        let counter = source.find("(CU :=").unwrap();
        let timer = source.find("(IN :=").unwrap();
        let coil = source.find("Lamp :=").unwrap();
        assert!(counter < timer && timer < coil);
        assert!(source.contains("CountValue :="));
        assert!(source.contains("Elapsed :="));
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
    }
    #[test]
    #[ignore = "requires cached STruC++ and PROCERION_TEST_ROOT/PROCERION_LADDER_OUTPUT; no runtime traffic"]
    fn cached_compiler_generates_comparison_pipeline() {
        let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
        let output = std::path::PathBuf::from(std::env::var("PROCERION_LADDER_OUTPUT").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        let (doc, declarations) = comparison_pipeline_fixture();
        let input = output.join("compare-chain.st");
        std::fs::write(&input, doc.compile("CompareChain", &declarations).unwrap()).unwrap();
        let result = std::process::Command::new("node")
            .arg(root.join("scripts/compile-openplc.mjs"))
            .arg(root.join(".studio/toolchains/strucpp-0.7.0/node_modules/strucpp"))
            .arg(input)
            .arg(output.join("cpp"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(output.join("cpp/pou_COMPARECHAIN.cpp").exists());
    }

    #[test]
    fn comparison_errors_and_rebind_hits_identify_the_exact_operand() {
        let (mut doc, declarations) = comparison_fixture();
        doc.rungs[0].comparison.as_mut().unwrap().right = "Gate".into();
        let report = doc.binding_report(&declarations);
        assert_eq!(report.targets[0], Some(BindingTarget::ComparisonRight));
        assert!(report.networks[0]
            .as_ref()
            .unwrap()
            .contains("Comparison IN2"));
        doc.rungs[0].comparison.as_mut().unwrap().left = String::new();
        assert_eq!(
            doc.binding_report(&declarations).targets[0],
            Some(BindingTarget::ComparisonLeft)
        );
        let (doc, declarations) = comparison_fixture();
        let (_, hits) = doc
            .preview_rebind("Limit", "Other", &declarations, true)
            .unwrap();
        assert_eq!(hits.len(), 6);
        assert!(hits
            .iter()
            .all(|hit| hit.target == BindingTarget::ComparisonRight));
        assert_eq!(BindingTarget::ComparisonRight.selection(2), (2, 0, None));
        assert_eq!(
            BindingTarget::ComparisonLeft.part(),
            InspectorPart::Comparison
        );
    }
    #[test]
    fn comparison_error_focus_edits_only_in2_and_does_not_bypass_read_only() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("comparison-input-focus-test");
            let mut doc = Document::default();
            doc.rungs[0].comparison = Some(Comparison {
                operator: CompareOp::Ge,
                left: "Measured".into(),
                right: String::new(),
            });
            doc.upgrade_schema();
            let original = doc.clone();
            let mut history = History::default();
            ctx.data_mut(|data| {
                data.insert_temp(id.with("ladder-part"), InspectorPart::Comparison)
            });
            BindingTarget::ComparisonRight.request_focus(&ctx, id, 0);
            let render = |doc: &mut Document, history: &mut History, input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_properties(
                            ui,
                            editable,
                            "VAR Enable,Lamp : BOOL; Measured : INT; END_VAR",
                            history,
                            id,
                        );
                    });
                })
            };
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 800.))),
                    ..Default::default()
                },
            );
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![egui::Event::Text("12".into())],
                    ..Default::default()
                },
            );
            assert_eq!(doc.rungs[0].comparison.as_ref().unwrap().left, "Measured");
            if editable {
                assert_eq!(doc.rungs[0].comparison.as_ref().unwrap().right, "12");
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn comparisons_roundtrip_generate_all_operators_and_guard_schema() {
        let (doc, declarations) = comparison_fixture();
        let source = doc.compile("Compare", &declarations).unwrap();
        for operator in ["=", "<>", "<", "<=", ">", ">="] {
            assert!(source.contains(&format!("Measured {operator} Limit")));
        }
        assert!(source.contains("-32768 <= 32767"));
        let encoded = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&encoded).unwrap(), doc);
        let mut legacy = doc.clone();
        legacy.schema_version = 7;
        assert!(legacy.validate().is_err());
        legacy.upgrade_schema();
        assert_eq!(legacy.schema_version, 8);
        let mut pasted = Document::default();
        let clipboard = doc.copy_network(0).unwrap();
        pasted.paste_network(Some(0), &clipboard).unwrap();
        assert_eq!(pasted.schema_version, 8);
        let mut unknown = doc.clone();
        unknown.schema_version = MAX_SCHEMA + 1;
        assert!(unknown.validate().is_err());
    }
    #[test]
    fn comparison_operands_are_typed_bounded_and_not_arbitrary_st_expressions() {
        let (mut doc, declarations) = comparison_fixture();
        let variables = crate::bindings::variables(&declarations).unwrap();
        for value in ["-32768", "32767", "+12", " 0 ", "measured", "INT#-32768", "INT#32767", "int#+15", " Int#-0 "] {
            assert!(int_operand(&variables, value).is_ok(), "{value}");
        }
        for value in [
            "-32769",
            "32768",
            "1.5",
            "16#FF",
            "Measured + 1",
            "Gate",
            "TRUE",
            "",
            "1); Lamp := TRUE; (*",
            "INT#32768", "INT#-32769", "INT#", "INT# 1", "INT#1.5", "INT#16#7FFF", "INT#1_000", "INT#Gate", "DINT#1", "UINT#1", "INT#1; Lamp := TRUE;",
        ] {
            assert!(int_operand(&variables, value).is_err(), "{value}");
        }
        for (literal,expected) in [("INT#-32768","-32768"),("int#+32767","32767"),("INT#-0","0")] {
            assert_eq!(int_operand(&variables,literal).unwrap(),expected);
            doc.rungs[0].comparison.as_mut().unwrap().left=literal.into();
            assert!(doc.compile("Compare",&declarations).unwrap().contains(&format!("{expected} = Limit")));
            assert_eq!(toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),doc);
        }
        doc.rungs[0].comparison.as_mut().unwrap().left = "Gate".into();
        let report = doc.binding_report(&declarations);
        assert_eq!(report.targets[0], Some(BindingTarget::ComparisonLeft));
        assert!(report.networks[0]
            .as_ref()
            .unwrap()
            .contains("Comparison IN1"));
        assert_eq!(
            doc.search("comparison measured")[0].part,
            InspectorPart::Comparison
        );
        let (_, hits) = doc
            .preview_rebind("Measured", "Other", &declarations, true)
            .unwrap();
        assert_eq!(hits.len(), 5);
        assert!(hits.iter().all(|hit| matches!(
            hit.target,
            BindingTarget::ComparisonLeft | BindingTarget::ComparisonRight
        )));
        assert_eq!(
            doc.rungs[6].variable_bindings(InspectorPart::Comparison, 0, None),
            Vec::<String>::new()
        );
        assert!(doc
            .preview_rebind("Measured", "Gate", &declarations, true)
            .is_err());
    }
    #[test]
    #[ignore = "requires cached STruC++ and PROCERION_TEST_ROOT/PROCERION_LADDER_OUTPUT; no runtime traffic"]
    fn cached_compiler_generates_comparison_program() {
        let root = std::path::PathBuf::from(std::env::var("PROCERION_TEST_ROOT").unwrap());
        let output = std::path::PathBuf::from(std::env::var("PROCERION_LADDER_OUTPUT").unwrap());
        std::fs::create_dir_all(&output).unwrap();
        let (doc, declarations) = comparison_fixture();
        let input = output.join("compare.st");
        std::fs::write(&input, doc.compile("Compare", &declarations).unwrap()).unwrap();
        let result = std::process::Command::new("node")
            .arg(root.join("scripts/compile-openplc.mjs"))
            .arg(root.join(".studio/toolchains/strucpp-0.7.0/node_modules/strucpp"))
            .arg(input)
            .arg(output.join("cpp"))
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(output.join("cpp/pou_COMPARE.cpp").exists());
    }
    #[test]
    fn comparison_properties_enable_block_and_type_check_without_changing_declarations() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("compare-properties-test");
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-part"), InspectorPart::Comparison));
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_properties(
                        ui,
                        true,
                        "VAR Enable,Lamp : BOOL; Measured,Limit : INT; END_VAR",
                        history,
                        id,
                    );
                });
            })
        };
        let output = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 800.))),
                ..Default::default()
            },
        );
        fn position(shape: &egui::epaint::Shape) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text)
                    if text.galley.text() == "INT comparison before counter/timer/coil" =>
                {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(position),
                _ => None,
            }
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape))
            .expect("comparison checkbox");
        for pressed in [true, false] {
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        assert!(doc.rungs[0].comparison.is_some());
        assert_eq!(doc.schema_version, 8);
        assert!(doc
            .compile("Demo", "VAR Enable,Lamp : BOOL; END_VAR")
            .is_err());
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
    }

    #[test]
    fn rebind_preview_link_reveals_exact_contact_without_applying_changes() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("rebind-preview-link-test");
        let mut doc = Document::default();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            branches: vec![vec![contact("Enable"), contact("Needle")].into()],
            ..Default::default()
        });
        let original = doc.clone();
        let mut history = History::default();
        let mut folds = NetworkFolds::default();
        folds.reconcile(&doc.rungs);
        folds.set_all(true);
        ctx.data_mut(|data| {
            data.insert_temp(id.with("ladder-network-folds"), folds);
            data.insert_temp(
                id.with("ladder-rebind"),
                RebindState {
                    open: true,
                    source: "Needle".into(),
                    destination: "Permit".into(),
                    include_disabled: true,
                },
            );
        });
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        false,
                        "VAR Enable,Lamp,Needle,Permit : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    );
                });
            })
        };
        let _ = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1400., 900.),
                )),
                ..Default::default()
            },
        );
        let output = render(&mut doc, &mut history, Default::default());
        fn position(shape: &egui::epaint::Shape) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text)
                    if text.galley.text() == "Network 2 - Branch 1, contact 2" =>
                {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(position),
                _ => None,
            }
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape))
            .expect("preview link");
        for pressed in [true, false] {
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((1, 0, Some(1)))
        );
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<InspectorPart>(id.with("ladder-part"))),
            Some(InspectorPart::Contact)
        );
        let folds = ctx
            .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
            .unwrap();
        assert!(folds.collapsed.contains(&0));
        assert!(!folds.collapsed.contains(&1));
        assert!(
            ctx.data_mut(|data| data.get_temp::<RebindState>(id.with("ladder-rebind")))
                .unwrap()
                .open
        );
        assert!(ctx
            .data_mut(|data| data.get_temp::<bool>(id.with("ladder-open-properties")))
            .unwrap_or(false));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }

    #[test]
    fn rebind_preview_is_exact_typed_atomic_and_covers_stateful_fields() {
        let mut doc = Document::default();
        let rung = &mut doc.rungs[0];
        rung.name = "Motor".into();
        rung.comment = "Motor remains in comments".into();
        rung.output = "Motor".into();
        rung.branches = vec![vec![contact("motor"), contact("MotorReady")].into()];
        rung.counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: "Motor".into(),
            value: "Count".into(),
            down: "Motor".into(),
            load: "Motor".into(),
            lower_output: false,
        });
        rung.timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        let mut disabled = rung.clone();
        disabled.enabled = false;
        doc.rungs.push(disabled);
        let original = doc.clone();
        let declarations="VAR Motor,MotorReady,Replacement : BOOL; Count,Count2 : INT; Elapsed,Elapsed2 : TIME; END_VAR";
        let (candidate, hits) = doc
            .preview_rebind("MOTOR", "replacement", declarations, false)
            .unwrap();
        assert_eq!(hits.len(), 5);
        assert_eq!(hits[0].target, BindingTarget::Coil);
        assert_eq!(
            hits[1].target,
            BindingTarget::Contact {
                branch: 0,
                index: 0
            }
        );
        assert!(hits[2..]
            .iter()
            .all(|hit| hit.target == BindingTarget::Counter));
        assert_eq!(candidate.rungs[0].output, "Replacement");
        assert_eq!(candidate.rungs[0].branches[0][0].variable, "Replacement");
        assert_eq!(candidate.rungs[0].branches[0][1].variable, "MotorReady");
        assert_eq!(candidate.rungs[0].name, "Motor");
        assert_eq!(candidate.rungs[0].comment, "Motor remains in comments");
        assert_eq!(candidate.rungs[1], doc.rungs[1]);
        assert_eq!(doc, original);
        assert_eq!(
            doc.preview_rebind("Motor", "Replacement", declarations, true)
                .unwrap()
                .1
                .len(),
            10
        );
        let (candidate, hits) = doc
            .preview_rebind("Count", "Count2", declarations, true)
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(candidate.rungs[0].counter.as_ref().unwrap().value, "Count2");
        let (candidate, hits) = doc
            .preview_rebind("Elapsed", "Elapsed2", declarations, true)
            .unwrap();
        assert_eq!(hits.len(), 2);
        assert_eq!(
            candidate.rungs[0].timer.as_ref().unwrap().elapsed,
            "Elapsed2"
        );
        for (source, destination) in [
            ("Motor", "Count2"),
            ("Count", "Replacement"),
            ("Elapsed", "Count2"),
            ("Motor", "Missing"),
            ("Motor", "motor"),
            ("TRUE", "Replacement"),
        ] {
            assert!(doc
                .preview_rebind(source, destination, declarations, true)
                .is_err());
            assert_eq!(doc, original);
        }
        assert!(doc
            .preview_rebind("Missing", "Replacement", declarations, true)
            .unwrap()
            .1
            .is_empty());
        doc.rungs[0].counter.as_mut().unwrap().value = "Motor".into();
        assert!(doc
            .preview_rebind("Motor", "Replacement", declarations, true)
            .is_err());
        assert_eq!(doc.rungs[0].output, "Motor");
    }

    #[test]
    fn rebind_apply_updates_real_diagram_in_one_undo_step_and_honors_read_only() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let id = egui::Id::unique("rebind-apply-test");
            let mut doc = Document::default();
            let original = doc.clone();
            let mut history = History::default();
            ctx.data_mut(|data| {
                data.insert_temp(
                    id.with("ladder-rebind"),
                    RebindState {
                        open: true,
                        source: "Enable".into(),
                        destination: "Permit".into(),
                        include_disabled: true,
                    },
                )
            });
            let render = |doc: &mut Document, history: &mut History, input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            editable,
                            "VAR Enable,Lamp,Permit : BOOL; END_VAR",
                            "Demo",
                            history,
                            id,
                        );
                    });
                })
            };
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1400., 900.),
                    )),
                    ..Default::default()
                },
            );
            let output = render(&mut doc, &mut history, Default::default());
            fn position(shape: &egui::epaint::Shape) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text)
                        if text.galley.text() == "Apply binding changes" =>
                    {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(position),
                    _ => None,
                }
            }
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape))
                .expect("apply button");
            assert_eq!(doc, original);
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                        ..Default::default()
                    },
                );
            }
            if editable {
                assert_eq!(doc.rungs[0].branches[0][0].variable, "Permit");
                assert!(
                    !ctx.data_mut(|data| data.get_temp::<RebindState>(id.with("ladder-rebind")))
                        .unwrap()
                        .open
                );
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
                assert!(history.redo(&mut doc));
                assert_eq!(doc.rungs[0].branches[0][0].variable, "Permit");
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn picker_navigation_clamps_and_resets_when_query_or_declarations_change() {
        let mut state = PickerNavigation::default();
        let matches = vec!["Alpha".into(), "Beta".into(), "Gamma".into()];
        state.sync("", &matches);
        state.step(-1);
        assert_eq!(state.selected, 0);
        for _ in 0..10 {
            state.step(1);
        }
        assert_eq!(state.selected, 2);
        state.sync("", &matches);
        assert_eq!(state.selected, 2);
        state.sync("beta", &["Beta".into()]);
        assert_eq!(state.selected, 0);
        state.sync("", &matches);
        state.step(1);
        state.sync("", &["Changed".into()]);
        assert_eq!(state.selected, 0);
        state.sync("", &[]);
        state.step(1);
        assert_eq!(state.selected, 0);
    }

    #[test]
    fn typed_binding_picker_keyboard_chooses_filters_and_cancels() {
        for (mode, datatype) in [
            (BindingMode::RequiredBool, "BOOL"),
            (BindingMode::OptionalInt, "INT"),
            (BindingMode::OptionalTime, "TIME"),
        ] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let declarations = format!("VAR Alpha,Beta : {datatype}; Wrong : STRING; END_VAR");
            let mut variable = "Original".to_owned();
            let render = |variable: &mut String, input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        binding_field(ui, "Binding", variable, &declarations, mode);
                    });
                })
            };
            fn position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    egui::epaint::Shape::Vec(shapes) => {
                        shapes.iter().find_map(|s| position(s, label))
                    }
                    _ => None,
                }
            }
            let output = render(
                &mut variable,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(700., 600.))),
                    ..Default::default()
                },
            );
            let label = format!("{datatype} variables");
            let pos = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape, &label))
                .unwrap();
            let click = |variable: &mut String| {
                for pressed in [true, false] {
                    let _ = render(
                        variable,
                        egui::RawInput {
                            events: vec![
                                egui::Event::PointerMoved(pos),
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed,
                                    modifiers: Default::default(),
                                },
                            ],
                            ..Default::default()
                        },
                    );
                }
                let _ = render(variable, Default::default());
            };
            let key = |variable: &mut String, key| {
                for pressed in [true, false] {
                    let _ = render(
                        variable,
                        egui::RawInput {
                            events: vec![egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed,
                                repeat: false,
                                modifiers: Default::default(),
                            }],
                            ..Default::default()
                        },
                    );
                }
            };
            click(&mut variable);
            key(&mut variable, egui::Key::ArrowDown);
            assert_eq!(variable, "Original");
            key(&mut variable, egui::Key::Enter);
            assert_eq!(variable, "Beta", "{datatype}");
            click(&mut variable);
            let _ = render(
                &mut variable,
                egui::RawInput {
                    events: vec![egui::Event::Text("Alpha".into())],
                    ..Default::default()
                },
            );
            key(&mut variable, egui::Key::Escape);
            assert_eq!(variable, "Beta");
            click(&mut variable);
            key(&mut variable, egui::Key::Enter);
            assert_eq!(variable, "Alpha", "filtered {datatype}");
        }
    }

    #[test]
    fn inserting_networks_keeps_order_and_starts_with_unbound_variables() {
        let mut doc = Document {
            schema_version: 1,
            rungs: vec![],
        };
        assert_eq!(doc.insert_network(0), Some(0));
        assert_eq!(doc.schema_version, 1);
        assert!(doc.rungs[0].output.is_empty());
        assert!(doc.rungs[0].branches[0][0].variable.is_empty());
        doc.rungs[0].name = "Original".into();
        assert_eq!(doc.insert_network(0), Some(0));
        assert_eq!(doc.rungs[1].name, "Original");
        assert_eq!(doc.insert_network(2), Some(2));
        assert_eq!(doc.rungs[1].name, "Original");
        assert!(doc.validate().is_ok());
        assert!(doc
            .compile("Test", "VAR Enable,Lamp : BOOL; END_VAR")
            .is_err());
        let source = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&source).unwrap(), doc);
        let before = doc.clone();
        assert_eq!(doc.insert_network(99), None);
        assert_eq!(doc, before);
        doc.rungs.resize(128, Rung::default());
        let before = doc.clone();
        assert_eq!(doc.insert_network(1), None);
        assert_eq!(doc, before);
    }

    #[test]
    fn the_ribbon_adds_a_network_before_the_selected_opens_properties_and_undoes_once() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("insert-menu-test");
        let mut doc = Document::default();
        doc.rungs[0].name = "Original".into();
        let original = doc.clone();
        let mut history = History::default();
        let mut folds = NetworkFolds::default();
        folds.reconcile(&doc.rungs);
        folds.set_all(true);
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        true,
                        "VAR Enable,Lamp : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    );
                });
            })
        };
        let _ = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1500., 900.),
                )),
                ..Default::default()
            },
        );
        crate::diagram_tools::ask(&ctx, id, Tool::NetworkBefore);
        for _ in 0..3 {
            let _ = render(&mut doc, &mut history, Default::default());
        }
        assert_eq!(doc.rungs.len(), 2);
        assert!(doc.rungs[0].output.is_empty());
        assert_eq!(doc.rungs[1], original.rungs[0]);
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((0, 0, None))
        );
        assert!(ctx
            .data_mut(|data| data.get_temp::<bool>(id.with("ladder-open-properties")))
            .unwrap_or(false));
        let folds = ctx
            .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
            .unwrap();
        assert!(!folds.collapsed.contains(&0));
        assert!(folds.collapsed.contains(&1));
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
        assert!(history.redo(&mut doc));
        assert_eq!(doc.rungs.len(), 2);
    }

    #[test]
    fn network_drop_inserts_without_swapping_and_rejects_stale_or_foreign_drags() {
        let scope = egui::Id::unique("drop-test");
        let mut doc = Document {
            rungs: (0..4)
                .map(|i| Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                    name: format!("N{i}"),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        let original = doc.clone();
        let drag = NetworkDrag {
            scope,
            source: 0,
            snapshot: doc.clone(),
        };
        assert_eq!(doc.drop_network(&drag, scope, 3, false), Some(3));
        assert_eq!(
            doc.rungs
                .iter()
                .map(|r| r.name.as_str())
                .collect::<Vec<_>>(),
            vec!["N1", "N2", "N3", "N0"]
        );
        let moved = doc.clone();
        assert_eq!(doc.drop_network(&drag, scope, 1, true), None);
        assert_eq!(doc, moved);
        let drag = NetworkDrag {
            scope,
            source: 3,
            snapshot: doc.clone(),
        };
        assert_eq!(
            doc.drop_network(&drag, egui::Id::unique("other"), 0, true),
            None
        );
        assert_eq!(doc.drop_network(&drag, scope, 99, true), None);
        assert_eq!(doc.drop_network(&drag, scope, 0, true), Some(0));
        assert_eq!(doc, original);
        let drag = NetworkDrag {
            scope,
            source: 1,
            snapshot: doc.clone(),
        };
        assert_eq!(doc.drop_network(&drag, scope, 1, true), None);
        assert_eq!(doc.drop_network(&drag, scope, 0, false), None);
        assert_eq!(doc, original);
        let mut history = History::default();
        assert_eq!(doc.drop_network(&drag, scope, 3, false), Some(3));
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.rungs[3].name, "N1");
    }

    #[test]
    fn drag_feedback_distinguishes_copy_capacity_noop_and_destination() {
        let source = (0, 0, Some(2));
        assert_eq!(
            contact_drop_feedback(source, (0, 0), 2, 32, false),
            ContactDropFeedback::Unchanged
        );
        assert_eq!(
            contact_drop_feedback(source, (0, 0), 3, 32, false),
            ContactDropFeedback::Unchanged
        );
        assert_eq!(
            contact_drop_feedback(source, (0, 0), 1, 32, false),
            ContactDropFeedback::Ready {
                network: 0,
                branch: 0,
                slot: 1
            }
        );
        assert_eq!(
            contact_drop_feedback(source, (0, 0), 2, 32, true),
            ContactDropFeedback::Full
        );
        assert_eq!(
            contact_drop_feedback(source, (0, 1), 0, 32, false),
            ContactDropFeedback::Full
        );
        assert_eq!(
            contact_drop_feedback(source, (1, 0), 0, 0, true).text(),
            "Network 2 · B1 · Position 1"
        );
        assert_eq!(
            contact_drop_feedback(source, (0, 0), 2, 31, true),
            ContactDropFeedback::Ready {
                network: 0,
                branch: 0,
                slot: 2
            }
        );
    }

    #[test]
    fn contact_hover_expansion_requires_continuous_hover_and_resets() {
        let mut state = ContactHoverExpand::default();
        assert_eq!(state.update(Some(2), 1.), None);
        assert_eq!(state.update(Some(2), 1.5), None);
        assert_eq!(state.update(Some(3), 1.6), None);
        assert_eq!(state.update(Some(3), 2.), None);
        assert_eq!(state.update(None, 2.1), None);
        assert_eq!(state.update(Some(3), 3.), None);
        assert_eq!(state.update(Some(3), 3.7), Some(3));
        assert!(state.target.is_none());
        assert_eq!(state.update(Some(1), 4.), None);
        assert_eq!(state.update(Some(1), 3.), None);
        assert_eq!(state.update(Some(1), 3.7), Some(1));
        assert_eq!(state.update(Some(1), f64::NAN), None);
    }

    #[test]
    fn hovering_contact_over_closed_network_opens_only_editable_matching_editor() {
        for (editable, foreign) in [(true, false), (false, false), (true, true)] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("hover-expand-test");
            let mut doc = Document::default();
            let original = doc.clone();
            let mut history = History::default();
            let mut folds = NetworkFolds::default();
            folds.reconcile(&doc.rungs);
            folds.set_all(true);
            ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
            let render = |doc: &mut Document, history: &mut History, time, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        time: Some(time),
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp : BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, 0., vec![]);
            let output = render(&mut doc, &mut history, 0.1, vec![]);
            let target = output
                .shapes
                .iter()
                .find_map(|s| polished_position(&s.shape, "Network 1"))
                .unwrap();
            let _ = render(
                &mut doc,
                &mut history,
                0.2,
                vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Default::default(),
                    },
                ],
            );
            egui::DragAndDrop::set_payload(
                &ctx,
                ContactDrag {
                    scope: if foreign { egui::Id::unique("other") } else { id },
                    source: (0, 0, Some(0)),
                    snapshot: doc.clone(),
                },
            );
            let _ = render(&mut doc, &mut history, 0.3, vec![]);
            let _ = render(&mut doc, &mut history, 0.8, vec![]);
            assert!(ctx
                .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
                .unwrap()
                .collapsed
                .contains(&0));
            let _ = render(&mut doc, &mut history, 1.1, vec![]);
            let folded = ctx
                .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
                .unwrap()
                .collapsed
                .contains(&0);
            assert_eq!(folded, !editable || foreign);
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }

    #[test]
    fn contact_drag_autoscroll_is_bounded_and_only_near_canvas_edges() {
        let viewport = egui::Rect::from_min_max(Pos2::new(100., 100.), Pos2::new(900., 700.));
        assert_eq!(
            contact_drag_scroll(viewport, viewport.center(), 0.02),
            Vec2::ZERO
        );
        assert_eq!(
            contact_drag_scroll(viewport, Pos2::new(99., 300.), 0.02),
            Vec2::ZERO
        );
        let top = contact_drag_scroll(viewport, Pos2::new(500., 101.), 0.02);
        let bottom = contact_drag_scroll(viewport, Pos2::new(500., 699.), 0.02);
        assert!(top.y > 0. && bottom.y < 0.);
        assert_eq!(top.x, 0.);
        assert_eq!(top.y, -bottom.y);
        let corner = contact_drag_scroll(viewport, viewport.min, 1.);
        assert_eq!(corner, Vec2::splat(21.));
        assert_eq!(contact_drag_scroll(viewport, viewport.min, -1.), Vec2::ZERO);
        assert_eq!(
            contact_drag_scroll(viewport, viewport.min, f32::NAN),
            Vec2::ZERO
        );
        assert!(
            contact_drag_scroll(viewport, Pos2::new(110., 110.), 0.02).length()
                < contact_drag_scroll(viewport, Pos2::new(101., 101.), 0.02).length()
        );
    }

    #[test]
    fn drag_scroll_moves_viewport_without_changing_document_or_history() {
        let ctx = egui::Context::default();
        let document = Document::default();
        let original = document.clone();
        let history = History::default();
        let mut pointer = None;
        let mut offset = Vec2::ZERO;
        let mut viewport = egui::Rect::NOTHING;
        for frame in 0..8 {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(500., 400.))),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let output = egui::ScrollArea::both().show(ui, |ui| {
                            viewport = ui.clip_rect();
                            if let Some(pointer) = pointer {
                                ui.scroll_with_delta_animation(
                                    contact_drag_scroll(viewport, pointer, 0.02),
                                    egui::style::ScrollAnimation::none(),
                                );
                            }
                            ui.allocate_space(Vec2::new(1500., 2000.));
                        });
                        offset = output.state.clamped_offset();
                    });
                },
            );
            if frame == 1 {
                pointer = Some(viewport.max - Vec2::splat(2.));
            }
        }
        assert!(offset.x > 0. && offset.y > 0., "{offset:?}");
        assert_eq!(document, original);
        assert!(!history.can_undo(&document));
    }

    #[test]
    fn drag_copy_preserves_source_type_and_binding_and_enforces_capacity() {
        let scope = egui::Id::unique("copy");
        let mut doc = Document::default();
        doc.rungs[0].branches[0][0].edge = Edge::Falling;
        doc.rungs[0].branches[0][0].normally_closed = true;
        let original = doc.clone();
        let drag = ContactDrag {
            scope,
            source: (0, 0, Some(0)),
            snapshot: doc.clone(),
        };
        assert_eq!(
            doc.copy_drag_contact(&drag, egui::Id::unique("other"), (0, 0), 1),
            None
        );
        assert_eq!(doc.copy_drag_contact(&drag, scope, (0, 0), 99), None);
        assert_eq!(doc, original);
        assert_eq!(
            doc.copy_drag_contact(&drag, scope, (0, 0), 0),
            Some((0, 0, Some(0)))
        );
        assert_eq!(
            doc.rungs[0].branches[0][0],
            original.rungs[0].branches[0][0]
        );
        assert_eq!(
            doc.rungs[0].branches[0][1],
            original.rungs[0].branches[0][0]
        );
        assert_eq!(doc.copy_drag_contact(&drag, scope, (0, 0), 0), None);
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        doc.rungs[0].branches[0] = vec![original.rungs[0].branches[0][0].clone(); 32].into();
        let full = doc.clone();
        let drag = ContactDrag {
            scope,
            source: (0, 0, Some(0)),
            snapshot: doc.clone(),
        };
        assert_eq!(doc.copy_drag_contact(&drag, scope, (0, 0), 32), None);
        assert_eq!(doc, full);
        assert_eq!(
            doc.drop_contact(&drag, scope, (0, 0), 32),
            Some((0, 0, Some(31)))
        );
    }

    #[test]
    fn contact_drag_reorders_transfers_and_rejects_stale_or_foreign_drops() {
        let scope = egui::Id::unique("contacts");
        let mut doc = Document::default();
        doc.rungs[0].branches[0] = vec![
            Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "First".into(),
                normally_closed: true,
                edge: Edge::Falling,
            },
            Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Second".into(),
                normally_closed: false,
                edge: Edge::Level,
            },
        ]
        .into();
        doc.rungs[0].branches.push(Vec::new().into());
        let original = doc.clone();
        let drag = ContactDrag {
            scope,
            source: (0, 0, Some(0)),
            snapshot: doc.clone(),
        };
        assert_eq!(doc.drop_contact(&drag, scope, (0, 0), 1), None);
        assert_eq!(
            doc.drop_contact(&drag, egui::Id::unique("foreign"), (0, 1), 0),
            None
        );
        assert_eq!(doc.drop_contact(&drag, scope, (0, 1), 1), None);
        assert_eq!(
            doc.drop_contact(&drag, scope, (0, 0), 2),
            Some((0, 0, Some(1)))
        );
        assert_eq!(
            doc.rungs[0].branches[0][1],
            original.rungs[0].branches[0][0]
        );
        assert_eq!(doc.drop_contact(&drag, scope, (0, 1), 0), None);
        let drag = ContactDrag {
            scope,
            source: (0, 0, Some(1)),
            snapshot: doc.clone(),
        };
        assert_eq!(
            doc.drop_contact(&drag, scope, (0, 1), 0),
            Some((0, 1, Some(0)))
        );
        assert_eq!(
            doc.rungs[0].branches[1][0],
            original.rungs[0].branches[0][0]
        );
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        doc.rungs[0].branches[1] = vec![
            Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: String::new(),
                normally_closed: false,
                edge: Edge::Level
            };
            32
        ]
        .into();
        let drag = ContactDrag {
            scope,
            source: (0, 0, Some(0)),
            snapshot: doc.clone(),
        };
        assert_eq!(doc.drop_contact(&drag, scope, (0, 1), 0), None);
    }

    #[test]
    fn canvas_contact_drag_moves_between_branches_with_one_undo() {
        for (editable, copy) in [(true, false), (true, true), (false, false), (false, true)] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("contact-drag-test");
            let mut doc = Document::default();
            doc.rungs[0].branches = vec![
                vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                    variable: "Source".into(),
                    normally_closed: false,
                    edge: Edge::Level,
                }]
                .into(),
                vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                    variable: "Target".into(),
                    normally_closed: false,
                    edge: Edge::Level,
                }]
                .into(),
            ];
            let original = doc.clone();
            let mut history = History::default();
            let modifiers = egui::Modifiers {
                ctrl: copy,
                command: copy,
                ..Default::default()
            };
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events: procerion_ui::preview::held(modifiers, events),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Source,Target,Lamp : BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let locate = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|s| polished_position(&s.shape, label))
                    .unwrap()
                    + Vec2::new(0., 30.)
            };
            let source = locate("Source");
            let target = locate("Target") + Vec2::new(60., 0.);
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers,
            };
            for (step, events) in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(15., 0.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ]
            .into_iter()
            .enumerate()
            {
                let output = render(&mut doc, &mut history, events);
                if editable && step == 2 {
                    assert_eq!(
                        output.platform_output.cursor_icon,
                        egui::CursorIcon::Grabbing
                    );
                    assert!(output.shapes.iter().any(|shape| match &shape.shape {
                        egui::epaint::Shape::Text(text) =>
                            text.galley.text().contains("Network 1 · B2 · Position 2"),
                        _ => false,
                    }));
                }
            }
            if editable {
                assert_eq!(doc.rungs[0].branches[0].is_empty(), !copy);
                assert_eq!(doc.rungs[0].branches[1][1].variable, "Source");
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }

    #[test]
    fn dragging_ladder_handle_reorders_collapsed_networks_and_undoes_once() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("ladder-handle-test");
            let mut doc = Document {
                rungs: (0..3)
                    .map(|i| Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                        name: format!("N{i}"),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            };
            let original = doc.clone();
            let mut history = History::default();
            let mut folds = NetworkFolds::default();
            folds.reconcile(&doc.rungs);
            folds.set_all(true);
            ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
            let render = |doc: &mut Document, history: &mut History, input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_with_id(
                            ui,
                            editable,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            "Demo",
                            history,
                            id,
                        );
                    });
                })
            };
            let output = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(1400., 900.),
                    )),
                    ..Default::default()
                },
            );
            fn grip(shape: &egui::epaint::Shape) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Circle(circle) if circle.radius == 1.5 => {
                        Some(circle.center + Vec2::new(3., 6.))
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(grip),
                    _ => None,
                }
            }
            fn target(shape: &egui::epaint::Shape) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == "Network 3" => {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(target),
                    _ => None,
                }
            }
            let source = output
                .shapes
                .iter()
                .find_map(|s| grip(&s.shape))
                .expect("drag grip");
            let target = output
                .shapes
                .iter()
                .find_map(|s| target(&s.shape))
                .expect("target header");
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for events in [
                vec![egui::Event::PointerMoved(source), event(source, true)],
                vec![egui::Event::PointerMoved(source + Vec2::new(0., 12.))],
                vec![egui::Event::PointerMoved(target)],
                vec![event(target, false)],
            ] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events,
                        ..Default::default()
                    },
                );
            }
            if !editable {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
                continue;
            }
            assert_eq!(
                doc.rungs
                    .iter()
                    .map(|r| r.name.as_str())
                    .collect::<Vec<_>>(),
                vec!["N1", "N0", "N2"]
            );
            let folds = ctx
                .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
                .unwrap();
            assert_eq!(folds.collapsed.len(), 3);
            assert!(history.undo(&mut doc));
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }

    #[test]
    fn binding_issue_navigation_wraps_and_refreshes_after_corrections() {
        let mut doc = Document::default();
        doc.rungs[0].output = "MissingCoil".into();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            enabled: false,
            output: "Ignored".into(),
            ..Default::default()
        });
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            branches: vec![vec![contact("MissingContact")].into()],
            ..Default::default()
        });
        let declarations = "VAR Enable,Lamp : BOOL; END_VAR";
        let report = doc.binding_report(declarations);
        assert_eq!(
            report.issues(),
            vec![
                (0, BindingTarget::Coil),
                (
                    2,
                    BindingTarget::Contact {
                        branch: 0,
                        index: 0
                    }
                )
            ]
        );
        assert_eq!(report.adjacent_issue(0, true).unwrap().0, 2);
        assert_eq!(report.adjacent_issue(2, true).unwrap().0, 0);
        assert_eq!(report.adjacent_issue(0, false).unwrap().0, 2);
        assert_eq!(report.adjacent_issue(1, false).unwrap().0, 0);
        doc.rungs[0].output = "Lamp".into();
        let report = doc.binding_report(declarations);
        assert_eq!(report.issues().len(), 1);
        assert_eq!(report.adjacent_issue(2, true).unwrap().0, 2);
        doc.rungs[2].branches[0][0].variable = "Enable".into();
        assert!(doc
            .binding_report(declarations)
            .adjacent_issue(0, true)
            .is_none());
        let global = BindingReport {
            global: Some("invalid declarations".into()),
            ..report
        };
        assert!(global.issues().is_empty());
        assert_eq!(BindingTarget::Timer.part(), InspectorPart::Timer);
        assert_eq!(BindingTarget::Counter.part(), InspectorPart::Counter);
    }

    #[test]
    fn network_picker_filters_number_name_comment_and_coil() {
        let mut doc = Document::default();
        doc.rungs[0].name = "Start pump".into();
        doc.rungs[0].comment = "North building".into();
        doc.rungs[0].output = "MotorReady".into();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Stop pump".into(),
            enabled: false,
            ..Default::default()
        });
        assert_eq!(doc.network_matches(""), vec![0, 1]);
        assert_eq!(doc.network_matches("PUMP north"), vec![0]);
        assert_eq!(doc.network_matches("motorready"), vec![0]);
        assert_eq!(doc.network_matches("2 stop"), vec![1]);
        assert!(doc.network_matches("missing").is_empty());
        doc.rungs.swap(0, 1);
        assert_eq!(doc.network_matches("2 start"), vec![1]);
        doc.rungs.clear();
        assert!(doc.network_matches("").is_empty());
    }

    #[test]
    fn next_network_reveals_folded_read_only_target_without_changing_document() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("network-navigation-test");
        let mut doc = Document::default();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Second".into(),
            ..Default::default()
        });
        let original = doc.clone();
        let mut history = History::default();
        let mut folds = NetworkFolds::default();
        folds.reconcile(&doc.rungs);
        folds.set_all(true);
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        false,
                        "VAR Enable,Lamp : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    );
                });
            })
        };
        let _ = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            },
        );
        let pos = crate::icons::tool_position(
            &ctx,
            "Go to the next network; does not reorder networks",
        )
        .expect("Next navigation button");
        for pressed in [true, false] {
            let _ = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((1, 0, None))
        );
        let folds = ctx
            .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
            .unwrap();
        assert!(folds.collapsed.contains(&0));
        assert!(!folds.collapsed.contains(&1));
        assert!(ctx
            .data_mut(|data| data.get_temp::<bool>(id.with("ladder-open-properties")))
            .unwrap_or(false));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }

    #[test]
    fn next_binding_issue_opens_exact_folded_contact_without_changing_document() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("binding-navigation-test");
        let mut doc = Document::default();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Second".into(),
            branches: vec![vec![contact("Enable"), contact("Missing")].into()],
            ..Default::default()
        });
        let original = doc.clone();
        let mut history = History::default();
        let mut folds = NetworkFolds::default();
        folds.reconcile(&doc.rungs);
        folds.set_all(true);
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        false,
                        "VAR Enable,Lamp : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    );
                });
            })
        };
        let issue = doc
            .local_issues(&ctx, id, "VAR Enable,Lamp : BOOL; END_VAR")
            .remove(0);
        assert!(doc.reveal_local_issue(&ctx, id, "VAR Enable,Lamp : BOOL; END_VAR", &issue));
        let _ = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            },
        );
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((1, 0, Some(1)))
        );
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<InspectorPart>(id.with("ladder-part"))),
            Some(InspectorPart::Contact)
        );
        let folds = ctx
            .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
            .unwrap();
        assert!(folds.collapsed.contains(&0));
        assert!(!folds.collapsed.contains(&1));
        assert!(ctx
            .data_mut(|data| data.get_temp::<bool>(id.with("ladder-open-properties")))
            .unwrap_or(false));
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }

    #[test]
    fn network_folds_follow_reordering_edits_and_removal() {
        let mut a = Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "A".into(),
            ..Default::default()
        };
        let mut b = a.clone();
        b.name = "B".into();
        let mut folds = NetworkFolds::default();
        folds.reconcile(&[a.clone(), b.clone()]);
        folds.toggle(0);
        folds.reconcile(&[b.clone(), a.clone()]);
        assert_eq!(folds.collapsed.iter().copied().collect::<Vec<_>>(), vec![1]);
        a.comment = "edited".into();
        folds.reconcile(&[b.clone(), a.clone()]);
        assert!(folds.collapsed.contains(&1));
        let mut c = a.clone();
        c.name = "New".into();
        folds.reconcile(&[c, b.clone(), a]);
        assert_eq!(folds.collapsed.iter().copied().collect::<Vec<_>>(), vec![2]);
        folds.reconcile(&[b]);
        assert!(folds.collapsed.is_empty());
        folds.toggle(99);
        assert!(folds.collapsed.is_empty());
        folds.set_all(true);
        assert!(folds.collapsed.contains(&0));
        folds.reveal(0);
        assert!(folds.collapsed.is_empty());
        folds.set_all(true);
        folds.set_all(false);
        assert!(folds.collapsed.is_empty());
    }

    #[test]
    fn ctud_inputs_output_schema_and_roundtrip() {
        let mut doc = Document::default();
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: "Reset".into(),
            value: "Count".into(),
            down: "Down".into(),
            load: "Load".into(),
            lower_output: false,
        });
        let declarations = "VAR Enable, Lamp, Reset, Down, Load : BOOL; Count : INT; END_VAR";
        let source = doc.compile("Demo", declarations).unwrap();
        assert!(source.contains("CU := ((Enable)), CD := Down, R := Reset, LD := Load, PV := 3"));
        assert!(source.contains("Lamp := ProcerionLdState_CounterN1.QU;"));
        doc.rungs[0].counter.as_mut().unwrap().lower_output = true;
        assert!(doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("CounterN1.QD;"));
        let encoded = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&encoded).unwrap(), doc);
        doc.schema_version = 4;
        assert!(doc.validate().is_err());
        doc.schema_version = 5;
        doc.rungs[0].counter.as_mut().unwrap().down = "Count".into();
        assert!(doc
            .compile("Demo", declarations)
            .unwrap_err()
            .contains("Network 1"));
        doc.rungs[0].counter.as_mut().unwrap().kind = CounterKind::Ctu;
        assert!(doc.validate().is_err());
    }
    #[test]
    fn counter_bindings_and_timer_order_roundtrip_with_diagnostics() {
        let mut doc = Document::default();
        doc.rungs[0].counter = Some(Counter {
            down: String::new(),
            load: String::new(),
            lower_output: false,
            kind: CounterKind::Ctu,
            preset: 3,
            control: "Reset".into(),
            value: "CountValue".into(),
        });
        doc.rungs[0].timer = Some(Timer {
            elapsed: String::new(),
            kind: TimerKind::Ton,
            preset_ms: 50,
        });
        let declarations = "VAR Enable, Reset, Lamp : BOOL; CountValue : INT; END_VAR";
        let source = doc.compile("Demo", declarations).unwrap();
        assert!(
            source.contains("ProcerionLdState_CounterN1(CU := ((Enable)), R := Reset, PV := 3);")
        );
        assert!(source.contains("CountValue := ProcerionLdState_CounterN1.CV;"));
        assert!(source.contains(
            "ProcerionLdState_TimerN1(IN := ProcerionLdState_CounterN1.Q, PT := T#50ms);"
        ));
        assert!(source.find("CounterN1(CU").unwrap() < source.find("TimerN1(IN").unwrap());
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
        let line = source
            .lines()
            .position(|line| line.contains("CounterN1(CU"))
            .unwrap()
            + 1;
        let issue = crate::build_diagnostics::Diagnostic {
            source: "Demo".into(),
            object: None,
            line,
            column: 1,
            message: "test".into(),
            code_line: source.lines().nth(line - 1).unwrap().into(),
        };
        assert_eq!(
            doc.diagnostic_network("Demo", declarations, &issue),
            Some(0)
        );
        doc.rungs[0].counter.as_mut().unwrap().kind = CounterKind::Ctd;
        assert!(doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("CounterN1(CD := ((Enable)), LD := Reset, PV := 3)"));
        doc.rungs[0].counter.as_mut().unwrap().control = "CountValue".into();
        assert!(doc.compile("Demo", declarations).is_err());
        doc.rungs[0].counter.as_mut().unwrap().control = "".into();
        doc.rungs[0].counter.as_mut().unwrap().value = "Enable".into();
        assert!(doc.compile("Demo", declarations).is_err());
        assert_eq!(
            typed_variables(declarations, "count", "INT"),
            vec!["CountValue"]
        );
    }
    #[test]
    fn counter_limits_legacy_schema_and_undo_are_guarded() {
        let mut doc = Document::default();
        let before = doc.clone();
        let mut history = History::default();
        doc.rungs[0].counter = Some(Counter {
            down: String::new(),
            load: String::new(),
            lower_output: false,
            kind: CounterKind::Ctu,
            preset: 1,
            control: "".into(),
            value: "".into(),
        });
        let declarations = "VAR Enable, Lamp : BOOL; END_VAR";
        assert!(doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("R := FALSE"));
        history.observe(before.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
        assert!(history.redo(&mut doc));
        doc.schema_version = 3;
        assert!(doc.validate().is_err());
        doc.schema_version = 4;
        doc.rungs[0].counter.as_mut().unwrap().preset = 0;
        assert!(doc.validate().is_err());
        doc.rungs[0].counter.as_mut().unwrap().preset = 32768;
        assert!(doc.validate().is_err());
        doc.rungs[0].counter.as_mut().unwrap().preset = 32767;
        assert!(doc.validate().is_ok());
        doc.rungs[0].enabled = false;
        assert!(!doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("CounterN1"));
    }
    #[test]
    fn ladder_search_covers_bindings_context_case_and_current_order() {
        let mut doc = Document::default();
        doc.rungs[0].name = "Motor start".into();
        doc.rungs[0]
            .branches
            .push(vec![contact("ResetMotor")].into());
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: "ResetMotor".into(),
            value: "Count".into(),
            down: "Down".into(),
            load: "Load".into(),
            lower_output: false,
        });
        doc.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "ElapsedMotor".into(),
        });
        assert!(doc.search(" ").is_empty());
        let contact = doc.search("motor CONTACT branch 2");
        assert_eq!(contact.len(), 1);
        assert_eq!(
            (contact[0].network, contact[0].branch, contact[0].contact),
            (0, 1, Some(0))
        );
        assert_eq!(doc.search("ctud count")[0].part, InspectorPart::Counter);
        assert_eq!(doc.search("ton elapsedmotor")[0].part, InspectorPart::Timer);
        assert_eq!(doc.search("coil lamp")[0].part, InspectorPart::Coil);
        assert!(doc.search("missing").is_empty());
        doc.rungs.insert(0, Rung::default());
        assert_eq!(doc.search("ton elapsedmotor")[0].network, 1);
        doc.rungs[1].enabled = false;
        assert_eq!(doc.search("disabled ton")[0].network, 1);
        doc.rungs[1].branches[1].clear();
        assert!(doc.search("contact resetmotor").is_empty());
        assert!(doc.search("ctud resetmotor").len() == 1);
        doc.rungs.resize(128, Rung::default());
        assert_eq!(doc.search("network").len(), SEARCH_LIMIT);
    }
    #[test]
    fn a_network_with_function_blocks_in_series_can_be_copied() {
        let mut source = Document::default();
        let block = |instance: &str| crate::ladder_blocks::LdBlock {
            type_name: "FB_Add".into(),
            instance: instance.into(),
            ..Default::default()
        };
        source.rungs[0].block = Some(block("A"));
        source.rungs[0].more_blocks = vec![block("B")];
        source.upgrade_schema();
        assert_eq!(source.schema_version, 14);
        let clipboard = source.copy_network(0).unwrap();
        assert_eq!(source.paste_network(Some(0), &clipboard), Ok(1));
        assert_eq!(source.rungs[1].more_blocks, source.rungs[0].more_blocks);
    }
    #[test]
    fn network_clipboard_pastes_across_programs_with_bindings_comments_and_undo() {
        let mut source = Document::default();
        source.rungs[0].comment = "Pump interlock".into();
        source.rungs[0].branches[0][0].edge = Edge::Rising;
        source.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        let original_source = source.clone();
        let clipboard = source.copy_network(0).unwrap();
        assert_eq!(clipboard.schema, 7);
        let mut target = Document {
            schema_version: 1,
            ..Default::default()
        };
        let before = target.clone();
        let pasted = target.paste_network(Some(0), &clipboard).unwrap();
        assert_eq!(pasted, 1);
        assert_eq!(target.schema_version, 7);
        assert_eq!(target.rungs[1].comment, "Pump interlock");
        assert_eq!(target.rungs[1].branches, source.rungs[0].branches);
        assert!(target.rungs[1].name.ends_with(" (copy)"));
        assert_eq!(source, original_source);
        let report = target.binding_report("VAR Enable,Lamp : BOOL; END_VAR");
        assert!(report.networks[1].as_ref().unwrap().contains("Elapsed"));
        assert!(target
            .compile("Target", "VAR Enable,Lamp : BOOL; Elapsed : TIME; END_VAR")
            .is_ok());
        let encoded = toml::to_string(&target).unwrap();
        assert_eq!(toml::from_str::<Document>(&encoded).unwrap(), target);
        let mut history = History::default();
        history.observe(before.clone(), &target, None);
        assert!(history.undo(&mut target));
        assert_eq!(target, before);
        assert!(history.redo(&mut target));
        target.rungs[1].branches[0][0].variable = "Changed".into();
        assert_eq!(clipboard.rung.branches[0][0].variable, "Enable");
        assert_eq!(source, original_source);
    }
    #[test]
    fn clipboard_paste_is_atomic_and_uses_only_the_required_schema() {
        let source = Document::default();
        let clipboard = source.copy_network(0).unwrap();
        assert_eq!(clipboard.schema, 1);
        assert!(source.copy_network(99).is_err());
        let mut empty = Document {
            schema_version: 1,
            rungs: vec![],
        };
        assert_eq!(empty.paste_network(None, &clipboard).unwrap(), 0);
        assert_eq!(empty.schema_version, 1);
        let before = empty.clone();
        assert!(empty.paste_network(Some(99), &clipboard).is_err());
        assert_eq!(empty, before);
        empty.rungs.resize(128, Rung::default());
        let full = empty.clone();
        assert!(empty.paste_network(Some(0), &clipboard).is_err());
        assert_eq!(empty, full);
        let mut target = Document::default();
        let before = target.clone();
        let bad = NetworkClipboard {
            schema: 99,
            rung: Rung::default(),
        };
        assert!(target.paste_network(None, &bad).is_err());
        assert_eq!(target, before);
        let mut edge_source = Document::default();
        edge_source.rungs[0].branches[0][0].edge = Edge::Falling;
        assert_eq!(edge_source.copy_network(0).unwrap().schema, 2);
    }
    #[test]
    fn network_comment_editor_groups_typing_and_respects_read_only() {
        for editable in [true, false] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let id = egui::Id::unique("network-comment-editor");
            let mut doc = Document {
                schema_version: 6,
                ..Default::default()
            };
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show_properties(
                            ui,
                            editable,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            history,
                            id,
                        )
                    });
                })
            };
            let output = render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(340., 900.))),
                    ..Default::default()
                },
            );
            fn position(shape: &egui::epaint::Shape) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text)
                        if text.galley.text() == "Purpose, conditions and operating notes…" =>
                    {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(position),
                    _ => None,
                }
            }
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| position(&shape.shape))
                .expect("comment editor hint");
            for pressed in [true, false] {
                render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                        ..Default::default()
                    },
                );
            }
            for text in ["Pump start", " - check pressure"] {
                render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events: vec![egui::Event::Text(text.into())],
                        ..Default::default()
                    },
                );
            }
            if editable {
                assert_eq!(doc.rungs[0].comment, "Pump start - check pressure");
                assert_eq!(doc.schema_version, 7);
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
                assert!(history.redo(&mut doc));
                assert_eq!(doc.rungs[0].comment, "Pump start - check pressure");
            } else {
                assert_eq!(doc, original);
                assert!(!history.can_undo(&doc));
            }
        }
    }
    #[test]
    fn network_comments_roundtrip_guard_legacy_and_escape_st_delimiters() {
        let mut doc = Document::default();
        let original = doc.clone();
        doc.rungs[0].comment =
            "Purpose: pump control.\n(* nested *) / *) PROGRAM Intrusion (*".into();
        let source = doc
            .compile("Demo", "VAR Enable,Lamp : BOOL; END_VAR")
            .unwrap();
        assert!(source.contains("( * nested * ) / * ) PROGRAM Intrusion ( *"));
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.duplicate_network(0), Some(1));
        assert_eq!(doc.rungs[0].comment, doc.rungs[1].comment);
        doc.schema_version = 6;
        assert!(doc.validate().is_err());
        for rung in &mut doc.rungs {
            rung.comment.clear();
        }
        assert!(doc.validate().is_ok());
        let legacy = toml::to_string(&doc).unwrap();
        assert!(!legacy.contains("comment ="));
        assert!(toml::from_str::<Document>(&legacy).unwrap().rungs[0]
            .comment
            .is_empty());
        doc.schema_version = 7;
        doc.rungs[0].comment = "x".repeat(4097);
        assert!(doc.validate().is_err());
        doc.rungs[0].comment = "\u{00f8}".repeat(4096);
        assert!(doc.validate().is_ok());
    }
    #[test]
    fn comment_search_and_multiline_source_mapping_stay_on_the_right_network() {
        let mut doc = Document::default();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Pump".into(),
            comment: "Maintenance note\nInspect pressure sensor before restart".into(),
            ..Default::default()
        });
        let hits = doc.search("inspect SENSOR");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].network, 1);
        assert_eq!(hits[0].part, InspectorPart::Network);
        assert!(doc
            .search_filtered(
                "pressure",
                SearchFilter {
                    exact_binding: true,
                    ..Default::default()
                }
            )
            .is_empty());
        let declarations = "VAR Enable,Lamp : BOOL; END_VAR";
        let source = doc.compile("Demo", declarations).unwrap();
        let line = source
            .lines()
            .enumerate()
            .filter_map(|(index, line)| line.starts_with("Lamp :=").then_some(index))
            .last()
            .unwrap()
            + 1;
        let issue = crate::build_diagnostics::Diagnostic {
            source: "Demo".into(),
            object: None,
            line,
            column: 1,
            message: "test".into(),
            code_line: source.lines().nth(line - 1).unwrap().into(),
        };
        assert_eq!(
            doc.diagnostic_network("Demo", declarations, &issue),
            Some(1)
        );
        doc.rungs[1].enabled = false;
        assert!(!doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("Maintenance note"));
    }
    #[test]
    fn exact_binding_search_excludes_names_substrings_and_constants() {
        let mut doc = Document::default();
        doc.rungs[0].name = "Motor".into();
        doc.rungs[0].branches[0] = vec![contact("Motor"), contact("MotorReady")].into();
        doc.rungs[0].output = "MotorReady".into();
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: " motor ".into(),
            value: "Count".into(),
            down: "TRUE".into(),
            load: "FALSE".into(),
            lower_output: false,
        });
        doc.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        let filter = SearchFilter {
            exact_binding: true,
            ..Default::default()
        };
        let hits = doc.search_filtered("MOTOR", filter);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].part, InspectorPart::Contact);
        assert_eq!(hits[1].part, InspectorPart::Counter);
        assert_eq!(
            doc.search_filtered("Count", filter)[0].part,
            InspectorPart::Counter
        );
        assert_eq!(
            doc.search_filtered("Elapsed", filter)[0].part,
            InspectorPart::Timer
        );
        assert!(doc.search_filtered("TRUE", filter).is_empty());
        assert!(doc.search_filtered("", filter).is_empty());
        assert_eq!(
            doc.rungs[0].variable_bindings(InspectorPart::Network, 0, None),
            vec!["Count", "Elapsed", "Motor", "MotorReady"]
        );
        assert_eq!(
            doc.rungs[0].variable_bindings(InspectorPart::Timer, 0, None),
            vec!["Elapsed"]
        );
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            enabled: false,
            branches: vec![vec![contact("Motor")].into()],
            ..Default::default()
        });
        assert_eq!(doc.search_filtered("Motor", filter).len(), 3);
        assert_eq!(
            doc.search_filtered(
                "Motor",
                SearchFilter {
                    include_disabled: false,
                    ..filter
                }
            )
            .len(),
            2
        );
        assert_eq!(
            doc.search_filtered(
                "Motor",
                SearchFilter {
                    part: Some(InspectorPart::Contact),
                    include_disabled: false,
                    ..filter
                }
            )
            .len(),
            1
        );
    }
    #[test]
    fn find_usages_menu_opens_exact_search_even_when_fields_are_read_only() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("find-usages-inspector");
        ctx.data_mut(|data| {
            data.insert_temp(id.with("ladder-part"), InspectorPart::Contact);
            data.insert_temp(id.with("ladder-selection"), (0usize, 0usize, Some(0usize)));
        });
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_properties(ui, false, "VAR Enable,Lamp : BOOL; END_VAR", history, id)
                });
            })
        };
        let mut output = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(340., 900.))),
                ..Default::default()
            },
        );
        fn position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| position(shape, label))
                }
                _ => None,
            }
        }
        for label in ["Find variable usages", "Enable (exact)"] {
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| position(&shape.shape, label))
                .expect(label);
            for pressed in [true, false] {
                render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                        ..Default::default()
                    },
                );
            }
            output = render(&mut doc, &mut history, Default::default());
        }
        let state = ctx
            .data_mut(|data| data.get_temp::<SearchState>(id.with("ladder-search")))
            .unwrap();
        assert!(state.open);
        assert_eq!(state.query, "Enable");
        assert!(state.filter.exact_binding);
        assert!(state.filter.part.is_none());
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn search_filters_apply_before_result_limit_and_can_browse_without_query() {
        let mut doc = Document::default();
        doc.rungs.resize(128, Rung::default());
        for rung in &mut doc.rungs {
            rung.branches[0].resize(32, contact("Enable"));
        }
        doc.rungs[127].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        assert_eq!(doc.search("network").len(), SEARCH_LIMIT);
        let filter = SearchFilter {
            part: Some(InspectorPart::Timer),
            include_disabled: true,
            ..Default::default()
        };
        let hits = doc.search_filtered("network", filter);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].network, 127);
        assert_eq!(doc.search_filtered("", filter), hits);
        doc.rungs[127].enabled = false;
        assert!(doc
            .search_filtered(
                "",
                SearchFilter {
                    include_disabled: false,
                    ..filter
                }
            )
            .is_empty());
        assert!(doc.search_filtered("", filter)[0]
            .label
            .contains("disabled"));
        let contacts = doc.search_filtered(
            "enable",
            SearchFilter {
                part: Some(InspectorPart::Contact),
                ..Default::default()
            },
        );
        assert_eq!(contacts.len(), SEARCH_LIMIT);
        assert!(contacts
            .iter()
            .all(|hit| hit.part == InspectorPart::Contact));
        let mut state = SearchState {
            query: "network".into(),
            ..Default::default()
        };
        state.sync(&hits);
        state.selected = 99;
        state.filter = filter;
        assert!(state.sync(&hits));
        assert_eq!(state.selected, 0);
    }
    #[test]
    fn search_type_picker_browses_timer_and_enter_opens_it() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("search-filter-ui");
        ctx.data_mut(|data| {
            data.insert_temp(
                id.with("ladder-search"),
                SearchState {
                    open: true,
                    focus: true,
                    ..Default::default()
                },
            )
        });
        let mut doc = Document::default();
        doc.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Elapsed".into(),
        });
        let mut chosen = None;
        let mut render = |input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if let Some(hit) = doc.search_window(ui, id, false) {
                        chosen = Some(hit);
                    }
                });
            })
        };
        render(egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(1200., 900.),
            )),
            ..Default::default()
        });
        let mut output = render(Default::default());
        fn position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| position(shape, label))
                }
                _ => None,
            }
        }
        for label in ["All elements", "Timers"] {
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| position(&shape.shape, label))
                .expect(label);
            for pressed in [true, false] {
                render(egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                });
            }
            output = render(Default::default());
        }
        let state = ctx
            .data_mut(|data| data.get_temp::<SearchState>(id.with("ladder-search")))
            .unwrap();
        assert!(state.query.is_empty());
        assert_eq!(state.filter.part, Some(InspectorPart::Timer));
        assert_eq!(state.last_hits.len(), 1);
        render(egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        });
        assert_eq!(chosen.unwrap().part, InspectorPart::Timer);
    }
    #[test]
    fn search_selection_stays_in_range_and_resets_when_results_change() {
        let mut doc = Document::default();
        let hits = doc.search("network");
        let mut state = SearchState {
            query: "network".into(),
            ..Default::default()
        };
        assert!(state.sync(&hits));
        assert!(!state.sync(&hits));
        state.move_selection(1, hits.len());
        assert_eq!(state.selected, 1);
        state.move_selection(99, hits.len());
        assert_eq!(state.selected, hits.len() - 1);
        state.move_selection(-99, hits.len());
        assert_eq!(state.selected, 0);
        state.move_selection(2, hits.len());
        state.query = "NETWORK".into();
        assert!(state.sync(&hits));
        assert_eq!(state.selected, 0);
        state.move_selection(1, hits.len());
        doc.rungs[0].name = "Renamed".into();
        assert!(state.sync(&doc.search("network")));
        assert_eq!(state.selected, 0);
        assert!(state.sync(&[]));
        state.move_selection(1, 0);
        assert_eq!(state.selected, 0);
    }
    #[test]
    fn search_arrow_keys_and_enter_open_selected_result_not_the_first() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("search-arrow-test");
        ctx.data_mut(|data| {
            data.insert_temp(
                id.with("ladder-search"),
                SearchState {
                    open: true,
                    query: "network".into(),
                    focus: true,
                    ..Default::default()
                },
            )
        });
        let doc = Document::default();
        let mut chosen = None;
        for key in [
            None,
            None,
            Some(egui::Key::ArrowDown),
            Some(egui::Key::ArrowDown),
            Some(egui::Key::ArrowUp),
            Some(egui::Key::Enter),
        ] {
            let _ = procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    events: key
                        .map(|key| {
                            vec![egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: Default::default(),
                            }]
                        })
                        .unwrap_or_default(),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(hit) = doc.search_window(ui, id, false) {
                            chosen = Some(hit);
                        }
                    });
                },
            );
        }
        let chosen = chosen.expect("selected result");
        assert_eq!(chosen.part, InspectorPart::Contact);
        assert_eq!(chosen.contact, Some(0));
        let state = ctx
            .data_mut(|data| data.get_temp::<SearchState>(id.with("ladder-search")))
            .unwrap();
        assert_eq!(state.selected, 1);
        assert!(!state.open);
    }
    #[test]
    fn search_keyboard_enter_opens_first_result_and_escape_closes() {
        for key in [egui::Key::Enter, egui::Key::Escape] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let id = egui::Id::unique("search-keyboard");
            ctx.data_mut(|data| {
                data.insert_temp(
                    id.with("ladder-search"),
                    SearchState {
                        open: true,
                        query: "Coil Lamp".into(),
                        focus: true,
                        ..Default::default()
                    },
                )
            });
            let doc = Document::default();
            let mut chosen = None;
            for phase in 0..3 {
                let _ = procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        events: if phase == 2 {
                            vec![egui::Event::Key {
                                key,
                                physical_key: None,
                                pressed: true,
                                repeat: false,
                                modifiers: Default::default(),
                            }]
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            if let Some(hit) = doc.search_window(ui, id, false) {
                                chosen = Some(hit);
                            }
                        });
                    },
                );
            }
            assert_eq!(
                chosen.map(|hit| hit.part),
                if key == egui::Key::Enter {
                    Some(InspectorPart::Coil)
                } else {
                    None
                }
            );
            assert!(
                !ctx.data_mut(|data| data.get_temp::<SearchState>(id.with("ladder-search")))
                    .unwrap()
                    .open
            );
        }
    }
    #[test]
    fn search_result_opens_exact_element_in_read_only_editor_without_history() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("search-editor");
        ctx.data_mut(|data| {
            data.insert_temp(
                id.with("ladder-search"),
                SearchState {
                    open: true,
                    query: "Needle".into(),
                    focus: false,
                    ..Default::default()
                },
            )
        });
        let mut doc = Document::default();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Target".into(),
            branches: vec![vec![contact("Enable"), contact("Needle")].into()],
            ..Default::default()
        });
        let mut folds = NetworkFolds::default();
        folds.reconcile(&doc.rungs);
        folds.set_all(true);
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-network-folds"), folds));
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        false,
                        "VAR Enable,Lamp,Needle : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    )
                });
            })
        };
        let _ = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            },
        );
        let output = render(&mut doc, &mut history, Default::default());
        fn result_position(shape: &egui::epaint::Shape) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text)
                    if text.galley.text().contains("Contact 2: Needle") =>
                {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => shapes.iter().find_map(result_position),
                _ => None,
            }
        }
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| result_position(&shape.shape))
            .expect("search result");
        for pressed in [true, false] {
            render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        let folds = ctx
            .data_mut(|data| data.get_temp::<NetworkFolds>(id.with("ladder-network-folds")))
            .unwrap();
        assert!(folds.collapsed.contains(&0));
        assert!(!folds.collapsed.contains(&1));
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((1, 0, Some(1)))
        );
        assert_eq!(
            ctx.data_mut(|data| data.get_temp::<InspectorPart>(id.with("ladder-part"))),
            Some(InspectorPart::Contact)
        );
        assert!(ctx
            .data_mut(|data| data.get_temp::<bool>(id.with("ladder-open-properties")))
            .unwrap_or(false));
        assert!(
            !ctx.data_mut(|data| data.get_temp::<SearchState>(id.with("ladder-search")))
                .unwrap()
                .open
        );
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn timer_elapsed_binding_generates_after_call_and_roundtrips_with_schema_guard() {
        let declarations = "VAR Enable,Lamp : BOOL; Elapsed : TIME; Wrong : INT; END_VAR";
        for kind in [TimerKind::Ton, TimerKind::Tof, TimerKind::Tp] {
            let mut doc = Document::default();
            doc.rungs[0].timer = Some(Timer {
                kind,
                preset_ms: 100,
                elapsed: "eLaPsEd".into(),
            });
            let source = doc.compile("Demo", declarations).unwrap();
            let call = source.find("(IN :=").unwrap();
            let assign = source
                .find("Elapsed := ProcerionLdState_TimerN1.ET;")
                .unwrap();
            let coil = source.find("Lamp := ProcerionLdState_TimerN1.Q;").unwrap();
            assert!(call < assign && assign < coil);
            assert_eq!(
                toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
                doc
            );
            doc.schema_version = 5;
            assert!(doc.validate().is_err());
            doc.rungs[0].timer.as_mut().unwrap().elapsed.clear();
            doc.schema_version = 3;
            assert!(doc.validate().is_ok());
            let legacy = toml::to_string(&doc).unwrap();
            assert!(!legacy.contains("elapsed"));
            assert!(toml::from_str::<Document>(&legacy).unwrap().rungs[0]
                .timer
                .as_ref()
                .unwrap()
                .elapsed
                .is_empty());
        }
    }
    #[test]
    fn timer_elapsed_type_errors_target_timer_and_preserve_history() {
        let mut doc = Document::default();
        let original = doc.clone();
        doc.rungs[0].timer = Some(Timer {
            kind: TimerKind::Ton,
            preset_ms: 100,
            elapsed: "Count".into(),
        });
        let declarations = "VAR Enable,Lamp : BOOL; Count : INT; Elapsed : TIME; END_VAR";
        let report = doc.binding_report(declarations);
        assert!(report.networks[0].as_ref().unwrap().contains("TIME"));
        assert_eq!(report.targets[0], Some(BindingTarget::Timer));
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        doc.rungs[0].timer.as_mut().unwrap().elapsed = "Elapsed".into();
        assert!(doc.binding_report(declarations).networks[0].is_none());
        let vars = crate::bindings::variables(declarations).unwrap();
        for value in [
            "",
            " ",
            "Elapsed",
            "eLaPsEd",
            "Count",
            "Enable",
            "TRUE",
            "Missing",
            " Elapsed ",
        ] {
            doc.rungs[0].timer.as_mut().unwrap().elapsed = value.into();
            assert_eq!(
                BindingMode::OptionalTime.error(&vars, value).is_none(),
                doc.compile("Demo", declarations).is_ok(),
                "'{value}'"
            );
        }
        doc.rungs[0].timer.as_mut().unwrap().elapsed = "Missing".into();
        doc.rungs[0].enabled = false;
        assert!(doc.binding_report(declarations).networks[0].is_none());
        assert!(!doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("TimerN1"));
    }
    #[test]
    fn timer_instances_and_presets_roundtrip_and_follow_network_diagnostics() {
        let mut doc = Document::default();
        doc.rungs[0].timer = Some(Timer {
            elapsed: String::new(),
            kind: TimerKind::Ton,
            preset_ms: 250,
        });
        let before = doc.clone();
        let mut history = History::default();
        let declarations = "VAR Enable, Lamp : BOOL; END_VAR";
        for kind in [TimerKind::Ton, TimerKind::Tof, TimerKind::Tp] {
            doc.rungs[0].timer.as_mut().unwrap().kind = kind;
            let source = doc.compile("Demo", declarations).unwrap();
            assert!(source.contains(&format!("ProcerionLdState_TimerN1 : {};", kind.label())));
            assert!(source.contains("ProcerionLdState_TimerN1(IN := ((Enable)), PT := T#250ms);"));
            assert!(source.contains("Lamp := ProcerionLdState_TimerN1.Q;"));
            assert_eq!(
                toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
                doc
            );
            let line = source
                .lines()
                .position(|line| line.contains("(IN :="))
                .unwrap()
                + 1;
            let issue = crate::build_diagnostics::Diagnostic {
                source: "Demo".into(),
                object: None,
                line,
                column: 1,
                message: "test".into(),
                code_line: source.lines().nth(line - 1).unwrap().into(),
            };
            assert_eq!(
                doc.diagnostic_network("Demo", declarations, &issue),
                Some(0)
            );
        }
        history.observe(before.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
        doc.edit_contact(0, 0, 0, ContactCommand::SetEdge(Edge::Rising));
        assert_eq!(doc.schema_version, before.schema_version);
        assert!(doc.compile("Demo", declarations).is_ok());
    }
    #[test]
    fn timer_limits_and_schema_prevent_silent_downgrades() {
        let mut doc = Document::default();
        doc.rungs[0].timer = Some(Timer {
            elapsed: String::new(),
            kind: TimerKind::Tof,
            preset_ms: 0,
        });
        assert!(doc.validate().is_err());
        doc.rungs[0].timer.as_mut().unwrap().preset_ms = 3_600_001;
        assert!(doc.validate().is_err());
        doc.rungs[0].timer.as_mut().unwrap().preset_ms = 1;
        doc.schema_version = 2;
        assert!(doc.validate().is_err());
        doc.schema_version = 3;
        assert!(doc.validate().is_ok());
        doc.rungs[0].enabled = false;
        assert!(!doc
            .compile("Demo", "VAR Enable, Lamp : BOOL; END_VAR")
            .unwrap()
            .contains("TimerN1"));
    }
    #[test]
    fn edge_state_is_sampled_before_rung_logic_and_legacy_schema_is_guarded() {
        let mut doc = Document {
            schema_version: 1,
            ..Default::default()
        };
        let legacy = toml::to_string(&doc).unwrap();
        assert!(!legacy.contains("edge ="));
        let legacy = toml::from_str::<Document>(&legacy).unwrap();
        assert!(legacy.validate().is_ok());
        let before = doc.clone();
        let mut history = History::default();
        assert_eq!(
            doc.edit_contact(0, 0, 0, ContactCommand::SetEdge(Edge::Rising)),
            Some(Some(0))
        );
        assert_eq!(doc.schema_version, 2);
        let source = doc
            .compile("Demo", "VAR Enable, Lamp : BOOL; END_VAR")
            .unwrap();
        assert!(source.contains("ProcerionLdState_N1_B1_C1_Previous : BOOL := FALSE;"));
        let pulse = source.find("_Pulse :=").unwrap();
        let update = source.find("_Previous :=").unwrap();
        let coil = source.find("Lamp :=").unwrap();
        assert!(pulse < update && update < coil);
        assert!(source.contains("_Sample AND NOT ProcerionLdState_N1_B1_C1_Previous"));
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
        history.observe(before.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
        assert!(history.redo(&mut doc));
        doc.schema_version = 1;
        assert!(doc.validate().is_err());
        doc.schema_version = 2;
        doc.rungs[0].branches[0][0].normally_closed = true;
        assert!(doc.validate().is_err());
    }
    #[test]
    fn falling_edges_disabled_networks_and_reserved_names_are_checked() {
        let mut doc = Document::default();
        doc.edit_contact(0, 0, 0, ContactCommand::SetEdge(Edge::Falling));
        let declarations = "VAR Enable, Lamp : BOOL; END_VAR";
        let source = doc.compile("Demo", declarations).unwrap();
        assert!(source.contains("_Previous AND NOT ProcerionLdState_N1_B1_C1_Sample"));
        assert!(doc
            .compile(
                "Demo",
                "VAR Enable, Lamp, procerionldstate_User : BOOL; END_VAR"
            )
            .is_err());
        doc.rungs[0].enabled = false;
        assert!(!doc
            .compile("Demo", declarations)
            .unwrap()
            .contains("ProcerionLdState_"));
        doc.edit_contact(0, 0, 0, ContactCommand::SetClosed(true));
        assert_eq!(doc.rungs[0].branches[0][0].edge, Edge::Level);
    }
    #[test]
    fn contact_commands_preserve_bindings_and_refuse_stale_locations() {
        let mut doc = Document::default();
        let original = doc.clone();
        assert_eq!(
            doc.edit_contact(0, 0, 0, ContactCommand::SetClosed(true)),
            Some(Some(0))
        );
        assert!(doc.rungs[0].branches[0][0].normally_closed);
        assert_eq!(
            doc.edit_contact(
                0,
                0,
                0,
                ContactCommand::Insert {
                    before: false,
                    closed: false
                }
            ),
            Some(Some(1))
        );
        assert_eq!(doc.rungs[0].branches[0][1].variable, "Enable");
        assert!(!doc.rungs[0].branches[0][1].normally_closed);
        assert_eq!(
            doc.edit_contact(0, 0, 1, ContactCommand::Move(-1)),
            Some(Some(0))
        );
        let current = doc.clone();
        assert!(doc.edit_contact(99, 0, 0, ContactCommand::Delete).is_none());
        assert!(doc.edit_contact(0, 99, 0, ContactCommand::Delete).is_none());
        assert!(doc.edit_contact(0, 0, 99, ContactCommand::Delete).is_none());
        assert_eq!(doc, current);
        doc = original.clone();
        let mut history = History::default();
        assert_eq!(
            doc.edit_contact(0, 0, 0, ContactCommand::Delete),
            Some(None)
        );
        assert!(doc
            .compile("Demo", "VAR Enable, Lamp : BOOL; END_VAR")
            .unwrap()
            .contains("Lamp := (TRUE);"));
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
    }
    #[test]
    fn bool_search_filters_types_case_and_all_query_words() {
        let declarations =
            "VAR MotorReady, MotorRun, Alarm : BOOL; Count : INT; Raw : WORD; END_VAR";
        assert_eq!(
            bool_variables(declarations, "MOTOR ready"),
            vec!["MotorReady"]
        );
        assert_eq!(bool_variables(declarations, "motor").len(), 2);
        assert!(bool_variables(declarations, "Count").is_empty());
        assert!(bool_variables(declarations, "missing").is_empty());
        assert_eq!(bool_variables(declarations, "").len(), 3);
    }
    fn shape_has_text(shape: &egui::epaint::Shape, needle: &str) -> bool {
        match shape {
            egui::epaint::Shape::Text(text) => text.galley.text().contains(needle),
            egui::epaint::Shape::Vec(shapes) => {
                shapes.iter().any(|shape| shape_has_text(shape, needle))
            }
            _ => false,
        }
    }
    #[test]
    fn diagnostic_reveal_opens_properties_without_editing_document() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        for reveal in [false, true, false] {
            let output = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if reveal {
                        ui.ctx().data_mut(|data| {
                            data.insert_temp(ui.scope_id().with("ladder-scroll"), 0usize)
                        });
                    }
                    doc.show(
                        ui,
                        false,
                        "VAR Enable, Lamp : BOOL; END_VAR",
                        "Demo",
                        &mut history,
                    );
                });
            });
            let open = output
                .shapes
                .iter()
                .any(|shape| shape_has_text(&shape.shape, "Selected: network"));
            if reveal {
                assert!(open);
            }
        }
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn clicking_contact_or_coil_reveals_properties_without_dirtying_document() {
        for label in ["Enable", "Lamp"] {
            let ctx = egui::Context::default();
            ctx.global_style_mut(|style| style.animation_time = 0.);
            let mut doc = Document::default();
            let original = doc.clone();
            let mut history = History::default();
            let mut draw = |input| {
                procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        doc.show(
                            ui,
                            true,
                            "VAR Enable, Lamp : BOOL; END_VAR",
                            "Demo",
                            &mut history,
                        );
                    });
                })
            };
            let output = draw(egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1200., 800.),
                )),
                ..Default::default()
            });
            fn position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
                match shape {
                    egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + Vec2::new(text.galley.size().x / 2., 35.))
                    }
                    egui::epaint::Shape::Vec(shapes) => {
                        shapes.iter().find_map(|shape| position(shape, label))
                    }
                    _ => None,
                }
            }
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| position(&shape.shape, label))
                .expect("canvas label");
            for pressed in [true, false] {
                draw(egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                });
            }
            let output = draw(Default::default());
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|shape| shape_has_text(&shape.shape, "Selected: network")),
                "{label}"
            );
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }
    #[test]
    fn field_validation_agrees_with_generation_for_required_control_and_optional_bindings() {
        let declarations = "VAR Enable,Lamp : BOOL; Count : INT; Raw : WORD; END_VAR";
        let variables = crate::bindings::variables(declarations).unwrap();
        for (mode, values) in [
            (
                BindingMode::RequiredBool,
                vec![
                    "", "Enable", "eNaBlE", "TRUE", "Count", "Missing", " Enable ",
                ],
            ),
            (
                BindingMode::Control,
                vec![
                    "", "TRUE", " false ", "Enable", "Count", "Missing", " Enable ",
                ],
            ),
            (
                BindingMode::OptionalInt,
                vec![
                    "", " ", "Count", "cOuNt", "Enable", "Raw", "Missing", " Count ",
                ],
            ),
        ] {
            for value in values {
                let mut doc = Document::default();
                let mut counter = Counter {
                    kind: CounterKind::Ctu,
                    preset: 3,
                    control: String::new(),
                    value: String::new(),
                    down: String::new(),
                    load: String::new(),
                    lower_output: false,
                };
                match mode {
                    BindingMode::RequiredBool => doc.rungs[0].output = value.into(),
                    BindingMode::Control => counter.control = value.into(),
                    BindingMode::OptionalInt => counter.value = value.into(),
                    BindingMode::OptionalTime | BindingMode::IntOperand => unreachable!(),
                }
                doc.rungs[0].counter = Some(counter);
                assert_eq!(
                    mode.error(&variables, value).is_none(),
                    doc.compile("Demo", declarations).is_ok(),
                    "{mode:?}: '{value}'"
                );
            }
        }
        assert!(BindingMode::RequiredBool
            .error(&variables, "Count")
            .unwrap()
            .contains("Expected BOOL; Count is INT"));
        assert!(BindingMode::OptionalInt
            .error(&variables, "Enable")
            .unwrap()
            .contains("Expected INT"));
        assert!(BindingMode::Control
            .choices()
            .iter()
            .any(|(value, _)| *value == "TRUE"));
        assert!(BindingMode::RequiredBool.choices().is_empty());
    }
    #[test]
    fn declaration_field_cache_tracks_errors_and_type_changes() {
        let mut cache = DeclarationCache::default();
        let invalid = "VAR Missing : END_VAR";
        assert!(cache.refresh(invalid));
        assert!(cache.variables.as_ref().unwrap().is_err());
        assert!(!cache.refresh(invalid));
        assert!(cache.refresh("VAR Count : INT; END_VAR"));
        assert!(BindingMode::Control
            .error(cache.variables.as_ref().unwrap().as_ref().unwrap(), "Count")
            .is_some());
        assert!(cache.refresh("VAR Count : BOOL; END_VAR"));
        assert!(BindingMode::Control
            .error(cache.variables.as_ref().unwrap().as_ref().unwrap(), "Count")
            .is_none());
    }
    #[test]
    fn counter_constant_picker_edits_and_undoes_the_real_binding() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("constant-picker-test");
        ctx.data_mut(|data| data.insert_temp(id.with("ladder-part"), InspectorPart::Counter));
        let mut doc = Document::default();
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctu,
            preset: 3,
            control: String::new(),
            value: String::new(),
            down: String::new(),
            load: String::new(),
            lower_output: false,
        });
        let original = doc.clone();
        let mut history = History::default();
        fn label_position(shape: &egui::epaint::Shape, label: &str) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.pos + text.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| label_position(shape, label))
                }
                _ => None,
            }
        }
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_properties(ui, true, "VAR Enable,Lamp : BOOL; END_VAR", history, id)
                });
            })
        };
        let mut output = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, Vec2::new(340., 900.))),
                ..Default::default()
            },
        );
        for label in ["BOOL variables", "TRUE"] {
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| label_position(&shape.shape, label))
                .expect(label);
            for pressed in [true, false] {
                let _ = render(
                    &mut doc,
                    &mut history,
                    egui::RawInput {
                        events: vec![
                            egui::Event::PointerMoved(pos),
                            egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: Default::default(),
                            },
                        ],
                        ..Default::default()
                    },
                );
            }
            output = render(&mut doc, &mut history, Default::default());
        }
        assert_eq!(doc.rungs[0].counter.as_ref().unwrap().control, "TRUE");
        assert!(doc
            .compile("Demo", "VAR Enable,Lamp : BOOL; END_VAR")
            .unwrap()
            .contains("R := TRUE"));
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.rungs[0].counter.as_ref().unwrap().control, "TRUE");
    }
    #[test]
    fn narrow_counter_inspector_does_not_expand_itself_on_each_frame() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let mut doc = Document::default();
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: "CounterReset".into(),
            value: "CountValue".into(),
            down: "CountDown".into(),
            load: "CounterLoad".into(),
            lower_output: false,
        });
        let mut history = History::default();
        for _ in 0..20 {
            let _=procerion_ui::preview::run(&ctx, egui::RawInput {screen_rect:Some(egui::Rect::from_min_size(Pos2::ZERO,Vec2::new(1200.,900.))),..Default::default()},|ctx| {
                let response=egui::Panel::right("narrow-inspector").default_size(340.).min_size(280.).show(ctx,|ui| {
                    doc.show_properties(ui,true,"VAR Enable,Lamp,CounterReset,CountDown,CounterLoad : BOOL; CountValue : INT; END_VAR",&mut history,egui::Id::unique("narrow-ladder"));
                });
                assert!(response.response.rect.width()<=350.,"inspector expanded to {}",response.response.rect.width());
            });
        }
    }
    #[test]
    fn inspector_uses_shared_selection_across_separate_panels_and_supports_undo() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let id = egui::Id::unique("split-panel-editor");
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let render = |doc: &mut Document, history: &mut History, input| {
            procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::Panel::right("test-inspector")
                    .exact_size(340.)
                    .show(ctx, |ui| {
                        doc.show_properties(
                            ui,
                            true,
                            "VAR Enable,Lamp : BOOL; END_VAR",
                            history,
                            id,
                        );
                    });
                egui::CentralPanel::default().show(ctx, |ui| {
                    doc.show_with_id(
                        ui,
                        true,
                        "VAR Enable,Lamp : BOOL; END_VAR",
                        "Demo",
                        history,
                        id,
                    );
                });
            })
        };
        fn text_rect(shape: &egui::epaint::Shape, label: &str) -> Option<egui::Rect> {
            match shape {
                egui::epaint::Shape::Text(text) if text.galley.text() == label => {
                    Some(egui::Rect::from_min_size(text.pos, text.galley.size()))
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| text_rect(shape, label))
                }
                _ => None,
            }
        }
        let output = render(
            &mut doc,
            &mut history,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    Pos2::ZERO,
                    Vec2::new(1200., 900.),
                )),
                ..Default::default()
            },
        );
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| text_rect(&shape.shape, "Enable"))
            .unwrap()
            .center()
            + Vec2::new(0., 30.);
        for pressed in [true, false] {
            render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        let output = render(&mut doc, &mut history, Default::default());
        assert_eq!(
            ctx.data_mut(
                |data| data.get_temp::<(usize, usize, Option<usize>)>(id.with("ladder-selection"))
            ),
            Some((0, 0, Some(0)))
        );
        assert_eq!(
            ctx.data_mut(|data| data.remove_temp::<bool>(id.with("ladder-open-properties"))),
            Some(true)
        );
        let properties = output
            .shapes
            .iter()
            .find_map(|shape| text_rect(&shape.shape, "Selected: network 1 · branch 1"))
            .unwrap();
        assert!(
            properties.left() > 800.,
            "properties must stay in the right panel"
        );
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
        let pos = output
            .shapes
            .iter()
            .find_map(|shape| text_rect(&shape.shape, "Normally closed"))
            .unwrap()
            .center();
        for pressed in [true, false] {
            render(
                &mut doc,
                &mut history,
                egui::RawInput {
                    events: vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                    ..Default::default()
                },
            );
        }
        assert!(doc.rungs[0].branches[0][0].normally_closed);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert!(doc.rungs[0].branches[0][0].normally_closed);
    }
    #[test]
    fn inspector_context_is_isolated_by_object_and_read_only() {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.animation_time = 0.);
        let first = egui::Id::unique("first-ladder");
        let second = egui::Id::unique("second-ladder");
        ctx.data_mut(|data| {
            data.insert_temp(
                first.with("ladder-selection"),
                (0usize, 0usize, None::<usize>),
            );
            data.insert_temp(first.with("ladder-part"), InspectorPart::Timer);
        });
        let mut doc = Document::default();
        let original = doc.clone();
        let mut history = History::default();
        let output = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                doc.show_properties(
                    ui,
                    false,
                    "VAR Enable,Lamp : BOOL; END_VAR",
                    &mut history,
                    first,
                )
            });
        });
        assert!(output
            .shapes
            .iter()
            .any(|shape| shape_has_text(&shape.shape, "Read-only target profile")));
        assert!(!output
            .shapes
            .iter()
            .any(|shape| shape_has_text(&shape.shape, "Counter before")));
        assert!(ctx
            .data_mut(|data| data.get_temp::<InspectorPart>(second.with("ladder-part")))
            .is_none());
        assert_eq!(doc, original);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn binding_targets_follow_generation_order_and_type_rules() {
        let mut doc = Document::default();
        doc.rungs[0]
            .branches
            .push(vec![contact("Enable"), contact("Missing")].into());
        let declarations = "VAR Enable,Lamp : BOOL; Wrong : INT; END_VAR";
        let report = doc.binding_report(declarations);
        assert_eq!(
            report.targets[0],
            Some(BindingTarget::Contact {
                branch: 1,
                index: 1
            })
        );
        doc.rungs[0].output = "Wrong".into();
        assert_eq!(
            doc.binding_report(declarations).targets[0],
            Some(BindingTarget::Coil)
        );
        doc.rungs[0].output = "lAmP".into();
        doc.rungs[0].branches[1][1].variable = "eNaBlE".into();
        assert!(doc.binding_report(declarations).targets[0].is_none());
        doc.rungs[0].enabled = false;
        doc.rungs[0].output = "Missing".into();
        assert!(doc.binding_report(declarations).targets[0].is_none());
    }
    #[test]
    fn all_missing_bindings_are_listed_and_marked_until_each_is_fixed() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("all-bindings");
        let mut doc = Document::default();
        doc.rungs[0].output.clear();
        doc.rungs[0].branches[0][0].variable.clear();
        let declarations = "VAR Enable,Lamp:BOOL; END_VAR";
        let issues = doc.local_issues(&ctx, id, declarations);
        assert_eq!(issues.len(), 2);
        assert!(issues
            .iter()
            .any(|issue| issue.target == Some(BindingTarget::Coil)));
        assert!(issues.iter().any(|issue| issue.target
            == Some(BindingTarget::Contact {
                branch: 0,
                index: 0
            })));
        let report = doc.binding_report(declarations);
        assert!(report.marks(0, BindingTarget::Coil));
        assert!(report.marks(
            0,
            BindingTarget::Contact {
                branch: 0,
                index: 0
            }
        ));
        doc.rungs[0].output = "Lamp".into();
        let issues = doc.local_issues(&ctx, id, declarations);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].source("Demo").contains("Contact 1"));
        doc.rungs[0].branches[0][0].variable = "Enable".into();
        assert!(doc.local_issues(&ctx, id, declarations).is_empty());
        doc.rungs[0].output.clear();
        doc.rungs[0].enabled = false;
        assert!(doc.local_issues(&ctx, id, declarations).is_empty());
    }

    #[test]
    fn network_background_click_selects_whole_network_but_children_keep_priority() {
        fn highlighted(shape: &egui::epaint::Shape, point: Pos2) -> bool {
            match shape {
                egui::epaint::Shape::Rect(rect) => {
                    rect.stroke.color == crate::theme::accent()
                        && rect.stroke.width == 2.
                        && rect.rect.width() > 500.
                        && rect.rect.height() > 100.
                        && rect.rect.contains(point)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().any(|shape| highlighted(shape, point))
                }
                _ => false,
            }
        }
        for editable in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("network-background");
            let mut doc = Document::default();
            doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
                name: "Second network".into(),
                output: "SecondCoil".into(),
                branches: vec![vec![contact("SecondContact")].into()],
                ..Default::default()
            });
            let original = doc.clone();
            let mut history = History::default();
            let render = |doc: &mut Document, history: &mut History, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(1600., 1200.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            doc.show_with_id(
                                ui,
                                editable,
                                "VAR Enable,Lamp,SecondContact,SecondCoil:BOOL; END_VAR",
                                "Demo",
                                history,
                                id,
                            )
                        });
                    },
                )
            };
            let _ = render(&mut doc, &mut history, vec![]);
            let output = render(&mut doc, &mut history, vec![]);
            let find = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|shape| polished_position(&shape.shape, label))
                    .unwrap()
            };
            let label = find("SecondContact");
            let coil = find("SecondCoil");
            let event = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            for (point, expected, part) in [
                (
                    label + Vec2::new(85., 65.),
                    (1, 0, None),
                    InspectorPart::Network,
                ),
                (
                    label + Vec2::new(0., 30.),
                    (1, 0, Some(0)),
                    InspectorPart::Contact,
                ),
                (coil + Vec2::new(0., 30.), (1, 0, None), InspectorPart::Coil),
            ] {
                for pressed in [true, false] {
                    let _ = render(
                        &mut doc,
                        &mut history,
                        vec![egui::Event::PointerMoved(point), event(point, pressed)],
                    );
                }
                let output = render(&mut doc, &mut history, vec![]);
                assert_eq!(
                    ctx.data_mut(
                        |data| data.get_temp::<LadderSelection>(id.with("ladder-selection"))
                    ),
                    Some(expected)
                );
                assert_eq!(
                    ctx.data_mut(|data| data.get_temp::<InspectorPart>(id.with("ladder-part"))),
                    Some(part)
                );
                assert!(
                    output
                        .shapes
                        .iter()
                        .any(|shape| highlighted(&shape.shape, label)),
                    "whole network border for {part:?}"
                );
            }
            assert_eq!(doc, original);
            assert!(!history.can_undo(&doc));
        }
    }

    #[test]
    fn local_message_navigation_selects_contact_coil_and_refuses_fixed_issue() {
        for contact_error in [true, false] {
            let ctx = egui::Context::default();
            let id = egui::Id::unique("message-target");
            let mut doc = Document::default();
            doc.rungs[0]
                .branches
                .push(vec![contact("Enable"), contact("Missing")].into());
            if !contact_error {
                doc.rungs[0].output = "MissingCoil".into();
            }
            let declarations = "VAR Enable,Lamp:BOOL; END_VAR";
            let issue = doc.local_issues(&ctx, id, declarations).remove(0);
            let original = doc.clone();
            assert!(doc.reveal_local_issue(&ctx, id, declarations, &issue));
            assert_eq!(
                ctx.data_mut(|data| data.get_temp::<LadderSelection>(id.with("ladder-selection"))),
                Some(if contact_error {
                    (0, 1, Some(1))
                } else {
                    (0, 0, None)
                })
            );
            assert_eq!(doc, original);
            doc.rungs[0].branches[1][1].variable = "Enable".into();
            doc.rungs[0].output = "Lamp".into();
            assert!(!doc.reveal_local_issue(&ctx, id, declarations, &issue));
        }
    }

    #[test]
    fn local_binding_report_lists_each_enabled_network_without_changing_it() {
        let mut doc = Document::default();
        doc.rungs[0].branches[0][0].variable = "MissingContact".into();
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            output: "WrongType".into(),
            ..Default::default()
        });
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            enabled: false,
            output: "MissingDisabled".into(),
            ..Default::default()
        });
        let original = doc.clone();
        let report = doc.binding_report("VAR Enable,Lamp : BOOL; WrongType : INT; END_VAR");
        assert!(report.global.is_none());
        assert!(report.networks[0]
            .as_ref()
            .unwrap()
            .contains("Network 1: 'MissingContact'"));
        assert!(report.networks[1]
            .as_ref()
            .unwrap()
            .contains("Network 2: 'WrongType'"));
        assert!(report.networks[2].is_none());
        assert_eq!(doc, original);
    }
    #[test]
    fn local_binding_report_separates_shared_errors_and_checks_counter_bindings() {
        let mut doc = Document::default();
        let report = doc.binding_report("VAR ProcerionLdState_Reserved : BOOL; END_VAR");
        assert!(report.global.unwrap().contains("reserved"));
        assert!(report.networks.iter().all(Option::is_none));
        doc.rungs[0].counter = Some(Counter {
            kind: CounterKind::Ctud,
            preset: 3,
            control: String::new(),
            down: "WrongType".into(),
            load: String::new(),
            value: String::new(),
            lower_output: false,
        });
        let report = doc.binding_report("VAR Enable,Lamp : BOOL; WrongType : INT; END_VAR");
        assert!(report.global.is_none());
        assert!(report.networks[0].as_ref().unwrap().contains("WrongType"));
        assert_eq!(report.targets[0], Some(BindingTarget::Counter));
        doc.rungs[0].counter.as_mut().unwrap().down = "TRUE".into();
        assert!(doc
            .binding_report("VAR Enable,Lamp : BOOL; END_VAR")
            .networks[0]
            .is_none());
        doc.rungs[0].branches.clear();
        assert!(doc
            .binding_report("VAR Enable,Lamp : BOOL; END_VAR")
            .global
            .is_some());
    }
    #[test]
    fn binding_cache_reuses_report_and_invalidates_on_declarations_and_diagram() {
        let mut cache = BindingCache::default();
        let mut doc = Document::default();
        let declarations = "VAR Enable,Lamp : BOOL; END_VAR";
        assert!(cache.refresh(&doc, declarations));
        assert!(!cache.refresh(&doc, declarations));
        assert!(cache.report.networks[0].is_none());
        assert!(cache.refresh(&doc, "VAR Lamp : BOOL; END_VAR"));
        assert!(cache.report.networks[0].is_some());
        assert!(cache.refresh(&doc, declarations));
        doc.rungs[0].output = "Missing".into();
        assert!(cache.refresh(&doc, declarations));
        assert!(cache.report.networks[0]
            .as_ref()
            .unwrap()
            .contains("Missing"));
        doc.rungs[0].enabled = false;
        assert!(cache.refresh(&doc, declarations));
        assert!(cache.report.networks[0].is_none());
        assert!(!cache.refresh(&doc, declarations));
    }
    #[test]
    fn branch_copy_move_delete_keep_contacts_and_independent_edge_state() {
        let mut doc = Document::default();
        doc.rungs[0].branches[0][0].edge = Edge::Rising;
        doc.rungs[0].branches.push(vec![contact("Stop")].into());
        let original = doc.clone();
        let mut history = History::default();
        assert_eq!(doc.edit_branch(0, 0, BranchCommand::Duplicate), Some(1));
        assert_eq!(doc.rungs[0].branches[0], doc.rungs[0].branches[1]);
        let duplicated = doc.clone();
        history.observe(original.clone(), &doc, None);
        let source = doc
            .compile("Demo", "VAR Enable,Stop,Lamp : BOOL; END_VAR")
            .unwrap();
        assert!(source.contains("ProcerionLdState_N1_B1_C1_Previous"));
        assert!(source.contains("ProcerionLdState_N1_B2_C1_Previous"));
        assert_eq!(doc.edit_branch(0, 1, BranchCommand::Move(1)), Some(2));
        assert_eq!(doc.rungs[0].branches[1][0].variable, "Stop");
        let moved = doc.clone();
        history.observe(duplicated.clone(), &doc, None);
        assert_eq!(doc.edit_branch(0, 2, BranchCommand::Delete), Some(1));
        history.observe(moved.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, moved);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, duplicated);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc, duplicated);
        let encoded = toml::to_string(&doc).unwrap();
        assert_eq!(toml::from_str::<Document>(&encoded).unwrap(), doc);
    }
    #[test]
    fn branch_commands_enforce_limits_and_leave_invalid_targets_unchanged() {
        let mut doc = Document::default();
        let original = doc.clone();
        for (network, index, command) in [
            (0, 0, BranchCommand::Delete),
            (0, 0, BranchCommand::Move(-1)),
            (0, 0, BranchCommand::Move(1)),
            (0, 99, BranchCommand::Duplicate),
            (99, 0, BranchCommand::Delete),
        ] {
            assert!(doc.edit_branch(network, index, command).is_none());
            assert_eq!(doc, original);
        }
        doc.rungs[0]
            .branches
            .resize(16, vec![contact("Enable")].into());
        let full = doc.clone();
        assert!(doc.edit_branch(0, 0, BranchCommand::Duplicate).is_none());
        assert_eq!(doc, full);
        assert_eq!(doc.edit_branch(0, 15, BranchCommand::Delete), Some(14));
        doc.rungs[0].branches[0].clear();
        assert_eq!(doc.edit_branch(0, 0, BranchCommand::Duplicate), Some(1));
        assert!(doc.rungs[0].branches[1].is_empty());
        assert!(doc
            .compile("Demo", "VAR Enable,Lamp : BOOL; END_VAR")
            .unwrap()
            .contains("TRUE OR TRUE"));
    }
    #[test]
    fn duplicate_contact_preserves_type_and_limits_and_undo() {
        let mut doc = Document::default();
        doc.rungs[0].branches[0][0].edge = Edge::Falling;
        let original = doc.clone();
        assert_eq!(
            doc.edit_contact(0, 0, 0, ContactCommand::Duplicate),
            Some(Some(1))
        );
        assert_eq!(doc.rungs[0].branches[0][0], doc.rungs[0].branches[0][1]);
        let mut history = History::default();
        history.observe(original.clone(), &doc, None);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc.rungs[0].branches[0].len(), 2);
        doc.rungs[0].branches[0].resize(32, contact("Enable"));
        let full = doc.clone();
        assert!(doc
            .edit_contact(0, 0, 0, ContactCommand::Duplicate)
            .is_none());
        assert_eq!(doc, full);
        assert!(doc
            .edit_contact(0, 0, 99, ContactCommand::Duplicate)
            .is_none());
    }
    #[test]
    fn contact_shortcuts_move_select_and_obey_edit_guards() {
        for (key, modifiers, editable, popup, focused, expected_index, expected_len) in [
            (
                egui::Key::D,
                egui::Modifiers::COMMAND,
                true,
                false,
                false,
                2,
                3,
            ),
            (
                egui::Key::D,
                egui::Modifiers::COMMAND,
                false,
                false,
                false,
                1,
                2,
            ),
            (
                egui::Key::D,
                egui::Modifiers::COMMAND,
                true,
                true,
                false,
                1,
                2,
            ),
            (
                egui::Key::D,
                egui::Modifiers::COMMAND,
                true,
                false,
                true,
                1,
                2,
            ),
            (
                egui::Key::ArrowLeft,
                egui::Modifiers::ALT,
                true,
                false,
                false,
                0,
                2,
            ),
            (
                egui::Key::ArrowRight,
                egui::Modifiers::ALT,
                true,
                false,
                false,
                1,
                2,
            ),
            (
                egui::Key::ArrowLeft,
                egui::Modifiers::ALT,
                false,
                false,
                false,
                1,
                2,
            ),
            (
                egui::Key::ArrowLeft,
                egui::Modifiers::ALT,
                true,
                true,
                false,
                1,
                2,
            ),
            (
                egui::Key::ArrowLeft,
                egui::Modifiers::ALT,
                true,
                false,
                true,
                1,
                2,
            ),
        ] {
            let ctx = egui::Context::default();
            let mut doc = Document::default();
            doc.rungs[0].branches[0].push(contact("Stop"));
            let original = doc.clone();
            let mut history = History::default();
            let mut field = String::new();
            let mut selected_id = egui::Id::NULL;
            for phase in 0..2 {
                let events = if phase == 1 {
                        vec![egui::Event::Key {
                            key,
                            physical_key: None,
                            pressed: true,
                            repeat: false,
                            modifiers,
                        }]
                    } else {
                        vec![]
                    };
                let input = egui::RawInput {
                    events: procerion_ui::preview::held(modifiers, events),
                    ..Default::default()
                };
                let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        selected_id = ui.scope_id().with("ladder-selection");
                        if phase == 0 {
                            ui.ctx().data_mut(|data| {
                                data.insert_temp(selected_id, (0usize, 0usize, Some(1usize)))
                            });
                        }
                        if focused {
                            let response = ui.add(crate::theme::field(&mut field));
                            if phase == 0 {
                                response.request_focus();
                            }
                        }
                        if popup {
                            egui::Popup::open_id(ui.ctx(), egui::Id::unique("test-popup"));
                        }
                        doc.show(
                            ui,
                            editable,
                            "VAR Enable,Stop,Lamp : BOOL; END_VAR",
                            "Demo",
                            &mut history,
                        );
                    });
                });
            }
            assert_eq!(
                doc.rungs[0].branches[0].len(),
                expected_len,
                "{key:?} editable={editable} popup={popup} focused={focused}"
            );
            let selection = ctx
                .data_mut(|data| data.get_temp::<(usize, usize, Option<usize>)>(selected_id))
                .unwrap();
            assert_eq!(selection.2, Some(expected_index));
            if expected_index == 0 {
                assert_eq!(doc.rungs[0].branches[0][0].variable, "Stop");
            }
            let changed = doc != original;
            assert_eq!(history.can_undo(&doc), changed);
            if changed {
                assert!(history.undo(&mut doc));
                assert_eq!(doc, original);
            }
        }
    }
    #[test]
    fn delete_shortcut_obeys_read_only_and_popup_guards() {
        for (editable, popup, should_delete) in [
            (true, false, true),
            (false, false, false),
            (true, true, false),
        ] {
            let ctx = egui::Context::default();
            let mut doc = Document::default();
            let mut history = History::default();
            let input = egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Delete,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            };
            if popup {
                egui::Popup::open_id(&ctx, egui::Id::unique("other-popup"));
            }
            let _ = procerion_ui::preview::run(&ctx, input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(
                            ui.scope_id().with("ladder-selection"),
                            (0usize, 0usize, Some(0usize)),
                        )
                    });
                    doc.show(
                        ui,
                        editable,
                        "VAR Enable, Lamp : BOOL; END_VAR",
                        "Demo",
                        &mut history,
                    );
                });
            });
            assert_eq!(doc.rungs[0].branches[0].is_empty(), should_delete);
            assert_eq!(history.can_undo(&doc), should_delete);
        }
    }
    #[test]
    fn insert_and_move_keep_contact_selection_and_enforce_boundaries() {
        let mut branch = Branch::from(vec![contact("A"), contact("B")]);
        assert_eq!(
            branch.insert_contact(Some(1), true, contact("Before")),
            Some(1)
        );
        assert_eq!(
            branch.insert_contact(Some(1), false, contact("After")),
            Some(2)
        );
        assert_eq!(
            branch
                .iter()
                .map(|contact| contact.variable.as_str())
                .collect::<Vec<_>>(),
            vec!["A", "Before", "After", "B"]
        );
        assert_eq!(branch.move_contact(2, -1), Some(1));
        assert_eq!(branch[1].variable, "After");
        let before = branch.clone();
        assert!(branch.move_contact(0, -1).is_none());
        assert!(branch.move_contact(3, 1).is_none());
        assert!(branch
            .insert_contact(Some(99), true, contact("Invalid"))
            .is_none());
        assert_eq!(branch, before);
        while branch.len() < 32 {
            branch.insert_contact(None, false, contact("Limit"));
        }
        assert!(branch
            .insert_contact(None, false, contact("Too many"))
            .is_none());
        assert_eq!(branch.len(), 32);
    }
    #[test]
    fn duplicate_network_is_independent_roundtrips_and_undo_restores_original() {
        let mut doc = Document::default();
        doc.rungs[0].name = "Nettverk æøå".repeat(9);
        while doc.rungs[0].name.len() > 128 {
            doc.rungs[0].name.pop();
        }
        doc.rungs[0].coil = Coil::Set;
        doc.rungs[0].branches.push(
            vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Other".into(),
                normally_closed: true,
                edge: Default::default(),
            }]
            .into(),
        );
        let before = doc.clone();
        let mut history = History::default();
        assert_eq!(doc.duplicate_network(0), Some(1));
        assert_eq!(doc.rungs[1].branches, doc.rungs[0].branches);
        assert_eq!(doc.rungs[1].output, doc.rungs[0].output);
        assert_eq!(doc.rungs[1].coil, Coil::Set);
        assert!(doc.rungs[1].name.len() <= 128);
        assert!(doc.validate().is_ok());
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
        history.observe(before.clone(), &doc, None);
        let duplicated = doc.clone();
        assert!(history.undo(&mut doc));
        assert_eq!(doc, before);
        assert!(history.redo(&mut doc));
        assert_eq!(doc, duplicated);
        doc.rungs[1].branches[0][0].variable = "Changed".into();
        assert_ne!(
            doc.rungs[0].branches[0][0].variable,
            doc.rungs[1].branches[0][0].variable
        );
        while doc.rungs.len() < 128 {
            doc.rungs.push(Rung::default());
        }
        assert!(doc.duplicate_network(0).is_none());
        assert_eq!(doc.rungs.len(), 128);
    }
    #[test]
    fn history_restores_contacts_branches_and_network_order_and_discards_redo_on_edit() {
        let mut history = History::default();
        let mut doc = Document::default();
        let original = doc.clone();
        doc.rungs[0].branches[0][0].normally_closed = true;
        history.observe(original.clone(), &doc, None);
        let contact_edit = doc.clone();
        doc.rungs[0].branches.push(Vec::<Contact>::new().into());
        doc.rungs.push(Rung { uid: String::new(), label: String::new(), coils: Vec::new(),
            name: "Second".into(),
            ..Default::default()
        });
        doc.rungs.swap(0, 1);
        history.observe(contact_edit.clone(), &doc, None);
        let structural_edit = doc.clone();
        assert!(history.undo(&mut doc));
        assert_eq!(doc, contact_edit);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        assert!(history.redo(&mut doc));
        assert_eq!(doc, contact_edit);
        assert!(history.redo(&mut doc));
        assert_eq!(doc, structural_edit);
        assert!(history.undo(&mut doc));
        let before = doc.clone();
        doc.rungs[0].coil = Coil::Set;
        history.observe(before, &doc, None);
        assert!(!history.redo(&mut doc));
    }
    #[test]
    fn history_groups_typing_ignores_navigation_and_drops_reverted_edits() {
        let mut history = History::default();
        let mut doc = Document::default();
        let original = doc.clone();
        let focus = Some(egui::Id::unique("name"));
        let before = doc.clone();
        doc.rungs[0].name = "N".into();
        history.observe(before, &doc, focus);
        let before = doc.clone();
        doc.rungs[0].name = "New name".into();
        history.observe(before, &doc, focus);
        history.observe(doc.clone(), &doc, None);
        assert_eq!(history.undo.len(), 1);
        assert!(history.undo(&mut doc));
        assert_eq!(doc, original);
        history.observe(doc.clone(), &doc, None);
        assert!(history.undo.is_empty());
        assert!(history.redo(&mut doc));
        let mut history = History::default();
        let original = doc.clone();
        let before = doc.clone();
        doc.rungs[0].name = "Temporary".into();
        history.observe(before, &doc, focus);
        let before = doc.clone();
        doc = original.clone();
        history.observe(before, &doc, focus);
        history.observe(doc.clone(), &doc, None);
        assert!(!history.can_undo(&doc));
    }
    #[test]
    fn history_is_bounded_and_new_editors_have_no_old_history() {
        let mut history = History::default();
        let mut doc = Document::default();
        for index in 0..50 {
            let before = doc.clone();
            doc.rungs[0].name = format!("Network {index}");
            history.observe(before, &doc, None);
        }
        assert_eq!(history.undo.len(), 32);
        let mut count = 0;
        while history.undo(&mut doc) {
            count += 1;
        }
        assert_eq!(count, 32);
        assert!(!History::default().can_undo(&doc));
    }
    #[test]
    fn editor_renders_without_mutating_read_only_document() {
        let ctx = egui::Context::default();
        let mut doc = Document::default();
        let before = doc.clone();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                doc.show(
                    ui,
                    false,
                    "VAR Enable, Lamp : BOOL; END_VAR",
                    "Demo",
                    &mut History::default(),
                )
            });
        });
        assert_eq!(doc, before);
        doc.rungs[0].branches[0].clear();
        doc.rungs[0].coil = Coil::Negated;
        assert!(doc
            .compile("Demo", "VAR Enable, Lamp : BOOL; END_VAR")
            .unwrap()
            .contains("Lamp := ((TRUE) = FALSE);"));
    }
    #[test]
    fn series_parallel_negation_and_coils_generate_ordered_st() {
        let mut doc = Document::default();
        doc.rungs[0].branches[0].push(Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
            variable: "Stop".into(),
            normally_closed: true,
            edge: Default::default(),
        });
        doc.rungs[0].branches.push(
            vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Hold".into(),
                normally_closed: false,
                edge: Default::default(),
            }]
            .into(),
        );
        let declarations = "VAR Enable, Stop, Hold, Lamp : BOOL; END_VAR";
        let st = doc.compile("Motor", declarations).unwrap();
        assert!(st.contains("Lamp := ((Enable AND NOT Stop) OR (Hold));"));
        doc.rungs[0].coil = Coil::Set;
        assert!(doc
            .compile("Motor", declarations)
            .unwrap()
            .contains("THEN Lamp := TRUE; END_IF;"));
        doc.rungs[0].coil = Coil::Reset;
        assert!(doc
            .compile("Motor", declarations)
            .unwrap()
            .contains("THEN Lamp := FALSE; END_IF;"));
        assert_eq!(
            toml::from_str::<Document>(&toml::to_string(&doc).unwrap()).unwrap(),
            doc
        );
    }
    #[test]
    fn invalid_symbols_and_empty_branch_sets_are_rejected() {
        let mut doc = Document::default();
        assert!(doc
            .compile("Motor", "VAR Enable : INT; Lamp : BOOL; END_VAR")
            .is_err());
        doc.rungs[0].branches.clear();
        assert!(doc.validate().is_err());
    }
    #[test]
    fn initial_pulse_contacts_preserve_schema_history_and_clipboard() {
        let mut doc = Document::default();
        doc.rungs[0].output = "Lamp".into();
        doc.rungs[0].branches = vec![vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(), variable:"A".into(),normally_closed:false,edge:Edge::FallingInitialPulse }].into()];
        assert!(doc.validate().is_err()); doc.upgrade_schema(); assert_eq!(doc.schema_version,9);
        let decl = "VAR A,Lamp:BOOL; END_VAR";
        assert!(doc.compile("Pulse",decl).unwrap().contains("_Previous : BOOL := TRUE;"));
        let restored: Document = toml::from_str(&toml::to_string(&doc).unwrap()).unwrap(); assert_eq!(restored,doc);
        let clipboard = doc.copy_network(0).unwrap(); let mut pasted = Document::default(); pasted.paste_network(Some(0),&clipboard).unwrap();
        assert_eq!(pasted.schema_version,9); assert_eq!(pasted.rungs[1].branches[0][0].edge,Edge::FallingInitialPulse);
        let mut old = doc.clone(); old.rungs[0].branches[0][0].edge = Edge::Falling; old.schema_version = 7;
        assert!(old.compile("Ordinary",decl).unwrap().contains("_Previous : BOOL := FALSE;"));
        doc.schema_version = 8; assert!(doc.validate().is_err());
    }

}
