//! Sequential Function Chart (SFC, IEC 61131-3), Studio 0.999.125: the chart model and its
//! translation to Structured Text, as Ladder is translated (STruC++ has no SFC).
//!
//! A chart has steps and transitions. A transition goes from one or more steps (all must be
//! active: a simultaneous convergence when more than one) to one or more steps (a simultaneous
//! divergence when more than one). Several transitions from the same step are a selective
//! divergence: the first in the list that fires wins.
//!
//! Each task cycle the generated code
//! 1. updates every step's elapsed time (`Step_T`, from a TON while the step is active);
//! 2. runs the actions of the steps (qualifiers N, S, R, P1, P0, L, D);
//! 3. remembers which steps were active (`Step_Xp`, for P1 and P0);
//! 4. evaluates the transitions on the steps active now, then deactivates their source steps
//!    and activates their target steps.
//!
//! In conditions and action code `Step.X` (active) and `Step.T` (time active) may be written as
//! in CODESYS; they become `Step_X` and `Step_T`, which the generated program declares.
//!
//! A macro step (Studio 0.999.130) holds a chart of its own; the generated code runs the chart
//! with the macro steps expanded (`Chart::flatten`), and `Macro_X` is TRUE while a step inside
//! is active. Step names are unique over the whole chart.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.259)
use serde::{Deserialize, Serialize};

/// Generated names start with this; a declaration may not.
pub const RESERVED: &str = "ProcerionSfc";
/// The comment before the steps' own lines in the generated code.
pub const STEPS: &str = "1b. Active steps";
/// The comment after each step's line: `(* step <name> *)`.
pub const STEP: &str = "step";
/// The step timer's preset: the longest a step's time counts.
const TIMER_PT: &str = "T#24d";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Qualifier {
    /// While the step is active.
    #[default]
    N,
    /// Set (stored) when the step is active; reset by an R.
    S,
    /// Reset when the step is active.
    R,
    /// Once, when the step becomes active.
    P1,
    /// Once, when the step has become inactive.
    P0,
    /// While the step is active, at most `time_ms`.
    L,
    /// While the step is active, after `time_ms`.
    D,
    /// Stored and delayed: set `time_ms` after the step became active, even if it has been
    /// left since; until an R (Studio 0.999.127).
    SD,
    /// Delayed and stored: set when the step has been active for `time_ms`; until an R.
    DS,
    /// Stored and limited: set when the step becomes active, reset `time_ms` later even if it
    /// has been left, or by an R.
    SL,
}

impl Qualifier {
    pub const ALL: [Qualifier; 10] =
        [Self::N, Self::S, Self::R, Self::P1, Self::P0, Self::L, Self::D, Self::SD, Self::DS, Self::SL];

    pub fn label(self) -> &'static str {
        match self {
            Self::N => "N",
            Self::S => "S",
            Self::R => "R",
            Self::P1 => "P1",
            Self::P0 => "P0",
            Self::L => "L",
            Self::D => "D",
            Self::SD => "SD",
            Self::DS => "DS",
            Self::SL => "SL",
        }
    }

    pub fn timed(self) -> bool {
        matches!(self, Self::L | Self::D | Self::SD | Self::DS | Self::SL)
    }

    /// The stored ones (S, R, SD, DS, SL) need a variable.
    pub fn needs_variable(self) -> bool {
        matches!(self, Self::S | Self::R | Self::SD | Self::DS | Self::SL)
    }

    /// SD and SL keep running after the step is left: a timer of their own.
    fn own_timer(self) -> bool {
        matches!(self, Self::SD | Self::SL)
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::N => "While the step is active",
            Self::S => "Set when the step is active; stays set until an R",
            Self::R => "Reset when the step is active",
            Self::P1 => "Once, when the step becomes active",
            Self::P0 => "Once, after the step has become inactive",
            Self::L => "While the step is active, at most the time",
            Self::D => "While the step is active, after the time",
            Self::SD => "Set the time after the step became active, even if it was left; until an R",
            Self::DS => "Set when the step has been active for the time; until an R",
            Self::SL => "Set when the step becomes active, reset the time later; or by an R",
        }
    }
}

/// What an action does: drive a BOOL variable, or run ST statements.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Target {
    Variable(String),
    Code(String),
}

impl Default for Target {
    fn default() -> Self {
        Self::Variable(String::new())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub qualifier: Qualifier,
    /// For L and D (and SD, DS, SL); before the target, a table in TOML.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub time_ms: u32,
    pub target: Target,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// Stable, so renaming a step keeps its transitions.
    pub id: u32,
    pub name: String,
    #[serde(default)]
    pub initial: bool,
    // Plain values before the tables (actions, body): TOML cannot write a value after a
    // table, so a step with actions and a comment could not be saved before 0.999.210.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    /// Where the step was dragged to in the diagram, in pixels from where the layout puts it
    /// (Studio 0.999.130); None where the layout decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<[i32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<Action>,
    /// A macro step's own chart (Studio 0.999.130): its initial step is entered with the macro
    /// step, and the transitions after the macro step wait for its one final step, the step
    /// without transitions out. A macro step has no actions of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Chart>,
}

/// A chart with its macro steps expanded: the steps the generated code runs, and for each
/// macro step the names of the steps inside it.
pub struct Flat {
    pub chart: Chart,
    pub macros: Vec<(String, Vec<String>)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transition {
    pub id: u32,
    pub from: Vec<u32>,
    pub to: Vec<u32>,
    /// A BOOL expression in ST.
    pub condition: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    pub schema_version: u32,
    /// The diagram's permanent ID (Studio 0.999.374), given when the diagrams are exported for the
    /// electrical design: it stays when the program is renamed, moved or changed. Only the top chart has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub uid: String,
    /// A BOOL expression that puts the chart back to its initial step (as SFCInit in
    /// CODESYS, Studio 0.999.210): while it is TRUE every other step is inactive, the
    /// stored SD/SL timers stop and no transition fires; the initial step runs its actions.
    /// Empty: no reset. Only the top chart has one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reset: String,
    pub steps: Vec<Step>,
    /// In priority order: of two transitions from the same step, the earlier fires.
    pub transitions: Vec<Transition>,
}

impl Default for Chart {
    /// Two steps that take turns, a second each: it builds and runs as it is.
    fn default() -> Self {
        Self { uid: String::new(),
            schema_version: 1,
            reset: String::new(),
            steps: vec![
                Step { id: 1, name: "Init".into(), initial: true, actions: Vec::new(), comment: String::new(), body: None, offset: None },
                Step { id: 2, name: "Run".into(), initial: false, actions: Vec::new(), comment: String::new(), body: None, offset: None },
            ],
            transitions: vec![
                Transition { id: 1, from: vec![1], to: vec![2], condition: "Init.T >= T#1s".into(), comment: String::new() },
                Transition { id: 2, from: vec![2], to: vec![1], condition: "Run.T >= T#1s".into(), comment: String::new() },
            ],
        }
    }
}

fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !name.contains("__")
        && !name.ends_with('_')
}

impl Chart {
    pub fn step(&self, id: u32) -> Option<&Step> {
        self.steps.iter().find(|s| s.id == id)
    }

    pub fn step_name(&self, id: u32) -> &str {
        self.step(id).map(|s| s.name.as_str()).unwrap_or("?")
    }

    fn next_id(ids: impl Iterator<Item = u32>) -> u32 {
        ids.max().unwrap_or(0) + 1
    }

    /// Adds a step named `Step<n>` and returns its id.
    #[doc(hidden)]
    pub fn add_step(&mut self) -> u32 {
        self.add_step_avoiding(&[])
    }

    /// Adds a step named `Step<n>`, a name neither this chart nor `taken` has (the names of the
    /// whole chart, when this is a macro step's body), and returns its id.
    pub fn add_step_avoiding(&mut self, taken: &[String]) -> u32 {
        let id = Self::next_id(self.steps.iter().map(|s| s.id));
        let mut n = self.steps.len() + 1;
        let name = loop {
            let name = format!("Step{n}");
            if !self.steps.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) && !taken.iter().any(|t| t.eq_ignore_ascii_case(&name)) {
                break name;
            }
            n += 1;
        };
        self.steps.push(Step { id, name, initial: self.steps.is_empty(), actions: Vec::new(), comment: String::new(), body: None, offset: None });
        id
    }

    /// Adds a transition and returns its id.
    pub fn add_transition(&mut self, from: u32, to: u32) -> u32 {
        let id = Self::next_id(self.transitions.iter().map(|t| t.id));
        self.transitions.push(Transition { id, from: vec![from], to: vec![to], condition: "TRUE".into(), comment: String::new() });
        id
    }

    /// Removes a step and the transitions left without a source or a target.
    pub fn remove_step(&mut self, id: u32) {
        self.steps.retain(|s| s.id != id);
        for transition in &mut self.transitions {
            transition.from.retain(|&s| s != id);
            transition.to.retain(|&s| s != id);
        }
        self.transitions.retain(|t| !t.from.is_empty() && !t.to.is_empty());
    }

    /// The transitions that leave `step`, in priority order.
    pub fn outgoing(&self, step: u32) -> impl Iterator<Item = &Transition> {
        self.transitions.iter().filter(move |t| t.from.contains(&step))
    }

    /// The names of all steps, also those inside macro steps, in document order.
    pub fn all_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        for step in &self.steps {
            names.push(step.name.clone());
            if let Some(body) = &step.body {
                names.extend(body.all_names());
            }
        }
        names
    }

    /// A body for a new macro step `name`: an initial and a final step, names no other step
    /// has.
    pub fn macro_body(name: &str, taken: &[String]) -> Chart {
        let unique = |base: String| {
            let mut candidate = base.clone();
            let mut n = 2;
            while taken.iter().any(|t| t.eq_ignore_ascii_case(&candidate)) {
                candidate = format!("{base}{n}");
                n += 1;
            }
            candidate
        };
        let first = unique(format!("{name}Start"));
        let last = unique(format!("{name}Done"));
        Chart {
            uid: String::new(), schema_version: 1,
            reset: String::new(),
            steps: vec![
                Step { id: 1, name: first.clone(), initial: true, actions: Vec::new(), comment: String::new(), body: None, offset: None },
                Step { id: 2, name: last, initial: false, actions: Vec::new(), comment: String::new(), body: None, offset: None },
            ],
            transitions: vec![Transition { id: 1, from: vec![1], to: vec![2], condition: format!("{first}.T >= T#1s"), comment: String::new() }],
        }
    }

    /// The step a macro step's body is entered at (its initial step) and the step it is left
    /// from (the one step without transitions out), when there is exactly one of each.
    pub fn macro_ends(&self) -> Option<(u32, u32)> {
        let mut initial = self.steps.iter().filter(|s| s.initial);
        let entry = initial.next()?;
        let mut finals = self.steps.iter().filter(|s| self.outgoing(s.id).next().is_none());
        let exit = finals.next()?;
        (initial.next().is_none() && finals.next().is_none()).then_some((entry.id, exit.id))
    }

    /// The problems of the macro steps' bodies, which must be settled before the chart can be
    /// expanded.
    fn macro_problems(&self, problems: &mut Vec<String>) {
        for step in self.steps.iter().filter(|s| s.body.is_some()) {
            let body = step.body.as_ref().unwrap();
            let name = &step.name;
            if !step.actions.is_empty() {
                problems.push(format!("Macro step {name} cannot have actions; put them on the steps inside it."));
            }
            if step.initial {
                problems.push(format!("Macro step {name} cannot be the initial step; start with an ordinary step before it."));
            }
            if !body.reset.trim().is_empty() {
                problems.push(format!("Macro step {name}: a reset belongs to the whole chart, not to a macro step."));
            }
            if body.steps.is_empty() {
                problems.push(format!("Macro step {name} has no steps inside."));
                continue;
            }
            match body.steps.iter().filter(|s| s.initial).count() {
                1 => {}
                0 => problems.push(format!("Macro step {name}: mark the step inside it is entered at as the initial step.")),
                _ => problems.push(format!("Macro step {name}: only one step inside it can be the initial step.")),
            }
            if body.steps.iter().filter(|s| body.outgoing(s.id).next().is_none()).count() != 1 {
                problems.push(format!("Macro step {name} needs exactly one final step inside, a step without transitions out."));
            }
            for transition in &body.transitions {
                if transition.from.iter().chain(&transition.to).any(|&id| body.step(id).is_none()) {
                    problems.push(format!("Macro step {name}: transition {} refers to a step that no longer exists.", body.transition_name(transition)));
                }
            }
            body.macro_problems(problems);
        }
    }

    /// The chart with its macro steps expanded: a transition to a macro step goes to its
    /// initial step, one from a macro step leaves from its final step. Ids are renumbered.
    pub fn flatten(&self) -> Flat {
        let mut flat = Flat { chart: Chart { uid: String::new(), schema_version: self.schema_version, reset: self.reset.clone(), steps: Vec::new(), transitions: Vec::new() }, macros: Vec::new() };
        let map = self.flatten_into(&mut flat);
        let initial = self.steps.iter().find(|s| s.initial).and_then(|s| map.get(&s.id)).map(|ends| ends.0);
        for step in &mut flat.chart.steps {
            step.initial = Some(step.id) == initial;
        }
        flat
    }

    /// Adds this chart's steps and transitions to `flat`; returns each step's (entry, exit)
    /// in it, the step itself for an ordinary step.
    fn flatten_into(&self, flat: &mut Flat) -> std::collections::BTreeMap<u32, (u32, u32)> {
        let mut map = std::collections::BTreeMap::new();
        for step in &self.steps {
            match &step.body {
                None => {
                    let id = flat.chart.steps.len() as u32 + 1;
                    flat.chart.steps.push(Step { id, body: None, ..step.clone() });
                    map.insert(step.id, (id, id));
                }
                Some(body) => {
                    let first = flat.chart.steps.len();
                    let inner = body.flatten_into(flat);
                    let names = flat.chart.steps[first..].iter().map(|s| s.name.clone()).collect();
                    flat.macros.push((step.name.clone(), names));
                    let (entry, exit) = body.macro_ends().unwrap_or((0, 0));
                    map.insert(step.id, (inner.get(&entry).map_or(0, |e| e.0), inner.get(&exit).map_or(0, |e| e.1)));
                }
            }
        }
        for transition in &self.transitions {
            let id = flat.chart.transitions.len() as u32 + 1;
            flat.chart.transitions.push(Transition {
                id,
                from: transition.from.iter().map(|s| map.get(s).map_or(0, |e| e.1)).collect(),
                to: transition.to.iter().map(|s| map.get(s).map_or(0, |e| e.0)).collect(),
                condition: transition.condition.clone(),
                comment: transition.comment.clone(),
            });
        }
        map
    }

    /// The chart's problems, for the editor and before a build; empty when it can be built.
    pub fn problems(&self, declarations: &str) -> Vec<String> {
        let mut problems = Vec::new();
        self.macro_problems(&mut problems);
        if !problems.is_empty() {
            return problems;
        }
        let names = self.all_names();
        for (index, name) in names.iter().enumerate() {
            if names[..index].iter().any(|n| n.eq_ignore_ascii_case(name)) {
                problems.push(format!("Two steps are called «{name}»."));
            }
        }
        let flat = self.flatten();
        let declared = crate::declarations::variables(declarations).unwrap_or_default();
        for (name, _) in &flat.macros {
            if !valid_identifier(name) {
                problems.push(format!("Step name «{name}» must be an identifier (letters, digits, _)."));
            }
            if name.to_ascii_lowercase().starts_with(&RESERVED.to_ascii_lowercase()) {
                problems.push(format!("Step names may not begin with {RESERVED}."));
            }
            for suffix in ["_X", "_T"] {
                let generated = format!("{name}{suffix}");
                if declared.keys().any(|d| d.eq_ignore_ascii_case(&generated)) {
                    problems.push(format!("«{generated}» is declared, but the chart makes it for step {name}."));
                }
            }
        }
        problems.extend(flat.chart.flat_problems(declarations));
        problems
    }

    /// The problems of a chart without macro steps.
    fn flat_problems(&self, declarations: &str) -> Vec<String> {
        let mut problems = Vec::new();
        if self.steps.is_empty() {
            problems.push("The chart has no steps.".to_string());
        }
        match self.steps.iter().filter(|s| s.initial).count() {
            0 if !self.steps.is_empty() => problems.push("Mark one step as the initial step.".into()),
            n if n > 1 => problems.push("Only one step can be the initial step.".into()),
            _ => {}
        }
        let declared = crate::declarations::variables(declarations).unwrap_or_default();
        for step in &self.steps {
            if !valid_identifier(&step.name) {
                problems.push(format!("Step name «{}» must be an identifier (letters, digits, _).", step.name));
            }
            if step.name.to_ascii_lowercase().starts_with(&RESERVED.to_ascii_lowercase()) {
                problems.push(format!("Step names may not begin with {RESERVED}."));
            }
            for suffix in ["_X", "_Xp", "_T"] {
                let generated = format!("{}{suffix}", step.name);
                if declared.keys().any(|name| name.eq_ignore_ascii_case(&generated)) {
                    problems.push(format!("«{generated}» is declared, but the chart makes it for step {}.", step.name));
                }
            }
            for action in &step.actions {
                match &action.target {
                    Target::Variable(variable) => {
                        if variable.trim().is_empty() {
                            problems.push(format!("Step {}: an {} action has no variable.", step.name, action.qualifier.label()));
                        } else if let Some((_, kind)) = declared.iter().find(|(name, _)| name.eq_ignore_ascii_case(variable.trim())) {
                            if !kind.eq_ignore_ascii_case("BOOL") {
                                problems.push(format!("Step {}: {} is {kind}; an action variable must be BOOL.", step.name, variable.trim()));
                            }
                        }
                    }
                    Target::Code(code) => {
                        if action.qualifier.needs_variable() {
                            problems.push(format!("Step {}: {} needs a BOOL variable, not code.", step.name, action.qualifier.label()));
                        } else if code.trim().is_empty() {
                            problems.push(format!("Step {}: an {} action has no code.", step.name, action.qualifier.label()));
                        }
                    }
                }
                if action.qualifier.timed() && action.time_ms == 0 {
                    problems.push(format!("Step {}: an {} action needs a time.", step.name, action.qualifier.label()));
                }
            }
        }
        // A variable both driven (N, L, D, P1, P0) and stored (S, R) would fight itself.
        let mut driven = std::collections::BTreeSet::new();
        let mut stored = std::collections::BTreeSet::new();
        for action in self.steps.iter().flat_map(|s| &s.actions) {
            if let Target::Variable(variable) = &action.target {
                let key = variable.trim().to_ascii_uppercase();
                if action.qualifier.needs_variable() {
                    stored.insert(key);
                } else {
                    driven.insert(key);
                }
            }
        }
        for variable in driven.intersection(&stored) {
            problems.push(format!("{variable} is both set/reset (S, R) and driven (N, L, D, P1, P0) by actions; use one kind."));
        }
        for transition in &self.transitions {
            let name = self.transition_name(transition);
            if transition.from.is_empty() || transition.to.is_empty() {
                problems.push(format!("Transition {name} needs a step before and a step after it."));
            }
            if transition.from.iter().chain(&transition.to).any(|&id| self.step(id).is_none()) {
                problems.push(format!("Transition {name} refers to a step that no longer exists."));
            }
            if transition.condition.trim().is_empty() {
                problems.push(format!("Transition {name} has no condition."));
            }
        }
        for step in &self.steps {
            if !step.initial && !self.transitions.iter().any(|t| t.to.contains(&step.id)) {
                problems.push(format!("Step {} can never become active: no transition leads to it.", step.name));
            }
        }
        problems
    }

    /// "Fill → Heat" for messages.
    pub fn transition_name(&self, transition: &Transition) -> String {
        let names = |ids: &[u32]| ids.iter().map(|&id| self.step_name(id)).collect::<Vec<_>>().join(" + ");
        format!("{} → {}", names(&transition.from), names(&transition.to))
    }

    /// `Step.X` and `Step.T` in ST text become `Step_X` and `Step_T` for the chart's steps.
    #[doc(hidden)]
    pub fn rewrite(&self, text: &str) -> String {
        rewrite_with(&self.all_names(), text)
    }
}

/// `Step.X` and `Step.T` become `Step_X` and `Step_T` for the steps called `names`.
fn rewrite_with(names: &[String], text: &str) -> String {
    {
        let tokens = crate::lex::lex(text, crate::lex::Dialect::Portable);
        let mut out = String::with_capacity(text.len());
        let mut i = 0;
        while i < tokens.len() {
            let token = &tokens[i];
            let word = &text[token.bytes.clone()];
            let step = names.iter().find(|name| name.eq_ignore_ascii_case(word));
            if let Some(step) = step.filter(|_| {
                token.kind == crate::lex::Kind::Identifier && tokens.get(i + 1).is_some_and(|t| &text[t.bytes.clone()] == ".")
            }) {
                if let Some(member) = tokens.get(i + 2).map(|t| &text[t.bytes.clone()]) {
                    if member.eq_ignore_ascii_case("X") || member.eq_ignore_ascii_case("T") {
                        out.push_str(&format!("{step}_{}", member.to_ascii_uppercase()));
                        i += 3;
                        continue;
                    }
                }
            }
            out.push_str(word);
            i += 1;
        }
        out
    }
}

impl Chart {
    /// The whole program in ST: `PROGRAM name`, the declarations, the chart's state and the
    /// chart's code.
    pub fn compile(&self, name: &str, declarations: &str) -> Result<String, String> {
        self.compile_as(crate::PouKind::Program, name, declarations)
    }

    /// The chart as a PROGRAM or a FUNCTION_BLOCK. In a function block the chart's state is
    /// instance memory, so each instance runs its own chart.
    pub fn compile_as(&self, kind: crate::PouKind, name: &str, declarations: &str) -> Result<String, String> {
        crate::check_name(name)?;
        if let Some(problem) = self.problems(declarations).into_iter().next() {
            return Err(format!("SFC {name}: {problem}"));
        }
        let names = self.all_names();
        let flat = self.flatten();
        let chart = &flat.chart;
        let mut state = String::from("VAR\n    (* SFC state, generated by Procerion Studio *)\n");
        for step in &chart.steps {
            let n = &step.name;
            state.push_str(&format!(
                "    {n}_X : BOOL{};\n    {n}_Xp : BOOL;\n    {n}_T : TIME;\n    {RESERVED}Timer_{n} : TON;\n",
                if step.initial { " := TRUE" } else { "" }
            ));
        }
        // A macro step: active while a step inside it is, and its time.
        for (n, _) in &flat.macros {
            state.push_str(&format!("    {n}_X : BOOL;\n    {n}_T : TIME;\n    {RESERVED}Timer_{n} : TON;\n"));
        }
        for (index, _) in chart.transitions.iter().enumerate() {
            state.push_str(&format!("    {RESERVED}Fire{} : BOOL;\n", index + 1));
        }
        // The number of the last active step the scan passed (Studio 0.999.337): a line per step
        // that runs only while it is active, where the debugger can stop.
        state.push_str(&format!("    {RESERVED}Step : INT;\n"));
        // SD and SL: a run flag and a timer each, numbered over the whole chart.
        let timed: Vec<(usize, &Step, &Action)> = chart
            .steps
            .iter()
            .flat_map(|step| step.actions.iter().map(move |action| (step, action)))
            .filter(|(_, action)| action.qualifier.own_timer())
            .enumerate()
            .map(|(k, (step, action))| (k + 1, step, action))
            .collect();
        for (k, _, _) in &timed {
            state.push_str(&format!("    {RESERVED}Act{k}_Run : BOOL;\n    {RESERVED}Act{k}_Timer : TON;\n"));
        }
        let reset = (!self.reset.trim().is_empty()).then(|| rewrite_with(&names, self.reset.trim()));
        if reset.is_some() {
            state.push_str(&format!("    {RESERVED}Reset : BOOL;\n"));
        }
        state.push_str("END_VAR\n");

        let mut body = String::new();
        if let Some(reset) = &reset {
            body.push_str(&format!("(* Reset to the initial step *)\n{RESERVED}Reset := {reset};\nIF {RESERVED}Reset THEN\n"));
            for step in &chart.steps {
                body.push_str(&format!("    {}_X := {};\n", step.name, if step.initial { "TRUE" } else { "FALSE" }));
            }
            for (k, _, _) in &timed {
                body.push_str(&format!("    {RESERVED}Act{k}_Run := FALSE;\n"));
            }
            body.push_str("END_IF;\n");
        }
        if !flat.macros.is_empty() {
            body.push_str("(* 0. Macro steps *)\n");
            for (n, inner) in &flat.macros {
                let any = inner.iter().map(|s| format!("{s}_X")).collect::<Vec<_>>().join(" OR ");
                let any = if any.is_empty() { "FALSE".to_string() } else { any };
                body.push_str(&format!("{n}_X := {any};\n{RESERVED}Timer_{n}(IN := {n}_X, PT := {TIMER_PT});\n{n}_T := {RESERVED}Timer_{n}.ET;\n"));
            }
        }
        body.push_str("(* 1. Step times *)\n");
        for step in &chart.steps {
            let n = &step.name;
            body.push_str(&format!(
                "{RESERVED}Timer_{n}(IN := {n}_X, PT := {TIMER_PT});\n{n}_T := {RESERVED}Timer_{n}.ET;\n"
            ));
        }

        body.push_str(&format!("(* {STEPS} *)\n"));
        for (index, step) in chart.steps.iter().enumerate() {
            body.push_str(&format!(
                "IF {0}_X THEN\n    {RESERVED}Step := {1}; (* {STEP} {0} *)\nEND_IF;\n",
                step.name,
                index + 1
            ));
        }
        body.push_str("(* 2. Actions *)\n");
        // Driven variables: one assignment each, TRUE while any of their actions holds.
        let mut driven: Vec<(String, Vec<String>)> = Vec::new();
        let mut stored = String::new();
        let mut code = String::new();
        for step in &chart.steps {
            for action in &step.actions {
                let condition = chart.condition(step, action);
                match &action.target {
                    Target::Variable(variable) => {
                        let variable = variable.trim().to_string();
                        match action.qualifier {
                            Qualifier::S | Qualifier::DS => stored.push_str(&format!("IF {condition} THEN\n    {variable} := TRUE;\nEND_IF;\n")),
                            Qualifier::R | Qualifier::SD | Qualifier::SL => {}
                            _ => match driven.iter_mut().find(|(v, _)| v.eq_ignore_ascii_case(&variable)) {
                                Some((_, conditions)) => conditions.push(condition),
                                None => driven.push((variable, vec![condition])),
                            },
                        }
                    }
                    Target::Code(statements) => code.push_str(&format!(
                        "IF {condition} THEN\n{}\nEND_IF;\n",
                        indent(&rewrite_with(&names, statements))
                    )),
                }
            }
        }
        // SD and SL run on their own timers, also after the step is left.
        for (k, step, action) in &timed {
            let Target::Variable(variable) = &action.target else { continue };
            let (n, variable, time) = (&step.name, variable.trim(), format!("T#{}ms", action.time_ms));
            let entry = format!("({n}_X AND NOT {n}_Xp)");
            if action.qualifier == Qualifier::SD {
                stored.push_str(&format!(
                    "IF {entry} THEN\n    {RESERVED}Act{k}_Run := TRUE;\nEND_IF;\n{RESERVED}Act{k}_Timer(IN := {RESERVED}Act{k}_Run, PT := {time});\nIF {RESERVED}Act{k}_Timer.Q THEN\n    {variable} := TRUE;\n    {RESERVED}Act{k}_Run := FALSE;\nEND_IF;\n"
                ));
            } else {
                stored.push_str(&format!(
                    "IF {entry} THEN\n    {variable} := TRUE;\n    {RESERVED}Act{k}_Run := TRUE;\nEND_IF;\n{RESERVED}Act{k}_Timer(IN := {RESERVED}Act{k}_Run, PT := {time});\nIF {RESERVED}Act{k}_Timer.Q THEN\n    {variable} := FALSE;\n    {RESERVED}Act{k}_Run := FALSE;\nEND_IF;\n"
                ));
            }
        }
        // Resets after sets: R wins, as in IEC 61131-3, and cancels a waiting SD or SL.
        for step in &chart.steps {
            for action in step.actions.iter().filter(|a| a.qualifier == Qualifier::R) {
                if let Target::Variable(variable) = &action.target {
                    let mut reset = format!("    {} := FALSE;\n", variable.trim());
                    for (k, _, other) in &timed {
                        if matches!(&other.target, Target::Variable(v) if v.trim().eq_ignore_ascii_case(variable.trim())) {
                            reset.push_str(&format!("    {RESERVED}Act{k}_Run := FALSE;\n"));
                        }
                    }
                    stored.push_str(&format!("IF {} THEN\n{reset}END_IF;\n", chart.condition(step, action)));
                }
            }
        }
        for (variable, conditions) in &driven {
            body.push_str(&format!("{variable} := {};\n", conditions.join(" OR ")));
        }
        body.push_str(&stored);
        body.push_str(&code);

        body.push_str("(* 3. Active before this cycle's transitions (P1, P0) *)\n");
        for step in &chart.steps {
            body.push_str(&format!("{0}_Xp := {0}_X;\n", step.name));
        }

        body.push_str("(* 4. Transitions, in priority order *)\n");
        for (index, transition) in chart.transitions.iter().enumerate() {
            let sources = transition.from.iter().map(|&id| format!("{}_X", chart.step_name(id))).collect::<Vec<_>>().join(" AND ");
            // A step already left by an earlier transition cannot be left again.
            let earlier: Vec<String> = chart.transitions[..index]
                .iter()
                .enumerate()
                .filter(|(_, other)| other.from.iter().any(|s| transition.from.contains(s)))
                .map(|(k, _)| format!("NOT {RESERVED}Fire{}", k + 1))
                .collect();
            let mut fire = format!("{sources} AND ({})", rewrite_with(&names, transition.condition.trim()));
            if reset.is_some() {
                fire.push_str(&format!(" AND NOT {RESERVED}Reset"));
            }
            for guard in earlier {
                fire.push_str(&format!(" AND {guard}"));
            }
            body.push_str(&format!("{RESERVED}Fire{} := {fire};\n", index + 1));
        }
        for (index, transition) in chart.transitions.iter().enumerate() {
            body.push_str(&format!("IF {RESERVED}Fire{} THEN\n", index + 1));
            for &id in &transition.from {
                body.push_str(&format!("    {}_X := FALSE;\n", chart.step_name(id)));
            }
            body.push_str("END_IF;\n");
        }
        for (index, transition) in chart.transitions.iter().enumerate() {
            body.push_str(&format!("IF {RESERVED}Fire{} THEN\n", index + 1));
            for &id in &transition.to {
                body.push_str(&format!("    {}_X := TRUE;\n", chart.step_name(id)));
            }
            body.push_str("END_IF;\n");
        }
        let keyword = kind.keyword();
        Ok(format!("{keyword} {name}\n{}\n{state}\n{body}END_{keyword}\n", declarations.trim_end()))
    }

    /// When an action holds, in ST.
    fn condition(&self, step: &Step, action: &Action) -> String {
        let n = &step.name;
        let time = format!("T#{}ms", action.time_ms);
        match action.qualifier {
            Qualifier::N | Qualifier::S | Qualifier::R => format!("{n}_X"),
            Qualifier::P1 => format!("({n}_X AND NOT {n}_Xp)"),
            Qualifier::P0 => format!("(NOT {n}_X AND {n}_Xp)"),
            Qualifier::L => format!("({n}_X AND {n}_T < {time})"),
            Qualifier::D | Qualifier::DS => format!("({n}_X AND {n}_T >= {time})"),
            Qualifier::SD | Qualifier::SL => format!("({n}_X AND NOT {n}_Xp)"),
        }
    }
}

fn indent(text: &str) -> String {
    text.trim_end().lines().map(|line| format!("    {line}")).collect::<Vec<_>>().join("\n")
}

