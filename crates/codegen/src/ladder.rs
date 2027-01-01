//! The Ladder model and the Structured Text made from it: ordered Boolean rungs, parallel
//! branches (nested ones too), coils, timers, counters, comparisons and function block boxes
//! (moved from Studio's ladder.rs in Studio 0.999.261; the editor stays in Studio).
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Edge {
    #[default]
    Level,
    Rising,
    Falling,
    FallingInitialPulse,
}
impl Edge {
    pub fn is_level(&self) -> bool {
        *self == Self::Level
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Contact {
    /// Empty when a timer, a counter or a function block stands here.
    #[serde(default)]
    pub variable: String,
    pub normally_closed: bool,
    #[serde(default, skip_serializing_if = "Edge::is_level")]
    pub edge: Edge,
    /// How many of the contacts after this one its parallel branches also go round (schema 12).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub bridges: usize,
    /// A timer in the contact's place: the power from the left is its IN, and Q goes on to the
    /// right (schema 15). Only in a network's own branches, not inside a nested connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<Timer>,
    /// A counter in the contact's place: the power from the left is its CU (CD for CTD), and its
    /// output goes on to the right (schema 16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter: Option<Counter>,
    /// A function block or a function of the project in the contact's place (schema 16).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<Box<crate::ladder_blocks::LdBlock>>,
    /// Series branches in parallel with this contact and the `bridges` contacts after it: a
    /// nested parallel connection (IEC 61131-3 table 73; schema 12). Last, for TOML.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parallel: Vec<Branch>,
}
pub fn is_zero(value: &usize) -> bool {
    *value == 0
}
/// The most branches in one nested parallel connection.
pub const MAX_NESTED_BRANCHES: usize = 8;
/// The deepest nesting of parallel connections inside a network's branch.
pub const MAX_NESTING: usize = 4;
impl Contact {
    /// A level contact on a variable.
    pub fn on(variable: &str, normally_closed: bool) -> Self {
        Self { variable: variable.into(), normally_closed, ..Self::default() }
    }
    /// A timer standing in a branch.
    pub fn of_timer(kind: TimerKind) -> Self {
        Self { timer: Some(Timer { kind, preset_ms: 1000, elapsed: String::new() }), ..Self::default() }
    }
    /// A counter standing in a branch.
    pub fn of_counter(kind: CounterKind) -> Self {
        Self { counter: Some(Counter { kind, preset: 10, control: String::new(), value: String::new(), down: String::new(), load: String::new(), lower_output: false }), ..Self::default() }
    }
    /// A function block standing in a branch.
    pub fn of_block(block: crate::ladder_blocks::LdBlock) -> Self {
        Self { block: Some(Box::new(block)), ..Self::default() }
    }
    /// Whether a timer, a counter or a function block stands here, and not a contact.
    pub fn is_box(&self) -> bool {
        self.timer.is_some() || self.counter.is_some() || self.block.is_some()
    }
    /// What it is called in lists and drawings: its variable, or the box and its value.
    pub fn caption(&self) -> String {
        if let Some(timer) = &self.timer {
            format!("{} {} ms", timer.kind.label(), timer.preset_ms)
        } else if let Some(counter) = &self.counter {
            format!("{} PV {}", counter.kind.label(), counter.preset)
        } else if let Some(block) = &self.block {
            block.type_name.trim().to_owned()
        } else {
            self.variable.clone()
        }
    }
    /// The same with everything set on the box, for reports and searches.
    pub fn summary(&self) -> String {
        match (&self.counter, &self.block) {
            (Some(counter), _) => counter.summary(),
            (_, Some(block)) => block.summary(),
            _ => self.caption(),
        }
    }
    /// What the box at this place shows online, relative to the program.
    pub fn online_path(&self, network: usize, branch: usize, at: usize) -> Option<String> {
        if self.timer.is_some() {
            Some(format!("{}.ET", branch_timer_name(network, branch, at)))
        } else if self.counter.is_some() {
            Some(format!("{}.CV", branch_counter_name(network, branch, at)))
        } else {
            let block = self.block.as_deref()?;
            block.power_out_of(branch_block_name(network, branch, at, block))
        }
    }
    /// The contacts in this contact's parallel branches, at every depth, with where each sits
    /// below it (for messages), e.g. "parallel 1, contact 2".
    pub fn nested(&self) -> Vec<(String, &Contact)> {
        let mut found = Vec::new();
        for (number, branch) in self.parallel.iter().enumerate() {
            for (index, contact) in branch.iter().enumerate() {
                let place = procerion_i18n::format("parallel {}, contact {}", &[&(number + 1).to_string(), &(index + 1).to_string()]);
                found.push((place.clone(), contact));
                found.extend(contact.nested().into_iter().map(|(below, inner)| (format!("{place}, {below}"), inner)));
            }
        }
        found
    }
    /// This contact's variable and those of its nested contacts, with where each sits ("" for
    /// this contact).
    pub fn variables_mut(&mut self) -> Vec<(String, &mut String)> {
        let Contact { variable, parallel, .. } = self;
        let mut found = vec![(String::new(), variable)];
        for (number, branch) in parallel.iter_mut().enumerate() {
            for (index, contact) in branch.iter_mut().enumerate() {
                let place = procerion_i18n::format("parallel {}, contact {}", &[&(number + 1).to_string(), &(index + 1).to_string()]);
                for (below, value) in contact.variables_mut() {
                    found.push((if below.is_empty() { place.clone() } else { format!("{place}, {below}") }, value));
                }
            }
        }
        found
    }
    /// The parallel branches as text, e.g. "B AND NOT C OR D".
    pub fn parallel_text(&self) -> String {
        self.parallel
            .iter()
            .map(|branch| {
                branch
                    .iter()
                    .map(|contact| {
                        let mut text = match contact.edge {
                            Edge::Level if contact.normally_closed => format!("NOT {}", contact.variable),
                            Edge::Level => contact.variable.clone(),
                            Edge::Rising => format!("P {}", contact.variable),
                            Edge::Falling => format!("N {}", contact.variable),
                            Edge::FallingInitialPulse => format!("N* {}", contact.variable),
                        };
                        if !contact.parallel.is_empty() {
                            text = format!("({text} OR {})", contact.parallel_text());
                        }
                        text
                    })
                    .collect::<Vec<_>>()
                    .join(" AND ")
            })
            .collect::<Vec<_>>()
            .join(" OR ")
    }
    /// Calls `visit` for every contact in this contact's parallel branches, at every depth.
    pub fn for_each_nested_mut(&mut self, visit: &mut dyn FnMut(&str, &mut Contact) -> Result<(), String>) -> Result<(), String> {
        for (number, branch) in self.parallel.iter_mut().enumerate() {
            for (index, contact) in branch.iter_mut().enumerate() {
                let place = procerion_i18n::format("parallel {}, contact {}", &[&(number + 1).to_string(), &(index + 1).to_string()]);
                visit(&place, contact)?;
                contact.for_each_nested_mut(&mut |below, inner| visit(&format!("{place}, {below}"), inner))?;
            }
        }
        Ok(())
    }
}
/// Checks the nested parallel connections of a series of contacts.
pub fn check_nesting(contacts: &[Contact], depth: usize) -> Result<(), String> {
    for (index, contact) in contacts.iter().enumerate() {
        if contact.is_box() {
            if depth > 0 || !contact.parallel.is_empty() || contacts[..index].iter().enumerate().any(|(at, around)| !around.parallel.is_empty() && at + around.bridges >= index) {
                return Err(procerion_i18n::tr("A timer, counter or function block stands in a branch of the network, not inside a parallel connection in it. Give it a branch of its own.").into());
            }
            let boxes = [contact.timer.is_some(), contact.counter.is_some(), contact.block.is_some()].into_iter().filter(|there| *there).count();
            if boxes > 1 || !contact.variable.is_empty() || contact.normally_closed || contact.edge != Edge::Level {
                return Err(procerion_i18n::tr("One place in a branch holds a contact, a timer, a counter or a function block, not more than one.").into());
            }
            if contact.timer.as_ref().is_some_and(|timer| !(1..=3_600_000).contains(&timer.preset_ms) || !timer.elapsed.is_empty()) {
                return Err(procerion_i18n::tr("A timer in a branch has a time of 1..3600000 ms.").into());
            }
            if contact.counter.as_ref().is_some_and(|counter| !counter.fits()) {
                return Err(procerion_i18n::tr("A counter in a branch has a preset of 1..32767 and bindings of at most 128 characters.").into());
            }
            if contact.block.as_ref().is_some_and(|block| !block_fits(block)) {
                return Err(procerion_i18n::tr("A function block box has at most 64 pin values of at most 256 characters.").into());
            }
        }
        if contact.parallel.is_empty() {
            if contact.bridges != 0 {
                return Err(procerion_i18n::tr("Only a contact with parallel branches can go round the contacts after it.").into());
            }
            continue;
        }
        if depth >= MAX_NESTING || contact.parallel.len() > MAX_NESTED_BRANCHES {
            return Err(procerion_i18n::format("Parallel connections nest at most {} deep, with at most {} branches each.", &[&MAX_NESTING.to_string(), &MAX_NESTED_BRANCHES.to_string()]));
        }
        let end = index + contact.bridges;
        if end >= contacts.len() {
            return Err(procerion_i18n::tr("A parallel connection goes round more contacts than follow it.").into());
        }
        if contacts[index + 1..=end].iter().enumerate().any(|(offset, inner)| index + 1 + offset + inner.bridges > end && !inner.parallel.is_empty()) {
            return Err(procerion_i18n::tr("Parallel connections must lie inside each other, not overlap.").into());
        }
        for branch in &contact.parallel {
            if branch.is_empty() || branch.len() > 32 {
                return Err(procerion_i18n::tr("A parallel branch has 1–32 contacts.").into());
            }
            check_nesting(branch, depth + 1)?;
        }
    }
    Ok(())
}
/// Every contact of a series, nested ones included.
pub fn all_contacts<'a>(contacts: &'a [Contact], found: &mut Vec<&'a Contact>) {
    for contact in contacts {
        found.push(contact);
        for branch in &contact.parallel {
            all_contacts(branch, found);
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Branch {
    pub contacts: Vec<Contact>,
}
impl Branch {
    pub fn insert_contact(
        &mut self,
        selected: Option<usize>,
        before: bool,
        contact: Contact,
    ) -> Option<usize> {
        if self.len() >= 32 {
            return None;
        }
        let index = match selected {
            Some(index) if index < self.len() => index + usize::from(!before),
            Some(_) => return None,
            None => self.len(),
        };
        self.contacts.insert(index, contact);
        Some(index)
    }
    pub fn move_contact(&mut self, index: usize, delta: isize) -> Option<usize> {
        let target = index.checked_add_signed(delta)?;
        if index >= self.len() || target >= self.len() {
            return None;
        }
        self.contacts.swap(index, target);
        Some(target)
    }
}
impl From<Vec<Contact>> for Branch {
    fn from(contacts: Vec<Contact>) -> Self {
        Self { contacts }
    }
}
impl std::ops::Deref for Branch {
    type Target = Vec<Contact>;
    fn deref(&self) -> &Self::Target {
        &self.contacts
    }
}
impl std::ops::DerefMut for Branch {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.contacts
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Coil {
    Normal,
    Negated,
    Set,
    Reset,
    /// TRUE for one scan when the power flow turns on (IEC 61131-3 table 75, P; schema 10).
    Rising,
    /// TRUE for one scan when the power flow turns off (N).
    Falling,
    /// Jumps over the networks down to the one labelled `output` (table 72; forward only).
    Jump,
    /// Skips the rest of the program in this scan (table 72).
    Return,
}
impl Coil {
    pub const ALL: [Coil; 8] = [Coil::Normal, Coil::Negated, Coil::Set, Coil::Reset, Coil::Rising, Coil::Falling, Coil::Jump, Coil::Return];
    /// Writes a BOOL variable (not a jump or a return).
    pub fn writes(self) -> bool {
        !matches!(self, Coil::Jump | Coil::Return)
    }
    /// The mark in the coil and the name in the menus.
    pub fn mark(self) -> &'static str {
        match self {
            Coil::Normal => "",
            Coil::Negated => "/",
            Coil::Set => "S",
            Coil::Reset => "R",
            Coil::Rising => "P",
            Coil::Falling => "N",
            Coil::Jump => ">>",
            Coil::Return => "RET",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Coil::Normal => "Normal",
            Coil::Negated => "Negated",
            Coil::Set => "Set",
            Coil::Reset => "Reset",
            Coil::Rising => "Rising edge (P)",
            Coil::Falling => "Falling edge (N)",
            Coil::Jump => "Jump",
            Coil::Return => "Return",
        }
    }
    pub fn needs_schema_10(self) -> bool {
        matches!(self, Coil::Rising | Coil::Falling | Coil::Jump | Coil::Return)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum TimerKind {
    Ton,
    Tof,
    Tp,
}
impl TimerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ton => "TON",
            Self::Tof => "TOF",
            Self::Tp => "TP",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timer {
    pub kind: TimerKind,
    pub preset_ms: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub elapsed: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum CounterKind {
    Ctu,
    Ctd,
    Ctud,
}
impl CounterKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ctu => "CTU",
            Self::Ctd => "CTD",
            Self::Ctud => "CTUD",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counter {
    pub kind: CounterKind,
    pub preset: u16,
    pub control: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub down: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub load: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub lower_output: bool,
}
impl Counter {
    pub fn output(&self) -> &'static str {
        if self.kind == CounterKind::Ctud {
            if self.lower_output {
                "QD"
            } else {
                "QU"
            }
        } else {
            "Q"
        }
    }
    /// The pin the power goes to.
    pub fn input(&self) -> &'static str {
        if self.kind == CounterKind::Ctd { "CD" } else { "CU" }
    }
    /// The name of `control`: R, or LD for a CTD.
    pub fn control_label(&self) -> &'static str {
        if self.kind == CounterKind::Ctd { "LD" } else { "R" }
    }
    /// Whether its preset and bindings are ones a counter can have.
    pub fn fits(&self) -> bool {
        (1..=32767).contains(&self.preset)
            && [&self.control, &self.value, &self.down, &self.load].iter().all(|value| value.len() <= 128)
            && (self.kind == CounterKind::Ctud || (self.down.is_empty() && self.load.is_empty() && !self.lower_output))
    }
    /// The bound pins with their variables, as a box shows them.
    pub fn lines(&self) -> Vec<(&'static str, &str)> {
        [("CD", &self.down), (self.control_label(), &self.control), ("LD", &self.load), ("CV", &self.value)]
            .into_iter()
            .map(|(pin, value)| (pin, value.trim()))
            .filter(|(_, value)| !value.is_empty())
            .collect()
    }
    /// One line about it: `CTU PV 10 · R: Reset · CV → Count`.
    pub fn summary(&self) -> String {
        let mut text = format!("{} PV {}", self.kind.label(), self.preset);
        for (pin, value) in self.lines() {
            text.push_str(&if pin == "CV" { format!(" · CV → {value}") } else { format!(" · {pin}: {value}") });
        }
        text
    }
    /// The call of `instance` with `condition` as its count input, and its output.
    fn statements(&self, instance: &str, condition: &str, variables: &std::collections::BTreeMap<String, String>) -> Result<(String, String), String> {
        let bool_input = |name: &str| -> Result<String, String> {
            let name = name.trim();
            if name.is_empty() || name.eq_ignore_ascii_case("FALSE") {
                Ok("FALSE".into())
            } else if name.eq_ignore_ascii_case("TRUE") {
                Ok("TRUE".into())
            } else {
                bool_name(variables, name)
            }
        };
        let control = bool_input(&self.control)?;
        let mut code = if self.kind == CounterKind::Ctud {
            let down = bool_input(&self.down)?;
            let load = bool_input(&self.load)?;
            format!("{instance}(CU := {condition}, CD := {down}, R := {control}, LD := {load}, PV := {});\n", self.preset)
        } else {
            format!("{instance}({} := {condition}, {} := {control}, PV := {});\n", self.input(), self.control_label(), self.preset)
        };
        if !self.value.trim().is_empty() {
            let value = binding_name(variables, &self.value, "INT")
                .ok_or_else(|| procerion_i18n::format("'{}' must reference a declared INT variable", &[&self.value.to_string()]))?;
            code.push_str(&format!("{value} := {instance}.CV;\n"));
        }
        Ok((code, format!("{instance}.{}", self.output())))
    }
}
/// The declared BOOL variable `value` names.
fn bool_name(variables: &std::collections::BTreeMap<String, String>, value: &str) -> Result<String, String> {
    binding_name(variables, value, "BOOL").ok_or_else(|| format!("'{value}' must reference a declared BOOL variable"))
}
fn block_fits(block: &crate::ladder_blocks::LdBlock) -> bool {
    block.type_name.len() <= 128
        && block.instance.len() <= 128
        && block.inputs.len() + block.outputs.len() <= 64
        && block.inputs.values().chain(block.outputs.values()).all(|value| value.len() <= 256)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompareOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}
impl CompareOp {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::Ne => "<>",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub operator: CompareOp,
    pub left: String,
    pub right: String,
}
impl Default for Comparison {
    fn default() -> Self {
        Self {
            operator: CompareOp::Ge,
            left: String::new(),
            right: String::new(),
        }
    }
}
pub fn int_operand(
    variables: &std::collections::BTreeMap<String, String>,
    value: &str,
) -> Result<String, String> {
    let value = value.trim();
    let typed=value.get(..4).is_some_and(|prefix|prefix.eq_ignore_ascii_case("INT#"));
    let literal=if typed {&value[4..]} else {value};
    let digits = literal.strip_prefix(['+', '-']).unwrap_or(literal);
    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return literal
            .parse::<i16>()
            .map(|value| value.to_string())
            .map_err(|_| procerion_i18n::tr("INT constant must be between -32768 and 32767.").into());
    }
    if typed { return Err(procerion_i18n::tr("INT# requires a signed decimal constant between -32768 and 32767.").into()); }
    binding_name(variables, value, "INT")
        .ok_or_else(|| procerion_i18n::format("'{}' must be a declared INT variable or an integer constant.", &[value]))
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rung {
    pub name: String,
    /// The diagram's permanent ID (Studio 0.999.374), given when the diagrams are exported for the
    /// electrical design: it stays when the network is renamed, moved or changed. Empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// The name a jump goes to (schema 10).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub enabled: bool,
    pub output: String,
    pub coil: Coil,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<Comparison>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timer: Option<Timer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counter: Option<Counter>,
    /// A function block of the project in the timer's place (schema 13, Studio 0.999.211).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<crate::ladder_blocks::LdBlock>,
    /// More boxes after the first, in series: each gets the power the box before it gives
    /// (schema 14, Studio 0.999.214).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more_blocks: Vec<crate::ladder_blocks::LdBlock>,
    pub branches: Vec<Branch>,
    /// More coils in parallel with the first, fed by the same power (schema 11). Each writes a
    /// variable; jumps and returns stay on the first coil.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub coils: Vec<ParallelCoil>,
}
/// A coil in parallel with the rung's first coil.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ParallelCoil {
    pub output: String,
    pub coil: Coil,
}
/// The most coils in parallel with the first.
pub const MAX_PARALLEL_COILS: usize = 7;
/// The newest Ladder schema.
pub const MAX_SCHEMA: u32 = 16;
impl Rung {
    /// Every coil of the rung as (variable or label, kind), the first coil first.
    pub fn all_coils(&self) -> impl Iterator<Item = (&str, Coil)> {
        std::iter::once((self.output.as_str(), self.coil)).chain(self.coils.iter().map(|c| (c.output.as_str(), c.coil)))
    }
    /// The variables the rung's coils write.
    pub fn written(&self) -> impl Iterator<Item = &str> {
        self.all_coils().filter(|(_, coil)| coil.writes()).map(|(output, _)| output)
    }
    /// Every contact of the rung, those in nested parallel connections included.
    pub fn contacts(&self) -> Vec<&Contact> {
        let mut found = Vec::new();
        for branch in &self.branches {
            all_contacts(branch, &mut found);
        }
        found
    }
    /// The function block boxes of the network in power order, the first box first.
    pub fn boxes(&self) -> impl Iterator<Item = &crate::ladder_blocks::LdBlock> {
        self.block.iter().chain(self.more_blocks.iter())
    }
    /// The boxes of the network to change, the first box first.
    pub fn boxes_mut(&mut self) -> impl Iterator<Item = &mut crate::ladder_blocks::LdBlock> {
        self.block.iter_mut().chain(self.more_blocks.iter_mut())
    }
    /// The box at `position` in power order.
    pub fn box_mut(&mut self, position: usize) -> Option<&mut crate::ladder_blocks::LdBlock> {
        if position == 0 { self.block.as_mut() } else { self.more_blocks.get_mut(position - 1) }
    }
    /// Puts `block` at `position`; the boxes from there move one place on.
    pub fn insert_box(&mut self, position: usize, block: crate::ladder_blocks::LdBlock) {
        match self.block.take() {
            None => self.block = Some(block),
            Some(first) if position == 0 => {
                self.more_blocks.insert(0, first);
                self.block = Some(block);
            }
            Some(first) => {
                self.block = Some(first);
                let at = (position - 1).min(self.more_blocks.len());
                self.more_blocks.insert(at, block);
            }
        }
    }
    /// Takes the box at `position` away; the next box takes its place.
    pub fn remove_box(&mut self, position: usize) {
        if position == 0 {
            self.block = if self.more_blocks.is_empty() { None } else { Some(self.more_blocks.remove(0)) };
        } else if position - 1 < self.more_blocks.len() {
            self.more_blocks.remove(position - 1);
        }
    }
    /// Whether a timer stands in a branch (schema 15).
    pub fn times_in_branch(&self) -> bool {
        self.branches.iter().flat_map(|branch| branch.iter()).any(|contact| contact.timer.is_some())
    }
    /// Whether a counter or a function block stands in a branch (schema 16).
    pub fn counts_or_calls_in_branch(&self) -> bool {
        self.branches.iter().flat_map(|branch| branch.iter()).any(|contact| contact.counter.is_some() || contact.block.is_some())
    }
    /// The function block boxes in the branches, as (branch, place, box).
    pub fn branch_boxes(&self) -> impl Iterator<Item = (usize, usize, &crate::ladder_blocks::LdBlock)> {
        self.branches.iter().enumerate().flat_map(|(branch, series)| series.iter().enumerate().filter_map(move |(at, contact)| contact.block.as_deref().map(|block| (branch, at, block))))
    }
    /// Every function block box of the network, those in the branches first.
    pub fn all_boxes(&self) -> impl Iterator<Item = &crate::ladder_blocks::LdBlock> {
        self.branch_boxes().map(|(_, _, block)| block).chain(self.boxes())
    }
    /// Every counter of the network, those in the branches first.
    pub fn all_counters(&self) -> impl Iterator<Item = &Counter> {
        self.branches.iter().flat_map(|branch| branch.iter()).filter_map(|contact| contact.counter.as_ref()).chain(self.counter.iter())
    }
    /// Every timer of the network, those in the branches first.
    pub fn all_timers(&self) -> impl Iterator<Item = &Timer> {
        self.branches.iter().flat_map(|branch| branch.iter()).filter_map(|contact| contact.timer.as_ref()).chain(self.timer.iter())
    }
    /// Whether a branch has a nested parallel connection (schema 12).
    pub fn nests(&self) -> bool {
        self.branches.iter().flat_map(|branch| branch.iter()).any(|contact| !contact.parallel.is_empty())
    }
}
impl Default for Rung {
    fn default() -> Self {
        Self { uid: String::new(),
            name: "Network".into(),
            comment: String::new(),
            label: String::new(),
            coils: Vec::new(),
            enabled: true,
            branches: vec![vec![Contact { bridges: 0, timer: None, counter: None, block: None, parallel: Vec::new(),
                variable: "Enable".into(),
                normally_closed: false,
                edge: Default::default(),
            }]
            .into()],
            output: "Lamp".into(),
            coil: Coil::Normal,
            comparison: None,
            timer: None,
            counter: None,
            block: None,
            more_blocks: Vec::new(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Document {
    pub schema_version: u32,
    pub rungs: Vec<Rung>,
}
impl Default for Document {
    fn default() -> Self {
        Self {
            schema_version: 7,
            rungs: vec![Rung::default()],
        }
    }
}
pub fn binding_name(
    variables: &std::collections::BTreeMap<String, String>,
    value: &str,
    datatype: &str,
) -> Option<String> {
    variables
        .iter()
        .find(|(name, ty)| name.eq_ignore_ascii_case(value) && ty.eq_ignore_ascii_case(datatype))
        .map(|(name, _)| name.clone())
}
pub fn counter_name(network: usize) -> String {
    format!("ProcerionLdState_CounterN{}", network + 1)
}
pub fn timer_name(network: usize) -> String {
    format!("ProcerionLdState_TimerN{}", network + 1)
}
/// The instance of the timer at `contact` in a network's branch.
pub fn branch_timer_name(network: usize, branch: usize, contact: usize) -> String {
    format!("{}_C{}_Timer", branch_base(network, branch), contact + 1)
}
/// The instance of the counter at `contact` in a network's branch.
pub fn branch_counter_name(network: usize, branch: usize, contact: usize) -> String {
    format!("{}_C{}_Counter", branch_base(network, branch), contact + 1)
}
/// What the function block box at `contact` in a network's branch calls: its declared instance,
/// or the network's own (for a function, the variable that keeps its result).
pub fn branch_block_name(network: usize, branch: usize, contact: usize, block: &crate::ladder_blocks::LdBlock) -> String {
    box_instance(&format!("{}_C{}", branch_base(network, branch), contact + 1), block)
}
fn box_instance(prefix: &str, block: &crate::ladder_blocks::LdBlock) -> String {
    match block.instance.trim() {
        "" => format!("{prefix}_Block"),
        declared => declared.to_owned(),
    }
}
/// The flag that tells whether the jump or return in `network` was taken this scan.
pub fn jump_name(network: usize) -> String {
    format!("ProcerionLdState_Jump{}", network + 1)
}
/// The state of edge coil `number` (0 = the first) in `network`.
pub fn coil_state(network: usize, number: usize) -> String {
    if number == 0 {
        format!("ProcerionLdState_N{}_Coil", network + 1)
    } else {
        format!("ProcerionLdState_N{}_Coil{}", network + 1, number + 1)
    }
}
/// The ST for one coil driven by `condition`.
pub fn coil_statement(coil: Coil, output: &str, state: &str, condition: &str, flag: &str) -> String {
    match coil {
        Coil::Normal => format!("{output} := {condition};\n"),
        Coil::Negated => format!("{output} := ({condition} = FALSE);\n"),
        Coil::Set => format!("IF {condition} THEN {output} := TRUE; END_IF;\n"),
        Coil::Reset => format!("IF {condition} THEN {output} := FALSE; END_IF;\n"),
        Coil::Rising | Coil::Falling => {
            let pulse = if coil == Coil::Rising { format!("{state}_Sample AND NOT {state}_Previous") } else { format!("{state}_Previous AND NOT {state}_Sample") };
            format!("{state}_Sample := {condition};\n{output} := {pulse};\n{state}_Previous := {state}_Sample;\n")
        }
        Coil::Jump | Coil::Return => format!("{flag} := {condition};\n"),
    }
}
/// Keeps nested parallel connections valid after contacts are moved or removed: a connection
/// goes round no more contacts than follow it, and lies inside the one around it.
pub fn repair_nesting(contacts: &mut [Contact]) {
    for index in 0..contacts.len() {
        contacts[index].parallel.retain(|branch| !branch.is_empty());
        if contacts[index].parallel.is_empty() {
            contacts[index].bridges = 0;
            continue;
        }
        let last = (index + contacts[index].bridges).min(contacts.len() - 1);
        contacts[index].bridges = last - index;
        for (offset, inner) in contacts[index + 1..=last].iter_mut().enumerate() {
            inner.bridges = inner.bridges.min(last - index - 1 - offset);
        }
    }
    for contact in contacts {
        for branch in &mut contact.parallel {
            repair_nesting(branch);
        }
    }
}
/// The start of the edge-state names in a network's branch; a contact adds `_C<n>`, and a
/// contact in its parallel branch `_P<m>_C<n>` more.
pub fn branch_base(network: usize, branch: usize) -> String {
    format!("ProcerionLdState_N{}_B{}", network + 1, branch + 1)
}
/// The edge contacts of a series with their state names, nested ones included.
pub fn edge_states(base: &str, contacts: &[Contact], found: &mut Vec<(String, Edge)>) {
    for (index, contact) in contacts.iter().enumerate() {
        let prefix = format!("{base}_C{}", index + 1);
        if contact.edge != Edge::Level {
            found.push((prefix.clone(), contact.edge));
        }
        for (number, branch) in contact.parallel.iter().enumerate() {
            edge_states(&format!("{prefix}_P{}", number + 1), branch, found);
        }
    }
}
/// The AND terms of the contacts `start..end` of a series, adding the edge samples they need.
/// A contact with parallel branches gives one term: it and the contacts it goes round, OR each
/// branch.
pub fn series_terms(
    base: &str,
    contacts: &[Contact],
    start: usize,
    end: usize,
    variables: &std::collections::BTreeMap<String, String>,
    samples: &mut String,
) -> Result<Vec<String>, String> {
    let mut terms = Vec::new();
    let mut index = start;
    while index < end {
        let contact = &contacts[index];
        let prefix = format!("{base}_C{}", index + 1);
        if contact.is_box() {
            // Called every scan with the power up to here; what follows gets its output.
            let input = if terms.is_empty() { "TRUE".to_owned() } else { terms.join(" AND ") };
            let output = if let Some(timer) = &contact.timer {
                samples.push_str(&format!("{prefix}_Timer(IN := {input}, PT := T#{}ms);\n", timer.preset_ms));
                format!("{prefix}_Timer.Q")
            } else if let Some(counter) = &contact.counter {
                let (code, output) = counter.statements(&format!("{prefix}_Counter"), &input, variables)?;
                samples.push_str(&code);
                output
            } else if let Some(block) = &contact.block {
                // With ENO the power goes on as it was before the block wrote its outputs.
                let input = if block.power_out.trim().is_empty() {
                    samples.push_str(&format!("{prefix}_Power := {input};\n"));
                    format!("{prefix}_Power")
                } else {
                    input
                };
                let (code, output) = block
                    .statements_as(&box_instance(&prefix, block), &input, variables)
                    .map_err(|error| format!("{} {error}", block.type_name.trim()))?;
                samples.push_str(&code);
                output
            } else {
                unreachable!()
            };
            terms = vec![output];
            index += 1;
            continue;
        }
        let variable = bool_name(variables, &contact.variable)?;
        let term = if contact.edge != Edge::Level {
            samples.push_str(&format!("{prefix}_Sample := {variable};\n"));
            let condition = match contact.edge {
                Edge::Rising => format!("{prefix}_Sample AND NOT {prefix}_Previous"),
                Edge::Falling | Edge::FallingInitialPulse => format!("{prefix}_Previous AND NOT {prefix}_Sample"),
                Edge::Level => unreachable!(),
            };
            samples.push_str(&format!("{prefix}_Pulse := {condition};\n{prefix}_Previous := {prefix}_Sample;\n"));
            format!("{prefix}_Pulse")
        } else if contact.normally_closed {
            format!("NOT {variable}")
        } else {
            variable
        };
        if contact.parallel.is_empty() {
            terms.push(term);
            index += 1;
            continue;
        }
        let last = index + contact.bridges;
        let mut around = vec![term];
        around.extend(series_terms(base, contacts, index + 1, last + 1, variables, samples)?);
        let mut alternatives = vec![around.join(" AND ")];
        for (number, branch) in contact.parallel.iter().enumerate() {
            alternatives.push(series_terms(&format!("{prefix}_P{}", number + 1), branch, 0, branch.len(), variables, samples)?.join(" AND "));
        }
        terms.push(format!("(({}))", alternatives.join(") OR (")));
        index = last + 1;
    }
    Ok(terms)
}
/// Whether each branch of the network keeps its power in a variable of its own: with several
/// branches and a function block in one of them, which writes its outputs when it is called.
fn latches(rung: &Rung) -> bool {
    rung.branches.len() > 1 && rung.branch_boxes().next().is_some()
}
impl Document {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=MAX_SCHEMA).contains(&self.schema_version) || self.rungs.len() > 128 {
            return Err(procerion_i18n::tr("Unsupported Ladder schema or too many networks").into());
        }
        for rung in &self.rungs {
            if (rung.coil.needs_schema_10() || !rung.label.is_empty()) && self.schema_version < 10 {
                return Err(procerion_i18n::tr("Edge coils, jumps, returns and labels require Ladder schema 10.").into());
            }
            if rung.label.len() > 64 {
                return Err(procerion_i18n::tr("A label is at most 64 characters.").into());
            }
            if !rung.coils.is_empty() && self.schema_version < 11 {
                return Err(procerion_i18n::tr("Parallel coils require Ladder schema 11.").into());
            }
            if rung.block.is_some() {
                if self.schema_version < 13 {
                    return Err(procerion_i18n::tr("Function blocks in Ladder require Ladder schema 13.").into());
                }
                if rung.timer.is_some() || rung.counter.is_some() {
                    return Err(procerion_i18n::tr("A network has a function block, a timer or a counter, not more than one.").into());
                }
                if !rung.more_blocks.is_empty() && self.schema_version < 14 {
                    return Err(procerion_i18n::tr("More function blocks in one network require Ladder schema 14.").into());
                }
                if rung.more_blocks.len() + 1 > crate::ladder_blocks::MAX_BOXES {
                    return Err(procerion_i18n::format("A network has at most {} function blocks.", &[&(crate::ladder_blocks::MAX_BOXES).to_string()]));
                }
                if !rung.boxes().all(block_fits) {
                    return Err(procerion_i18n::tr("A function block box has at most 64 pin values of at most 256 characters.").into());
                }
            } else if !rung.more_blocks.is_empty() {
                return Err(procerion_i18n::tr("More function blocks follow the network's first one.").into());
            }
            let declared: Vec<String> = rung.all_boxes().map(|block| block.instance.trim().to_ascii_uppercase()).filter(|instance| !instance.is_empty()).collect();
            if declared.iter().collect::<std::collections::BTreeSet<_>>().len() != declared.len() {
                return Err(procerion_i18n::tr("Two boxes of a network call the same instance.").into());
            }
            if rung.counts_or_calls_in_branch() && self.schema_version < 16 {
                return Err(procerion_i18n::tr("Counters and function blocks in a branch require Ladder schema 16.").into());
            }
            if rung.times_in_branch() && self.schema_version < 15 {
                return Err(procerion_i18n::tr("Timers in a branch require Ladder schema 15.").into());
            }
            if rung.nests() && self.schema_version < 12 {
                return Err(procerion_i18n::tr("Nested parallel connections require Ladder schema 12.").into());
            }
            for branch in &rung.branches {
                check_nesting(branch, 0)?;
            }
            if rung.coils.len() > MAX_PARALLEL_COILS || rung.coils.iter().any(|coil| !coil.coil.writes() || coil.output.len() > 128) {
                return Err(procerion_i18n::format("A network has at most {} parallel coils, and each writes a variable (no jump or return).", &[&MAX_PARALLEL_COILS.to_string()]));
            }
            if rung.comparison.as_ref().is_some_and(|comparison| {
                self.schema_version < 8
                    || comparison.left.len() > 128
                    || comparison.right.len() > 128
            }) {
                return Err(
                    procerion_i18n::tr("INT comparisons require Ladder schema 8 and operands of at most 128 bytes.")
                        .into(),
                );
            }
            if rung.counter.as_ref().is_some_and(|counter| {
                self.schema_version < 4 || !counter.fits() || (counter.kind == CounterKind::Ctud && self.schema_version < 5)
            }) {
                return Err(
                    procerion_i18n::tr("Counters require schema 4 (CTUD: 5), preset 1..32767 and valid bindings")
                        .into(),
                );
            }
            if rung.timer.as_ref().is_some_and(|timer| {
                self.schema_version < 3
                    || !(1..=3_600_000).contains(&timer.preset_ms)
                    || timer.elapsed.len() > 128
                    || (!timer.elapsed.is_empty() && self.schema_version < 6)
            }) {
                return Err(procerion_i18n::tr("Timers require schema 3 (ET binding: 6), preset 1..3600000 ms and valid binding length").into());
            }
            if rung
                .contacts()
                .into_iter()
                .any(|contact| {
                    contact.edge != Edge::Level
                        && (self.schema_version < 2 || contact.normally_closed || (contact.edge == Edge::FallingInitialPulse && self.schema_version < 9))
                })
            {
                return Err(
                    procerion_i18n::tr("Edge contacts require Ladder schema 2 (initial pulse: 9) and cannot be normally closed").into(),
                );
            }
            if rung.comment.chars().count() > 4096
                || (!rung.comment.is_empty() && self.schema_version < 7)
            {
                return Err(
                    procerion_i18n::tr("Network comments require Ladder schema 7 and at most 4096 characters").into(),
                );
            }
            if rung.name.len() > 128
                || rung.output.len() > 128
                || rung.branches.is_empty()
                || rung.branches.len() > 16
                || rung.branches.iter().any(|branch| branch.len() > 32)
                || rung.contacts().len() > 256
                || rung.contacts().iter().any(|contact| contact.variable.len() > 128)
            {
                return Err(procerion_i18n::tr("Invalid Ladder network size").into());
            }
        }
        Ok(())
    }
    pub fn compile(&self, name: &str, declarations: &str) -> Result<String, String> {
        self.validate()?;
        crate::check_name(name)?;
        let variables = crate::structures::with_members(crate::declarations::variables(declarations)?);
        let symbol = |value: &str| bool_name(&variables, value);
        if variables
            .keys()
            .any(|name| name.to_ascii_lowercase().starts_with("procerionldstate_"))
        {
            return Err(
                procerion_i18n::tr("Names beginning ProcerionLdState_ are reserved for generated Ladder state").into(),
            );
        }
        let mut source = format!("PROGRAM {name}\n{declarations}\n");
        let jumps = self.jumps()?;
        let mut state = String::new();
        for (from, _) in &jumps {
            state.push_str(&format!("    {} : BOOL;\n", jump_name(*from)));
        }
        if jumps.iter().any(|(from, to)| to <= from) {
            state.push_str("    ProcerionLdState_Pc : DINT;\n");
        }
        for (network, rung) in self.rungs.iter().enumerate().filter(|(_, rung)| rung.enabled) {
            for (number, (_, coil)) in rung.all_coils().enumerate().filter(|(_, (_, coil))| matches!(coil, Coil::Rising | Coil::Falling)) {
                let _ = coil;
                let state_name = coil_state(network, number);
                state.push_str(&format!("    {state_name}_Sample : BOOL;\n    {state_name}_Previous : BOOL;\n"));
            }
        }
        for (network, rung) in self
            .rungs
            .iter()
            .enumerate()
            .filter(|(_, rung)| rung.enabled)
        {
            if let Some(counter) = &rung.counter {
                state.push_str(&format!(
                    "    {} : {};\n",
                    counter_name(network),
                    counter.kind.label()
                ));
            }
            if let Some(timer) = &rung.timer {
                state.push_str(&format!(
                    "    {} : {};\n",
                    timer_name(network),
                    timer.kind.label()
                ));
            }
            for (position, block) in rung.boxes().enumerate().filter(|(_, block)| block.instance.trim().is_empty()) {
                state.push_str(&format!("    {} : {};\n", crate::ladder_blocks::generated_instance(network, position), block.generated_type()));
            }
            for (branch, series) in rung.branches.iter().enumerate() {
                for (at, contact) in series.iter().enumerate() {
                    if let Some(timer) = &contact.timer {
                        state.push_str(&format!("    {} : {};\n", branch_timer_name(network, branch, at), timer.kind.label()));
                    }
                    if let Some(counter) = &contact.counter {
                        state.push_str(&format!("    {} : {};\n", branch_counter_name(network, branch, at), counter.kind.label()));
                    }
                    if let Some(block) = &contact.block {
                        let prefix = format!("{}_C{}", branch_base(network, branch), at + 1);
                        if block.instance.trim().is_empty() {
                            state.push_str(&format!("    {prefix}_Block : {};\n", block.generated_type()));
                        }
                        if block.power_out.trim().is_empty() {
                            state.push_str(&format!("    {prefix}_Power : BOOL;\n"));
                        }
                    }
                }
                if latches(rung) {
                    state.push_str(&format!("    {}_Power : BOOL;\n", branch_base(network, branch)));
                }
                let mut edges = Vec::new();
                edge_states(&branch_base(network, branch), series, &mut edges);
                for (prefix, edge) in edges {
                    for suffix in ["Sample", "Previous", "Pulse"] {
                        let initial = if suffix == "Previous" && edge == Edge::FallingInitialPulse { "TRUE" } else { "FALSE" };
                        state.push_str(&format!("    {prefix}_{suffix} : BOOL := {initial};\n"));
                    }
                }
            }
        }
        if !state.is_empty() {
            source.push_str(&format!("VAR\n{state}END_VAR\n"));
        }
        let outer = source;
        let mut source = String::new();
        let mut body_of = Vec::new();
        for (index, rung) in self
            .rungs
            .iter()
            .enumerate()
            .filter(|(_, rung)| rung.enabled)
        {
            let output = if rung.coil.writes() {
                symbol(&rung.output).map_err(|error| procerion_i18n::format("Network {}: {}", &[&(index + 1).to_string(), &error.to_string()]))?
            } else {
                String::new()
            };
            let start = source.len();
            let mut branches = Vec::new();
            let mut samples = String::new();
            for (branch_index, branch) in rung.branches.iter().enumerate() {
                let series = series_terms(&branch_base(index, branch_index), branch, 0, branch.len(), &variables, &mut samples)
                    .map_err(|error| procerion_i18n::format("Network {}: {}", &[&(index + 1).to_string(), &error.to_string()]))?;
                let mut power = if series.is_empty() { "TRUE".to_owned() } else { format!("({})", series.join(" AND ")) };
                if latches(rung) {
                    // A block in a later branch may write what this branch has read.
                    let name = format!("{}_Power", branch_base(index, branch_index));
                    samples.push_str(&format!("{name} := {power};\n"));
                    power = name;
                }
                branches.push(power);
            }
            let mut condition = format!("({})", branches.join(" OR "));
            if let Some(comparison) = &rung.comparison {
                let left = int_operand(&variables, &comparison.left)
                    .map_err(|error| procerion_i18n::format("Network {}: Comparison IN1: {}", &[&(index + 1).to_string(), &error.to_string()]))?;
                let right = int_operand(&variables, &comparison.right)
                    .map_err(|error| procerion_i18n::format("Network {}: Comparison IN2: {}", &[&(index + 1).to_string(), &error.to_string()]))?;
                condition = format!(
                    "({condition} AND ({left} {} {right}))",
                    comparison.operator.symbol()
                );
            }
            source.push_str(&format!("(* Ladder network {} *)\n", index + 1));
            if !rung.comment.trim().is_empty() {
                let comment = rung.comment.replace("(*", "( *").replace("*)", "* )");
                source.push_str(&format!("(* {comment} *)\n"));
            }
            source.push_str(&samples);
            if let Some(counter) = &rung.counter {
                let (code, output) = counter
                    .statements(&counter_name(index), &condition, &variables)
                    .map_err(|error| procerion_i18n::format("Network {}: {}", &[&(index + 1).to_string(), &error]))?;
                source.push_str(&code);
                condition = output;
            }
            if let Some(timer) = &rung.timer {
                let instance = timer_name(index);
                source.push_str(&format!(
                    "{instance}(IN := {condition}, PT := T#{}ms);\n",
                    timer.preset_ms
                ));
                if !timer.elapsed.trim().is_empty() {
                    let elapsed =
                        binding_name(&variables, &timer.elapsed, "TIME").ok_or_else(|| {
                            procerion_i18n::format("Network {}: '{}' must reference a declared TIME variable", &[&(index + 1).to_string(), &timer.elapsed.to_string()])
                        })?;
                    source.push_str(&format!("{elapsed} := {instance}.ET;\n"));
                }
                condition = format!("{instance}.Q");
            }
            for (position, block) in rung.boxes().enumerate() {
                let (code, after) = block
                    .statements(index, position, &condition, &variables)
                    .map_err(|error| procerion_i18n::format("Network {}: {} {}", &[&(index + 1).to_string(), block.type_name.trim(), &error.to_string()]))?;
                source.push_str(&code);
                condition = after;
            }
            source.push_str(&coil_statement(rung.coil, &output, &coil_state(index, 0), &condition, &jump_name(index)));
            for (number, coil) in rung.coils.iter().enumerate() {
                let output = symbol(&coil.output).map_err(|error| procerion_i18n::format("Network {}: Coil {}: {}", &[&(index + 1).to_string(), &(number + 2).to_string(), &error.to_string()]))?;
                source.push_str(&coil_statement(coil.coil, &output, &coil_state(index, number + 1), &condition, &jump_name(index)));
            }
            body_of.push((index, start));
        }
        // Jumps and returns: guards, or a loop on a program counter when a jump goes back.
        let segments: Vec<crate::program_flow::Segment> = body_of
            .iter()
            .enumerate()
            .map(|(position, (network, start))| crate::program_flow::Segment {
                network: *network,
                code: source[*start..body_of.get(position + 1).map_or(source.len(), |(_, next)| *next)].to_owned(),
                jumps: jumps.iter().filter(|(from, _)| from == network).map(|(from, to)| (jump_name(*from), *to)).collect(),
            })
            .collect();
        let guarded = crate::program_flow::assemble(&segments, "ProcerionLdState_Pc");
        let mut source = outer;
        source.push_str(&guarded);
        source.push_str("END_PROGRAM\n");
        Ok(source)
    }
    /// Each enabled jump or return as (its network, the network it goes to); a return goes past
    /// the last. A jump goes forward to a label that exists once (IEC 61131-3 table 72; ST has no
    /// GOTO, so the networks in between are put inside a guard).
    pub fn jumps(&self) -> Result<Vec<(usize, usize)>, String> {
        let mut labels: Vec<(String, usize)> = Vec::new();
        for (index, rung) in self.rungs.iter().enumerate().filter(|(_, rung)| !rung.label.trim().is_empty()) {
            let label = rung.label.trim();
            if !matches!(crate::lex::lex(label, crate::lex::Dialect::Portable).as_slice(), [token] if token.kind == crate::lex::Kind::Identifier) {
                return Err(procerion_i18n::format("Network {}: the label '{}' must be a name (letters, digits, _).", &[&(index + 1).to_string(), label]));
            }
            if labels.iter().any(|(other, _)| other.eq_ignore_ascii_case(label)) {
                return Err(procerion_i18n::format("Network {}: the label '{}' is used twice.", &[&(index + 1).to_string(), label]));
            }
            labels.push((label.to_owned(), index));
        }
        let mut jumps = Vec::new();
        for (index, rung) in self.rungs.iter().enumerate().filter(|(_, rung)| rung.enabled) {
            match rung.coil {
                Coil::Return => jumps.push((index, self.rungs.len())),
                Coil::Jump => {
                    let target = rung.output.trim();
                    let (_, to) = labels
                        .iter()
                        .find(|(label, _)| label.eq_ignore_ascii_case(target))
                        .ok_or_else(|| procerion_i18n::format("Network {}: no network has the label '{}'.", &[&(index + 1).to_string(), target]))?;
                    jumps.push((index, *to));
                }
                _ => {}
            }
        }
        Ok(jumps)
    }
    /// Raises the schema when a network uses what needs schema 10.
    pub fn raise_schema(&mut self) {
        if self.rungs.iter().any(|rung| rung.coil.needs_schema_10() || !rung.label.is_empty()) {
            self.schema_version = self.schema_version.max(10);
        }
        if self.rungs.iter().any(|rung| !rung.coils.is_empty()) {
            self.schema_version = self.schema_version.max(11);
        }
        if self.rungs.iter().any(Rung::nests) {
            self.schema_version = self.schema_version.max(12);
        }
        if self.rungs.iter().any(|rung| rung.block.is_some()) {
            self.schema_version = self.schema_version.max(13);
        }
        if self.rungs.iter().any(|rung| !rung.more_blocks.is_empty()) {
            self.schema_version = self.schema_version.max(14);
        }
        if self.rungs.iter().any(Rung::times_in_branch) {
            self.schema_version = self.schema_version.max(15);
        }
        if self.rungs.iter().any(Rung::counts_or_calls_in_branch) {
            self.schema_version = self.schema_version.max(16);
        }
    }
    /// Members of FB instances the networks show online, relative to the program: the output
    /// of each function block box that drives its coils (Studio 0.999.212), and what
    /// the boxes in the branches show: a timer's time, a counter's value, a block's output.
    pub fn online_paths(&self) -> Vec<String> {
        self.rungs
            .iter()
            .enumerate()
            .flat_map(|(index, rung)| {
                let boxes = rung.boxes().enumerate().filter_map(move |(position, block)| block.power_out_path(index, position));
                let in_branches = rung.branches.iter().enumerate().flat_map(move |(branch, series)| series.iter().enumerate().filter_map(move |(at, contact)| contact.online_path(index, branch, at)));
                boxes.chain(in_branches)
            })
            .collect()
    }
    pub fn upgrade_schema(&mut self) {
        for rung in &mut self.rungs {
            for branch in &mut rung.branches {
                repair_nesting(branch);
            }
        }
        if self.rungs.iter().flat_map(|r| r.contacts()).any(|c| c.edge == Edge::FallingInitialPulse) { self.schema_version = self.schema_version.max(9); }
        if self.rungs.iter().any(|rung| rung.comparison.is_some()) {
            self.schema_version = self.schema_version.max(8);
        }
        if self.rungs.iter().any(|rung| !rung.comment.is_empty()) {
            self.schema_version = self.schema_version.max(7);
        }
        if self
            .rungs
            .iter()
            .flat_map(|rung| rung.contacts())
            .any(|contact| contact.edge != Edge::Level)
        {
            self.schema_version = self.schema_version.max(2);
        }
        if self.rungs.iter().any(|rung| rung.timer.is_some()) {
            self.schema_version = self.schema_version.max(3);
        }
        if self.rungs.iter().any(|rung| {
            rung.timer
                .as_ref()
                .is_some_and(|timer| !timer.elapsed.is_empty())
        }) {
            self.schema_version = self.schema_version.max(6);
        }
        if self.rungs.iter().any(|rung| rung.counter.is_some()) {
            self.schema_version = self.schema_version.max(4);
        }
        if self.rungs.iter().any(|rung| {
            rung.counter
                .as_ref()
                .is_some_and(|counter| counter.kind == CounterKind::Ctud)
        }) {
            self.schema_version = self.schema_version.max(5);
        }
        self.raise_schema();
    }
}
