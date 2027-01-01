//! Static analysis (Studio 0.999.333): a set of rules over the whole project, in their own window.
//! The rules look at the ST texts (Main, objects, declarations of the graphical objects, FBD
//! Execute blocks), the diagrams, the tasks and the HMI; the places are the cross reference's
//! ([`crate::cross_reference::Place`]), so a click opens them the same way.
//!
//! A finding on a line is left out when that line or the one above has a comment with
//! `procerion:allow` (all rules) or `procerion:allow <rule>` (one rule, see [`Rule::id`]).
use super::*;
use crate::cross_reference::{self as xref, Access, Place, Target};
use st_language::{lex, Dialect, Kind};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    MultiTask,
    DoubleOutput,
    HmiOverwritten,
    Division,
    Loop,
    CaseElse,
    Unused,
    UnusedPou,
}

impl Rule {
    pub const ALL: [Rule; 8] = [
        Self::MultiTask,
        Self::DoubleOutput,
        Self::HmiOverwritten,
        Self::Division,
        Self::Loop,
        Self::CaseElse,
        Self::Unused,
        Self::UnusedPou,
    ];

    /// The name in `procerion:allow` and in the project file.
    pub fn id(self) -> &'static str {
        match self {
            Self::MultiTask => "multi-task",
            Self::DoubleOutput => "double-output",
            Self::HmiOverwritten => "hmi-overwritten",
            Self::Division => "division",
            Self::Loop => "loop",
            Self::CaseElse => "case-else",
            Self::Unused => "unused",
            Self::UnusedPou => "unused-pou",
        }
    }

    pub fn label(self) -> &'static str {
        let tr = crate::i18n::tr;
        match self {
            Self::MultiTask => tr("Skrevet fra flere tasks"),
            Self::DoubleOutput => tr("Flere skrivere til en utgang"),
            Self::HmiOverwritten => tr("Settpunkt som programmet overskriver"),
            Self::Division => tr("Mulig deling på null"),
            Self::Loop => tr("Løkke uten sikker slutt"),
            Self::CaseElse => tr("CASE uten ELSE"),
            Self::Unused => tr("Ubrukt variabel"),
            Self::UnusedPou => tr("Ubrukt POU"),
        }
    }

    pub fn explanation(self) -> &'static str {
        let tr = crate::i18n::tr;
        match self {
            Self::MultiTask => tr("En global variabel som programmer i flere tasks skriver, eller et program flere tasks kaller: verdien avhenger av hvilken task som kom sist."),
            Self::DoubleOutput => tr("En utgang (%Q) som flere variabler ligger på, eller som skrives fra flere POU-er: den siste skrivingen i syklusen vinner."),
            Self::HmiOverwritten => tr("En kommando eller et settpunkt i HMI-et skriver en variabel som programmet tilordner hver syklus, så operatørens verdi forsvinner."),
            Self::Division => tr("Deling eller MOD med 0, eller med en heltallsvariabel som aldri sammenlignes med 0 i samme tekst. Heltallsdeling på null stopper programmet."),
            Self::Loop => tr("WHILE eller REPEAT der ingen variabel i betingelsen endres i løkka og det ikke er EXIT eller RETURN, eller FOR med BY 0."),
            Self::CaseElse => tr("CASE uten ELSE gjør ingenting for verdier som ikke er listet."),
            Self::Unused => tr("En variabel som er deklarert, men aldri brukt i programmet, diagrammene eller oppsettene."),
            Self::UnusedPou => tr("En funksjonsblokk eller funksjon ingen bruker, eller et program ingen task kaller."),
        }
    }

    pub fn from_id(id: &str) -> Option<Rule> {
        Self::ALL
            .into_iter()
            .find(|rule| rule.id().eq_ignore_ascii_case(id.trim()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Warning,
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub rule: Rule,
    pub severity: Severity,
    pub place: Place,
    pub location: String,
    pub message: String,
}

// ---------------------------------------------------------------------------------------------
// Texts

struct Tok<'a> {
    kind: Kind,
    text: &'a str,
    start: usize,
}

/// The tokens without whitespace and comments; `:=`, `=>`, `<>`, `<=`, `>=` joined.
fn tokens(source: &str) -> Vec<Tok<'_>> {
    let mut out: Vec<Tok> = Vec::new();
    for token in lex(source, Dialect::Portable) {
        if matches!(token.kind, Kind::Whitespace | Kind::Comment) {
            continue;
        }
        if let Some(last) = out.last_mut() {
            let end = last.start + last.text.len();
            if end == token.bytes.start {
                let joined = &source[last.start..token.bytes.end];
                if matches!(joined, ":=" | "=>" | "<>" | "<=" | ">=") {
                    last.text = joined;
                    continue;
                }
            }
        }
        out.push(Tok {
            kind: token.kind,
            text: &source[token.bytes.clone()],
            start: token.bytes.start,
        });
    }
    out
}

fn upper_is(text: &str, word: &str) -> bool {
    text.eq_ignore_ascii_case(word)
}

/// Char range and line (from 1) of a byte range.
fn span(source: &str, start: usize, len: usize) -> (std::ops::Range<usize>, usize) {
    let chars = source[..start].chars().count();
    let line = source[..start].matches('\n').count() + 1;
    (
        chars..chars + source[start..start + len].chars().count(),
        line,
    )
}

/// Whether a finding of `rule` on `line` is allowed by a `procerion:allow` comment.
pub fn allowed(source: &str, line: usize, rule: Rule) -> bool {
    let lines: Vec<&str> = source.lines().collect();
    [line, line.saturating_sub(1)]
        .into_iter()
        .filter(|&l| l >= 1)
        .any(|l| {
            let Some(text) = lines.get(l - 1) else {
                return false;
            };
            let lower = text.to_ascii_lowercase();
            let Some(at) = lower.find("procerion:allow") else {
                return false;
            };
            let rest = &lower[at + "procerion:allow".len()..];
            let word: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            word.is_empty() || Rule::from_id(&word).is_none() || word == rule.id()
        })
}

/// A declared variable.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declared {
    pub name: String,
    /// The block keyword in upper case: VAR, VAR_INPUT, VAR_GLOBAL, …
    pub block: String,
    pub constant: bool,
    /// `%QX0.1` in upper case, when located.
    pub address: Option<String>,
    /// The type as written.
    pub kind: String,
    pub line: usize,
    pub range: std::ops::Range<usize>,
}

/// The variables declared in the VAR blocks of `source`.
pub fn declarations(source: &str) -> Vec<Declared> {
    let tokens = tokens(source);
    let mut found = Vec::new();
    let mut block = String::new();
    let mut constant = false;
    let mut names: Vec<&Tok> = Vec::new();
    let mut address: Option<String> = None;
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if token.kind == Kind::Keyword {
            let upper = token.text.to_ascii_uppercase();
            if upper == "END_VAR" {
                block.clear();
                names.clear();
                index += 1;
                continue;
            }
            if upper == "VAR" || upper.starts_with("VAR_") {
                block = upper;
                constant = false;
                names.clear();
                index += 1;
                continue;
            }
            if !block.is_empty() && upper == "CONSTANT" && names.is_empty() {
                constant = true;
                index += 1;
                continue;
            }
        }
        if block.is_empty() {
            index += 1;
            continue;
        }
        match token.text {
            ";" => {
                names.clear();
                address = None;
            }
            ":" if !names.is_empty() => {
                // The type: up to `:=` or `;` at depth 0.
                let from = index + 1;
                let mut to = from;
                let mut depth = 0i32;
                while let Some(t) = tokens.get(to) {
                    match t.text {
                        "(" | "[" => depth += 1,
                        ")" | "]" => depth -= 1,
                        ":=" | ";" if depth <= 0 => break,
                        _ => {}
                    }
                    to += 1;
                }
                let kind = match (tokens.get(from), tokens.get(to.saturating_sub(1))) {
                    (Some(a), Some(b)) if to > from => {
                        source[a.start..b.start + b.text.len()].trim().to_owned()
                    }
                    _ => String::new(),
                };
                for name in names.drain(..) {
                    let (range, line) = span(source, name.start, name.text.len());
                    found.push(Declared {
                        name: name.text.to_owned(),
                        block: block.clone(),
                        constant,
                        address: address.clone(),
                        kind: kind.clone(),
                        line,
                        range,
                    });
                }
                address = None;
                // Skip the type and an initial value up to `;`.
                let mut depth = 0i32;
                while let Some(t) = tokens.get(to) {
                    match t.text {
                        "(" | "[" => depth += 1,
                        ")" | "]" => depth -= 1,
                        ";" if depth <= 0 => break,
                        _ => {}
                    }
                    to += 1;
                }
                index = to;
                continue;
            }
            _ if upper_is(token.text, "AT") && !names.is_empty() => {
                let mut to = index + 1;
                while tokens.get(to).is_some_and(|t| t.text != ":") {
                    to += 1;
                }
                if let (Some(first), Some(last)) =
                    (tokens.get(index + 1), tokens.get(to.saturating_sub(1)))
                {
                    if to > index + 1 {
                        address = Some(
                            source[first.start..last.start + last.text.len()]
                                .split_whitespace()
                                .collect::<String>()
                                .to_ascii_uppercase(),
                        );
                    }
                }
                index = to;
                continue;
            }
            _ if token.kind == Kind::Identifier => names.push(token),
            _ => {}
        }
        index += 1;
    }
    found
}

/// The CASE statements without ELSE: (char range of CASE, line).
pub fn cases_without_else(source: &str) -> Vec<(std::ops::Range<usize>, usize)> {
    let tokens = tokens(source);
    // Open blocks: (keyword, start byte, has ELSE).
    let mut open: Vec<(String, usize, bool)> = Vec::new();
    let mut found = Vec::new();
    for token in tokens.iter().filter(|t| t.kind == Kind::Keyword) {
        let upper = token.text.to_ascii_uppercase();
        match upper.as_str() {
            "IF" | "CASE" | "FOR" | "WHILE" | "REPEAT" => open.push((upper, token.start, false)),
            "ELSE" => {
                if let Some(last) = open.last_mut() {
                    last.2 = true;
                }
            }
            "END_IF" | "END_CASE" | "END_FOR" | "END_WHILE" | "END_REPEAT" => {
                let wanted = &upper[4..];
                if let Some(at) = open.iter().rposition(|(k, _, _)| k == wanted) {
                    let (kind, start, has_else) = open.remove(at);
                    open.truncate(at);
                    if kind == "CASE" && !has_else {
                        found.push(span(source, start, 4));
                    }
                }
            }
            _ => {}
        }
    }
    found.sort_by_key(|f| f.0.start);
    found
}

fn is_zero(text: &str) -> bool {
    let digits = text.rsplit('#').next().unwrap_or(text).replace('_', "");
    digits.parse::<f64>().is_ok_and(|v| v == 0.0)
}

/// The path that starts at token `index` (`a`, `a.b`, `a[1].c`) and the index after it.
fn path_at(tokens: &[Tok], index: usize) -> (String, usize) {
    let mut path = tokens[index].text.to_ascii_uppercase();
    let mut next = index + 1;
    loop {
        match tokens.get(next).map(|t| t.text) {
            Some(".")
                if tokens
                    .get(next + 1)
                    .is_some_and(|t| t.kind == Kind::Identifier) =>
            {
                path.push('.');
                path.push_str(&tokens[next + 1].text.to_ascii_uppercase());
                next += 2;
            }
            Some("[") => {
                let mut depth = 0;
                while let Some(t) = tokens.get(next) {
                    match t.text {
                        "[" => depth += 1,
                        "]" => depth -= 1,
                        _ => {}
                    }
                    path.push_str(&t.text.to_ascii_uppercase());
                    next += 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            _ => break,
        }
    }
    (path, next)
}

/// A division in a text that may be by zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Division {
    pub range: std::ops::Range<usize>,
    pub line: usize,
    /// The divisor as written; `0` for a literal zero.
    pub divisor: String,
    pub literal: bool,
}

/// The divisions by a literal zero, and by a variable that the text never compares with zero and
/// that is not a REAL or a constant declared in the text.
pub fn divisions(source: &str) -> Vec<Division> {
    let tokens = tokens(source);
    let declared = declarations(source);
    let safe_kind = |path: &str| {
        declared.iter().any(|d| {
            d.name.eq_ignore_ascii_case(path)
                && (d.constant || matches!(d.kind.to_ascii_uppercase().as_str(), "REAL" | "LREAL"))
        })
    };
    // The paths the text compares with 0.
    let comparison = |t: &str| matches!(t, "<>" | "=" | ">" | "<" | ">=" | "<=");
    let mut compared: HashSet<String> = HashSet::new();
    let mut index = 0;
    while index < tokens.len() {
        if tokens[index].kind == Kind::Identifier {
            let (path, next) = path_at(&tokens, index);
            let after = tokens.get(next).map(|t| t.text);
            if after.is_some_and(comparison)
                && tokens
                    .get(next + 1)
                    .is_some_and(|t| t.kind == Kind::Number && is_zero(t.text))
            {
                compared.insert(path.clone());
            }
            if index >= 2
                && comparison(tokens[index - 1].text)
                && tokens[index - 2].kind == Kind::Number
                && is_zero(tokens[index - 2].text)
            {
                compared.insert(path);
            }
            index = next.max(index + 1);
            continue;
        }
        index += 1;
    }
    let mut found = Vec::new();
    let mut declarations_open = false;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Keyword {
            let upper = token.text.to_ascii_uppercase();
            if upper == "END_VAR" {
                declarations_open = false;
            } else if upper == "VAR" || upper.starts_with("VAR_") {
                declarations_open = true;
            }
        }
        if declarations_open || !(token.text == "/" || upper_is(token.text, "MOD")) {
            continue;
        }
        let Some(next) = tokens.get(index + 1) else {
            continue;
        };
        let (range, line) = span(source, token.start, token.text.len());
        if next.kind == Kind::Number {
            if is_zero(next.text) {
                found.push(Division {
                    range,
                    line,
                    divisor: next.text.to_owned(),
                    literal: true,
                });
            }
            continue;
        }
        if next.kind != Kind::Identifier {
            continue;
        }
        let (path, after) = path_at(&tokens, index + 1);
        if tokens.get(after).is_some_and(|t| t.text == "(") {
            continue; // a function's result
        }
        if compared.contains(&path) || safe_kind(&path) {
            continue;
        }
        found.push(Division {
            range,
            line,
            divisor: source[next.start..tokens[after - 1].start + tokens[after - 1].text.len()]
                .to_owned(),
            literal: false,
        });
    }
    found
}

/// The loops without a safe end: (char range of the keyword, line, why).
pub fn unsafe_loops(source: &str) -> Vec<(std::ops::Range<usize>, usize, String)> {
    let tokens = tokens(source);
    let mut found = Vec::new();
    let keyword = |t: &Tok, word: &str| t.kind == Kind::Keyword && upper_is(t.text, word);
    // The paths a body changes: assigned, an output `=> x`, or called (`Timer(…)`).
    let changes = |body: &[Tok]| -> (BTreeSet<String>, bool) {
        let mut changed = BTreeSet::new();
        let mut exits = false;
        let mut index = 0;
        while index < body.len() {
            let token = &body[index];
            if keyword(token, "EXIT") || keyword(token, "RETURN") {
                exits = true;
            }
            if token.kind == Kind::Identifier && (index == 0 || body[index - 1].text != ".") {
                let (path, next) = path_at(body, index);
                let root = path.split(['.', '[']).next().unwrap_or("").to_owned();
                let after = body.get(next).map(|t| t.text);
                let before = index.checked_sub(1).map(|i| body[i].text);
                if after == Some(":=") || after == Some("(") || before == Some("=>") {
                    changed.insert(root);
                }
                index = next.max(index + 1);
                continue;
            }
            index += 1;
        }
        (changed, exits)
    };
    let roots = |cond: &[Tok]| -> BTreeSet<String> {
        let mut roots = BTreeSet::new();
        for (i, t) in cond.iter().enumerate() {
            if t.kind == Kind::Identifier && (i == 0 || cond[i - 1].text != ".") {
                roots.insert(t.text.to_ascii_uppercase());
            }
        }
        roots
    };
    for (index, token) in tokens.iter().enumerate() {
        let (open, close) = if keyword(token, "WHILE") {
            ("WHILE", "END_WHILE")
        } else if keyword(token, "REPEAT") {
            ("REPEAT", "END_REPEAT")
        } else if keyword(token, "FOR") {
            ("FOR", "END_FOR")
        } else {
            continue;
        };
        // The end of the loop.
        let mut depth = 0;
        let mut end = index;
        for (at, t) in tokens.iter().enumerate().skip(index) {
            if keyword(t, open) {
                depth += 1;
            } else if keyword(t, close) {
                depth -= 1;
                if depth == 0 {
                    end = at;
                    break;
                }
            }
        }
        if end == index {
            continue;
        }
        let (range, line) = span(source, token.start, token.text.len());
        let inner = &tokens[index + 1..end];
        match open {
            "FOR" => {
                let by = inner.iter().position(|t| keyword(t, "BY"));
                let do_at = inner.iter().position(|t| keyword(t, "DO"));
                if let (Some(by), Some(do_at)) = (by, do_at) {
                    let step = &inner[by + 1..do_at];
                    if step.len() == 1 && step[0].kind == Kind::Number && is_zero(step[0].text) {
                        found.push((range, line, "FOR … BY 0".to_owned()));
                    }
                }
            }
            "WHILE" => {
                let Some(do_at) = inner.iter().position(|t| keyword(t, "DO")) else {
                    continue;
                };
                let condition = roots(&inner[..do_at]);
                let (changed, exits) = changes(&inner[do_at + 1..]);
                if !exits && condition.is_disjoint(&changed) {
                    let text = source[inner[0].start..inner[do_at].start].trim().to_owned();
                    found.push((range, line, format!("WHILE {text}")));
                }
            }
            _ => {
                let Some(until) = inner.iter().rposition(|t| keyword(t, "UNTIL")) else {
                    continue;
                };
                let condition = roots(&inner[until + 1..]);
                let (changed, exits) = changes(&inner[..until]);
                if !exits && condition.is_disjoint(&changed) {
                    let text: String = inner[until + 1..]
                        .iter()
                        .map(|t| t.text)
                        .filter(|t| *t != ";")
                        .collect::<Vec<_>>()
                        .join(" ");
                    found.push((range, line, format!("UNTIL {text}")));
                }
            }
        }
    }
    found
}

// ---------------------------------------------------------------------------------------------
// The project

#[derive(Default)]
pub(crate) struct View {
    pub open: bool,
    pub findings: Vec<Finding>,
    pub filter: String,
    /// Rules switched off when there is no project information to keep them in.
    pub off: BTreeSet<Rule>,
    pub ran: bool,
}

impl Studio {
    /// The rules switched off for the project.
    pub(crate) fn analysis_off(&self) -> BTreeSet<Rule> {
        match &self.project_info {
            Some(info) => info
                .analysis_off
                .iter()
                .filter_map(|id| Rule::from_id(id))
                .collect(),
            None => self.static_analysis.off.clone(),
        }
    }

    fn set_analysis_off(&mut self, off: BTreeSet<Rule>) {
        match &mut self.project_info {
            Some(info) => info.analysis_off = off.iter().map(|r| r.id().to_owned()).collect(),
            None => self.static_analysis.off = off,
        }
    }

    /// The task names per POU (lower case) of a PLC: the tasks that call a program, and through
    /// the declarations, the tasks of every POU that uses a function block or function.
    fn tasks_by_pou(
        &self,
        device: Option<u64>,
        texts: &[xref_view::Text],
    ) -> HashMap<String, BTreeSet<String>> {
        let panel = match device {
            None => &self.runtime,
            Some(id) => match self.instances.iter().find(|d| d.id == id) {
                Some(d) => &d.runtime,
                None => return HashMap::new(),
            },
        };
        let mut tasks: HashMap<String, BTreeSet<String>> = HashMap::new();
        for (index, task) in panel.task.tasks().into_iter().enumerate() {
            for call in panel.task.calls_of(index) {
                tasks
                    .entry(call.program.to_ascii_lowercase())
                    .or_default()
                    .insert(task.name.clone());
            }
        }
        let blocks: HashSet<String> = self
            .objects
            .iter()
            .filter(|o| {
                o.owner == device
                    && matches!(
                        o.kind,
                        objects::Kind::FunctionBlock
                            | objects::Kind::Function
                            | objects::Kind::Class
                    )
            })
            .map(|o| o.name.to_ascii_lowercase())
            .collect();
        // Uses: POU → blocks it names.
        let mut uses: HashMap<String, BTreeSet<String>> = HashMap::new();
        for text in texts.iter().filter(|t| t.device == device) {
            let Some(pou) = &text.pou else { continue };
            for (name, _) in xref::st_names(text.source, None, false) {
                let name = name.to_ascii_lowercase();
                if blocks.contains(&name) {
                    uses.entry(pou.to_ascii_lowercase())
                        .or_default()
                        .insert(name);
                }
            }
        }
        for object in self.objects.iter().filter(|o| o.owner == device) {
            let pou = object.name.to_ascii_lowercase();
            for network in &object.fbd.document.networks {
                for block in &network.graph.blocks {
                    if let Some(definition) = &block.user_fb {
                        uses.entry(pou.clone())
                            .or_default()
                            .insert(definition.type_name.to_ascii_lowercase());
                    }
                }
            }
            for rung in &object.ladder.rungs {
                for block in rung.all_boxes() {
                    uses.entry(pou.clone())
                        .or_default()
                        .insert(block.type_name.to_ascii_lowercase());
                }
            }
        }
        loop {
            let mut changed = false;
            for (pou, used) in &uses {
                let Some(from) = tasks.get(pou).cloned() else {
                    continue;
                };
                for block in used {
                    let entry = tasks.entry(block.clone()).or_default();
                    let before = entry.len();
                    entry.extend(from.iter().cloned());
                    changed |= entry.len() != before;
                }
            }
            if !changed {
                break;
            }
        }
        tasks
    }

    /// Runs every rule that is on.
    pub(crate) fn run_static_analysis(&self) -> Vec<Finding> {
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let off = self.analysis_off();
        let on = |rule: Rule| !off.contains(&rule);
        let texts = self.cross_reference_texts();
        let mut findings = Vec::new();
        let mut add =
            |rule: Rule, severity: Severity, place: Place, location: String, message: String| {
                findings.push(Finding {
                    rule,
                    severity,
                    place,
                    location,
                    message,
                });
            };
        let at_line = |text: &xref_view::Text, line: usize| {
            format("{} · linje {}", &[&text.label, &line.to_string()])
        };

        // Per text: declarations and the names used.
        let declared: Vec<Vec<Declared>> = texts.iter().map(|t| declarations(t.source)).collect();
        let names: Vec<Vec<(String, xref::TextUse)>> = texts
            .iter()
            .map(|t| xref::st_names(t.source, None, false))
            .collect();

        for text in &texts {
            if on(Rule::CaseElse) {
                for (range, line) in cases_without_else(text.source) {
                    if !allowed(text.source, line, Rule::CaseElse) {
                        add(
                            Rule::CaseElse,
                            Severity::Note,
                            (text.place)(range),
                            at_line(text, line),
                            tr("CASE uten ELSE").to_owned(),
                        );
                    }
                }
            }
            if on(Rule::Division) {
                for division in divisions(text.source) {
                    if allowed(text.source, division.line, Rule::Division) {
                        continue;
                    }
                    let (severity, message) = if division.literal {
                        (Severity::Warning, tr("Deling på 0").to_owned())
                    } else {
                        (
                            Severity::Note,
                            format(
                                "Deling på {}, som aldri sammenlignes med 0",
                                &[&division.divisor],
                            ),
                        )
                    };
                    add(
                        Rule::Division,
                        severity,
                        (text.place)(division.range),
                        at_line(text, division.line),
                        message,
                    );
                }
            }
            if on(Rule::Loop) {
                for (range, line, why) in unsafe_loops(text.source) {
                    if !allowed(text.source, line, Rule::Loop) {
                        add(
                            Rule::Loop,
                            Severity::Warning,
                            (text.place)(range),
                            at_line(text, line),
                            why,
                        );
                    }
                }
            }
        }

        // Writers: (device, variable lower) → [(pou, place, location)].
        let globals: HashSet<(Option<u64>, String)> = texts
            .iter()
            .zip(&declared)
            .flat_map(|(text, declared)| {
                declared
                    .iter()
                    .filter(|d| d.block == "VAR_GLOBAL")
                    .map(move |d| (text.device, d.name.to_ascii_lowercase()))
            })
            .collect();
        let own: Vec<HashSet<String>> = declared
            .iter()
            .map(|d| {
                d.iter()
                    .filter(|d| d.block != "VAR_EXTERNAL" && d.block != "VAR_GLOBAL")
                    .map(|d| d.name.to_ascii_lowercase())
                    .collect()
            })
            .collect();
        type Writer = (String, Place, String);
        let mut writers: BTreeMap<(Option<u64>, String), Vec<Writer>> = BTreeMap::new();
        for (i, text) in texts.iter().enumerate() {
            let Some(pou) = &text.pou else { continue };
            for (name, used) in &names[i] {
                if !matches!(used.access, Access::Write | Access::ReadWrite) {
                    continue;
                }
                let lower = name.to_ascii_lowercase();
                let key = if own[i].contains(&lower) {
                    (text.device, format!("{}.{lower}", pou.to_ascii_lowercase()))
                } else {
                    (text.device, lower)
                };
                writers.entry(key).or_default().push((
                    pou.clone(),
                    (text.place)(used.range.clone()),
                    at_line(text, used.line),
                ));
            }
        }
        // Writes in diagrams to globals and to located variables.
        let located: Vec<(Option<u64>, Option<String>, Declared)> = texts
            .iter()
            .zip(&declared)
            .flat_map(|(text, declared)| {
                declared
                    .iter()
                    .filter(|d| d.address.is_some())
                    .map(move |d| (text.device, text.pou.clone(), d.clone()))
            })
            .collect();
        for (index, object) in self.objects.iter().enumerate() {
            if !matches!(
                object.language,
                objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
            ) {
                continue;
            }
            let pou = object.name.clone();
            let mut wanted: Vec<(String, Target, String)> = globals
                .iter()
                .filter(|(device, _)| *device == object.owner)
                .map(|(_, name)| {
                    (
                        name.clone(),
                        Target {
                            name: name.clone(),
                            owner: None,
                            instances: Vec::new(),
                        },
                        name.clone(),
                    )
                })
                .collect();
            for (device, owner, declared) in &located {
                if *device == object.owner
                    && owner
                        .as_deref()
                        .is_some_and(|o| o.eq_ignore_ascii_case(&pou))
                {
                    let lower = declared.name.to_ascii_lowercase();
                    wanted.push((
                        format!("{}.{lower}", pou.to_ascii_lowercase()),
                        Target {
                            name: declared.name.clone(),
                            owner: Some(pou.clone()),
                            instances: Vec::new(),
                        },
                        lower,
                    ));
                }
            }
            let label = format!("{} / {}", self.device_label(object.owner), object.name);
            for (key, target, lower) in wanted {
                if owner_hides(&own, &texts, &pou, &lower) && target.owner.is_none() {
                    continue;
                }
                let mut push = |place: Place, location: String| {
                    writers
                        .entry((object.owner, key.clone()))
                        .or_default()
                        .push((pou.clone(), place, location));
                };
                match object.language {
                    objects::Language::Fbd => {
                        for network in &object.fbd.document.networks {
                            for (access, block, _) in xref::fbd_uses(&target, &pou, &network.graph)
                            {
                                if matches!(access, Access::Write | Access::ReadWrite) {
                                    push(
                                        Place::Fbd {
                                            index,
                                            network: network.id,
                                            block,
                                        },
                                        format!("{label} · {}", network.name),
                                    );
                                }
                            }
                        }
                    }
                    objects::Language::Ld => {
                        for (network, rung) in object.ladder.rungs.iter().enumerate() {
                            for (access, _) in xref::ld_uses(&target, &pou, rung) {
                                if matches!(access, Access::Write | Access::ReadWrite) {
                                    push(
                                        Place::Ld { index, network },
                                        format(
                                            "{} · nettverk {}",
                                            &[&label, &(network + 1).to_string()],
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    _ => {
                        for (access, _) in xref::sfc_uses(&target, &pou, &object.sfc) {
                            if matches!(access, Access::Write | Access::ReadWrite) {
                                push(Place::Sfc { index }, label.clone());
                            }
                        }
                    }
                }
            }
        }

        if on(Rule::MultiTask) {
            let mut devices: BTreeSet<Option<u64>> = texts.iter().map(|t| t.device).collect();
            devices.extend(self.objects.iter().map(|o| o.owner));
            for device in devices {
                let tasks = self.tasks_by_pou(device, &texts);
                for ((owner, name), list) in &writers {
                    if *owner != device
                        || name.contains('.')
                        || !globals.contains(&(device, name.clone()))
                    {
                        continue;
                    }
                    let mut by_task: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                    for (pou, _, _) in list {
                        for task in tasks.get(&pou.to_ascii_lowercase()).into_iter().flatten() {
                            by_task.entry(task.clone()).or_default().insert(pou.clone());
                        }
                    }
                    if by_task.len() > 1 {
                        let (_, place, location) = &list[0];
                        let who: Vec<String> = by_task
                            .iter()
                            .map(|(task, pous)| {
                                format!(
                                    "{task} ({})",
                                    pous.iter().cloned().collect::<Vec<_>>().join(", ")
                                )
                            })
                            .collect();
                        let original = declared_name(&texts, &declared, device, name);
                        add(
                            Rule::MultiTask,
                            Severity::Warning,
                            place.clone(),
                            location.clone(),
                            format(
                                "{} skrives fra flere tasks: {}",
                                &[&original, &who.join(" · ")],
                            ),
                        );
                    }
                }
                // A program more than one task calls.
                for (pou, task_names) in &tasks {
                    let program = self.objects.iter().find(|o| {
                        o.owner == device
                            && o.kind == objects::Kind::Program
                            && o.name.eq_ignore_ascii_case(pou)
                    });
                    let main = texts.iter().find(|t| {
                        t.device == device
                            && t.pou
                                .as_deref()
                                .is_some_and(|p| p.eq_ignore_ascii_case(pou))
                            && matches!((t.place)(0..0), Place::Main { .. })
                    });
                    let is_program = program.is_some() || main.is_some();
                    if is_program && task_names.len() > 1 {
                        let place = match (program, main) {
                            (Some(object), _) => Place::Object {
                                index: self
                                    .objects
                                    .iter()
                                    .position(|o| std::ptr::eq(o, object))
                                    .unwrap_or(0),
                                declarations: object.language != objects::Language::St,
                                range: 0..0,
                            },
                            (None, Some(text)) => (text.place)(0..0),
                            _ => continue,
                        };
                        let name = program
                            .map(|o| o.name.clone())
                            .unwrap_or_else(|| pou.clone());
                        add(
                            Rule::MultiTask,
                            Severity::Warning,
                            place,
                            format!("{} / {name}", self.device_label(device)),
                            format(
                                "Programmet {} kalles fra flere tasks: {}",
                                &[
                                    &name,
                                    &task_names.iter().cloned().collect::<Vec<_>>().join(", "),
                                ],
                            ),
                        );
                    }
                }
            }
        }

        if on(Rule::DoubleOutput) {
            // The same output address declared by more than one variable.
            type ByAddress<'d> = BTreeMap<(Option<u64>, String), Vec<(&'d Declared, usize)>>;
            let mut by_address: ByAddress = BTreeMap::new();
            for (i, (text, declared)) in texts.iter().zip(&declared).enumerate() {
                for d in declared {
                    if let Some(address) = d.address.as_ref().filter(|a| a.starts_with("%Q")) {
                        by_address
                            .entry((text.device, address.clone()))
                            .or_default()
                            .push((d, i));
                    }
                }
            }
            for ((_, address), list) in &by_address {
                if list.len() < 2 {
                    continue;
                }
                let (first, i) = list[1];
                if allowed(texts[i].source, first.line, Rule::DoubleOutput) {
                    continue;
                }
                let names: Vec<&str> = list.iter().map(|(d, _)| d.name.as_str()).collect();
                add(
                    Rule::DoubleOutput,
                    Severity::Warning,
                    (texts[i].place)(first.range.clone()),
                    at_line(&texts[i], first.line),
                    format(
                        "{} er deklarert av flere variabler: {}",
                        &[address, &names.join(", ")],
                    ),
                );
            }
            // A located output written from more than one POU.
            for (device, owner, d) in &located {
                if !d.address.as_deref().is_some_and(|a| a.starts_with("%Q")) {
                    continue;
                }
                let lower = d.name.to_ascii_lowercase();
                let key = match (owner, d.block.as_str()) {
                    (_, "VAR_GLOBAL") | (None, _) => lower.clone(),
                    (Some(pou), _) => format!("{}.{lower}", pou.to_ascii_lowercase()),
                };
                let Some(list) = writers.get(&(*device, key)) else {
                    continue;
                };
                let pous: BTreeSet<String> = list.iter().map(|(p, _, _)| p.clone()).collect();
                if pous.len() > 1 {
                    let (_, place, location) = &list[1];
                    add(
                        Rule::DoubleOutput,
                        Severity::Warning,
                        place.clone(),
                        location.clone(),
                        format(
                            "{} ({}) skrives fra flere POU-er: {}",
                            &[
                                &d.name,
                                d.address.as_deref().unwrap_or(""),
                                &pous.into_iter().collect::<Vec<_>>().join(", "),
                            ],
                        ),
                    );
                }
            }
        }

        if on(Rule::HmiOverwritten) {
            let mut assigned = BTreeSet::new();
            for text in &texts {
                assigned.extend(crate::st_assignments::assigned_paths(text.source));
            }
            for (index, visualization) in self.visualization_list().iter().enumerate() {
                let design = &visualization.design;
                let mut paths: BTreeSet<String> =
                    design.commands().into_iter().map(|c| c.path).collect();
                paths.extend(design.inputs().map(|(p, _)| p.to_owned()));
                for path in paths {
                    if path.contains('{') || !crate::st_assignments::overwritten(&path, &assigned) {
                        continue;
                    }
                    add(
                        Rule::HmiOverwritten,
                        Severity::Warning,
                        Place::Visualization { index },
                        format!("HMI · {}", visualization.name),
                        format(
                            "HMI-et skriver {}, men programmet tilordner den hver syklus",
                            &[&path],
                        ),
                    );
                }
            }
        }

        if on(Rule::Unused) {
            // Cheap first: names used in the texts of each POU, and anywhere for globals.
            let mut used_in: HashMap<String, HashSet<String>> = HashMap::new();
            let mut used_anywhere: HashSet<String> = HashSet::new();
            for (i, text) in texts.iter().enumerate() {
                for (name, used) in &names[i] {
                    if used.access == Access::Declaration {
                        continue;
                    }
                    let lower = name.to_ascii_lowercase();
                    used_anywhere.insert(lower.clone());
                    if let Some(pou) = &text.pou {
                        used_in
                            .entry(pou.to_ascii_lowercase())
                            .or_default()
                            .insert(lower);
                    }
                }
            }
            for (i, text) in texts.iter().enumerate() {
                for d in &declared[i] {
                    let lower = d.name.to_ascii_lowercase();
                    let (owner, unused) = match (&text.pou, d.block.as_str()) {
                        (None, "VAR_GLOBAL") | (Some(_), "VAR_GLOBAL") => {
                            (None, !used_anywhere.contains(&lower))
                        }
                        (Some(pou), "VAR" | "VAR_TEMP" | "VAR_STAT") => (
                            Some(pou.clone()),
                            !used_in
                                .get(&pou.to_ascii_lowercase())
                                .is_some_and(|set| set.contains(&lower)),
                        ),
                        _ => continue,
                    };
                    if !unused
                        || lower.starts_with("procerion")
                        || allowed(text.source, d.line, Rule::Unused)
                    {
                        continue;
                    }
                    // Confirm with the cross reference: diagrams, HMI and the setups.
                    let instances = owner
                        .as_deref()
                        .map(|o| self.instances_of(o))
                        .unwrap_or_default();
                    let target = Target {
                        name: d.name.clone(),
                        owner,
                        instances,
                    };
                    if self
                        .cross_reference_uses(&target)
                        .iter()
                        .any(|u| u.access != Access::Declaration)
                    {
                        continue;
                    }
                    add(
                        Rule::Unused,
                        Severity::Note,
                        (text.place)(d.range.clone()),
                        at_line(text, d.line),
                        format("{} er deklarert, men brukes ikke", &[&d.name]),
                    );
                }
            }
        }

        if on(Rule::UnusedPou) {
            let mut mentioned: HashSet<String> = HashSet::new();
            for (i, text) in texts.iter().enumerate() {
                for (name, _) in &names[i] {
                    // Its own name in its own text does not count.
                    if text
                        .pou
                        .as_deref()
                        .is_some_and(|p| p.eq_ignore_ascii_case(name))
                    {
                        continue;
                    }
                    mentioned.insert(name.to_ascii_lowercase());
                }
            }
            for object in &self.objects {
                for network in &object.fbd.document.networks {
                    for block in &network.graph.blocks {
                        if let Some(definition) = &block.user_fb {
                            mentioned.insert(definition.type_name.to_ascii_lowercase());
                        }
                    }
                }
                for rung in &object.ladder.rungs {
                    for block in rung.all_boxes() {
                        mentioned.insert(block.type_name.to_ascii_lowercase());
                    }
                }
            }
            let called: HashSet<String> = std::iter::once(&self.runtime)
                .chain(self.instances.iter().map(|d| &d.runtime))
                .flat_map(|panel| panel.task.entries())
                .map(|call| call.program.to_ascii_lowercase())
                .collect();
            for (index, object) in self.objects.iter().enumerate() {
                if object.library.is_some() || object.kind.is_member() {
                    continue;
                }
                let lower = object.name.to_ascii_lowercase();
                let message = match object.kind {
                    objects::Kind::FunctionBlock
                    | objects::Kind::Function
                    | objects::Kind::Class
                        if !mentioned.contains(&lower) =>
                    {
                        format("{} brukes ikke av noen POU", &[&object.name])
                    }
                    objects::Kind::Program
                        if !called.contains(&lower) && !mentioned.contains(&lower) =>
                    {
                        format("Programmet {} kalles ikke av noen task", &[&object.name])
                    }
                    _ => continue,
                };
                let first = object.source.lines().next().unwrap_or("");
                if first.to_ascii_lowercase().contains("procerion:allow")
                    && allowed(&object.source, 1, Rule::UnusedPou)
                {
                    continue;
                }
                let declarations = object.language != objects::Language::St;
                add(
                    Rule::UnusedPou,
                    Severity::Note,
                    Place::Object {
                        index,
                        declarations,
                        range: 0..0,
                    },
                    format!("{} / {}", self.device_label(object.owner), object.name),
                    message,
                );
            }
        }

        findings.sort_by(|a, b| {
            a.severity
                .cmp(&b.severity)
                .then(a.rule.cmp(&b.rule))
                .then(a.location.cmp(&b.location))
        });
        findings
    }

    pub(crate) fn begin_static_analysis(&mut self) {
        self.static_analysis.open = true;
        self.static_analysis.findings = self.run_static_analysis();
        self.static_analysis.ran = true;
    }

    pub(crate) fn static_analysis_window(&mut self, ctx: &egui::Context) {
        if !self.static_analysis.open {
            return;
        }
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let mut open = true;
        let mut run = false;
        let mut chosen = None;
        let mut off = self.analysis_off();
        let before = off.clone();
        egui::Window::new(tr("Statisk analyse"))
            .id(egui::Id::unique("static-analysis"))
            .open(&mut open)
            .default_size([820.0, 480.0])
            .resizable(true)
            .show(ctx, |ui| {
                let view = &mut self.static_analysis;
                ui.horizontal(|ui| {
                    if ui.button(tr("Kjør analysen")).clicked() {
                        run = true;
                    }
                    let warnings = view.findings.iter().filter(|f| f.severity == Severity::Warning).count();
                    let notes = view.findings.len() - warnings;
                    ui.label(format("{} advarsler · {} merknader", &[&warnings.to_string(), &notes.to_string()]));
                    ui.add(crate::theme::field(&mut view.filter).hint_text(crate::theme::hint(tr("Filtrer …"))).desired_width(192.0));
                });
                egui::CollapsingHeader::new(tr("Regler")).id_salt("static-analysis-rules").show(ui, |ui| {
                    for rule in Rule::ALL {
                        let mut on = !off.contains(&rule);
                        let count = view.findings.iter().filter(|f| f.rule == rule).count();
                        if ui
                            .checkbox(&mut on, format!("{} ({count})", rule.label()))
                            .on_hover_text(format!("{}\n\n(* procerion:allow {} *)", rule.explanation(), rule.id()))
                            .changed()
                        {
                            if on {
                                off.remove(&rule);
                            } else {
                                off.insert(rule);
                            }
                            run = true;
                        }
                    }
                    ui.weak(tr("En kommentar (* procerion:allow regel *) på linja eller linja over tar bort funnet der."));
                });
                ui.separator();
                if !view.ran {
                    ui.weak(tr("Trykk «Kjør analysen»."));
                } else if view.findings.is_empty() {
                    ui.label(tr("Ingen funn."));
                }
                let filter = view.filter.to_lowercase();
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("static-analysis-rows").striped(true).num_columns(4).show(ui, |ui| {
                        for finding in view.findings.iter().filter(|f| {
                            !off.contains(&f.rule)
                                && (filter.is_empty()
                                    || f.message.to_lowercase().contains(&filter)
                                    || f.location.to_lowercase().contains(&filter)
                                    || f.rule.label().to_lowercase().contains(&filter))
                        }) {
                            match finding.severity {
                                Severity::Warning => ui.colored_label(crate::theme::warning(), "⚠"),
                                Severity::Note => ui.weak("ℹ"),
                            };
                            ui.label(finding.rule.label()).on_hover_text(finding.rule.explanation());
                            if ui.link(&finding.location).on_hover_text(tr("Åpne stedet")).clicked() {
                                chosen = Some(finding.place.clone());
                            }
                            ui.label(&finding.message);
                            ui.end_row();
                        }
                    });
                });
            });
        if off != before {
            self.set_analysis_off(off);
        }
        if run {
            self.static_analysis.findings = self.run_static_analysis();
            self.static_analysis.ran = true;
        }
        if let Some(place) = chosen {
            self.reveal_cross_reference(ctx, &place);
        }
        self.static_analysis.open = open;
    }
}

use crate::cross_reference_view as xref_view;

/// Whether a global by `lower` is hidden in `pou` by a variable of its own.
fn owner_hides(own: &[HashSet<String>], texts: &[xref_view::Text], pou: &str, lower: &str) -> bool {
    texts.iter().zip(own).any(|(text, own)| {
        text.pou
            .as_deref()
            .is_some_and(|p| p.eq_ignore_ascii_case(pou))
            && own.contains(lower)
    })
}

/// The name of a global variable as it is written in its declaration.
fn declared_name(
    texts: &[xref_view::Text],
    declared: &[Vec<Declared>],
    device: Option<u64>,
    lower: &str,
) -> String {
    texts
        .iter()
        .zip(declared)
        .filter(|(text, _)| text.device == device)
        .flat_map(|(_, declared)| declared.iter())
        .find(|d| d.block == "VAR_GLOBAL" && d.name.eq_ignore_ascii_case(lower))
        .map_or_else(|| lower.to_owned(), |d| d.name.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_give_names_blocks_addresses_and_types() {
        let source = "PROGRAM P\nVAR\n    a, b : INT := 1;\n    Lamp AT %QX0.1 : BOOL;\nEND_VAR\nVAR CONSTANT\n    Size : DINT := 4;\nEND_VAR\nVAR_INPUT\n    x : ARRAY [0..2] OF REAL;\nEND_VAR\nEND_PROGRAM\n";
        let found = declarations(source);
        let short: Vec<(&str, &str, bool, Option<&str>, &str)> = found
            .iter()
            .map(|d| {
                (
                    d.name.as_str(),
                    d.block.as_str(),
                    d.constant,
                    d.address.as_deref(),
                    d.kind.as_str(),
                )
            })
            .collect();
        assert_eq!(
            short,
            vec![
                ("a", "VAR", false, None, "INT"),
                ("b", "VAR", false, None, "INT"),
                ("Lamp", "VAR", false, Some("%QX0.1"), "BOOL"),
                ("Size", "VAR", true, None, "DINT"),
                ("x", "VAR_INPUT", false, None, "ARRAY [0..2] OF REAL"),
            ]
        );
        assert_eq!(found[2].line, 4);
    }

    #[test]
    fn a_case_without_else_is_found_also_inside_others() {
        let source = "CASE a OF\n1: x := 1;\nELSE\n  CASE b OF\n  2: IF c THEN y := 1; ELSE y := 2; END_IF\n  END_CASE\nEND_CASE\n";
        let found = cases_without_else(source);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].1, 4);
    }

    #[test]
    fn divisions_by_zero_and_by_unchecked_integers_are_found() {
        let source = "PROGRAM P\nVAR\n    n, m, k : INT;\n    r : REAL;\nEND_VAR\nVAR CONSTANT\n    C : INT := 4;\nEND_VAR\nx := a / 0;\nx := a / n;\nIF m <> 0 THEN x := a MOD m; END_IF\nx := a / r + a / C + a / ABS(k) + a / 2;\nx := a / k;\nEND_PROGRAM\n";
        let found: Vec<(usize, String, bool)> = divisions(source)
            .into_iter()
            .map(|d| (d.line, d.divisor, d.literal))
            .collect();
        assert_eq!(
            found,
            vec![
                (9, "0".into(), true),
                (10, "n".into(), false),
                (13, "k".into(), false)
            ]
        );
    }

    #[test]
    fn loops_without_a_safe_end_are_found() {
        let source = "WHILE Run DO\n  x := x + 1;\nEND_WHILE\nWHILE i < 10 DO\n  i := i + 1;\nEND_WHILE\nWHILE TRUE DO\n  IF x THEN EXIT; END_IF\nEND_WHILE\nREPEAT\n  y := y + 1;\nUNTIL Done\nEND_REPEAT\nREPEAT\n  T(IN := TRUE);\nUNTIL T.Q\nEND_REPEAT\nFOR i := 1 TO 10 BY 0 DO\nEND_FOR\n";
        let found: Vec<(usize, String)> = unsafe_loops(source)
            .into_iter()
            .map(|f| (f.1, f.2))
            .collect();
        assert_eq!(
            found,
            vec![
                (1, "WHILE Run".into()),
                (10, "UNTIL Done".into()),
                (18, "FOR … BY 0".into())
            ]
        );
    }

    #[test]
    fn a_comment_allows_a_finding_on_its_line_or_the_next() {
        let source = "x := a / n; (* procerion:allow division *)\n// procerion:allow\ny := b / m;\nz := c / k; (* procerion:allow loop *)\n";
        assert!(allowed(source, 1, Rule::Division));
        assert!(allowed(source, 3, Rule::Division));
        assert!(!allowed(source, 4, Rule::Division));
        assert!(allowed(source, 4, Rule::Loop));
    }

    /// The rules over a whole project: a global written from two tasks, an output written from two
    /// programs, an unused variable and function block, a CASE without ELSE; a rule switched off
    /// leaves its findings out.
    #[test]
    fn the_project_is_analysed_with_its_tasks() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n    Count : INT;\n    Spare : INT;\nEND_VAR\nCount := Count + 1;\nShared := Count;\nLamp := TRUE;\nCASE Count OF\n1: Count := 2;\nEND_CASE\nEND_PROGRAM\n".into();
        let mut gvl = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "",
        );
        gvl.source = "VAR_GLOBAL\n    Shared : INT;\n    Lamp AT %QX0.0 : BOOL;\nEND_VAR\n".into();
        studio.objects.push(gvl);
        let mut fast = objects::Object::new(
            None,
            "Fast".into(),
            objects::Kind::Program,
            objects::Language::St,
            "",
        );
        fast.source = "PROGRAM Fast\nShared := 0;\nLamp := FALSE;\nEND_PROGRAM\n".into();
        studio.objects.push(fast);
        let mut block = objects::Object::new(
            None,
            "Helper".into(),
            objects::Kind::FunctionBlock,
            objects::Language::St,
            "",
        );
        block.source = "FUNCTION_BLOCK Helper\nEND_FUNCTION_BLOCK\n".into();
        studio.objects.push(block);
        studio.runtime.task.set_calls(vec![crate::task::Call {
            program: "Main".into(),
            instance: "MainInstance".into(),
        }]);
        let fast_task = studio.runtime.task.add_task().unwrap();
        studio.runtime.task.set_calls_of(
            fast_task,
            vec![crate::task::Call {
                program: "Fast".into(),
                instance: "FastInstance".into(),
            }],
        );

        let findings = studio.run_static_analysis();
        let seen: Vec<(Rule, String)> = findings
            .iter()
            .map(|f| (f.rule, f.message.clone()))
            .collect();
        let has = |rule: Rule, part: &str| seen.iter().any(|(r, m)| *r == rule && m.contains(part));
        assert!(has(Rule::MultiTask, "Shared"), "{seen:#?}");
        assert!(has(Rule::DoubleOutput, "Lamp"), "{seen:#?}");
        assert!(has(Rule::Unused, "Spare"), "{seen:#?}");
        assert!(!has(Rule::Unused, "Count"), "{seen:#?}");
        assert!(has(Rule::UnusedPou, "Helper"), "{seen:#?}");
        assert!(has(Rule::CaseElse, "CASE"), "{seen:#?}");

        let mut off = BTreeSet::new();
        off.insert(Rule::Unused);
        studio.set_analysis_off(off);
        assert!(studio
            .run_static_analysis()
            .iter()
            .all(|f| f.rule != Rule::Unused));
    }
}
