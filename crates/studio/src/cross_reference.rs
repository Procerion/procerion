//! Cross reference over the whole project (Studio 0.999.332): every place a variable is declared,
//! read, written or called, in ST, FBD, LD and SFC, and the bindings of the HMI, alarms, recipes,
//! data sources, the symbol configuration and the traces. Names are matched as IEC 61131-3 does,
//! without regard to case; a variable of a program is found bare inside that program and as
//! `<instance>.<name>` outside it, a global variable bare everywhere a POU does not declare one of
//! the same name.
use st_language::{lex, Dialect, Kind};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Access {
    Declaration,
    Read,
    Write,
    ReadWrite,
    Call,
}

impl Access {
    pub const ALL: [Access; 5] = [
        Self::Declaration,
        Self::Read,
        Self::Write,
        Self::ReadWrite,
        Self::Call,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Declaration => crate::i18n::tr("Deklarasjon"),
            Self::Read => crate::i18n::tr("Lesing"),
            Self::Write => crate::i18n::tr("Skriving"),
            Self::ReadWrite => crate::i18n::tr("Lesing og skriving"),
            Self::Call => crate::i18n::tr("Kall"),
        }
    }

    /// Whether a filter on `self` shows a use of `access` (read and write both show ReadWrite).
    pub fn shows(self, access: Access) -> bool {
        self == access || (access == Self::ReadWrite && matches!(self, Self::Read | Self::Write))
    }
}

/// Where a use is; the Studio opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A text: Main of a device, an object's source or declarations, an FBD Execute block.
    Main {
        owner: Option<u64>,
        range: Range<usize>,
    },
    Object {
        index: usize,
        declarations: bool,
        range: Range<usize>,
    },
    Execute {
        index: usize,
        network: u64,
        block: u64,
        range: Range<usize>,
    },
    Fbd {
        index: usize,
        network: u64,
        block: u64,
    },
    Ld {
        index: usize,
        network: usize,
    },
    Sfc {
        index: usize,
    },
    Visualization {
        index: usize,
    },
    Alarms {
        device: u64,
    },
    Recipes {
        device: u64,
        index: usize,
    },
    DataSources {
        device: u64,
    },
    Symbols {
        device: u64,
    },
    Trace {
        device: u64,
        index: usize,
    },
    Extension {
        device: u64,
        id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Use {
    pub access: Access,
    pub place: Place,
    /// Where, for the list: «PLC / Main · line 12», «HMI Overview», …
    pub location: String,
    /// The line or the binding, for the list.
    pub text: String,
}

/// The variable asked about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    /// The POU that declares it; None: a global variable.
    pub owner: Option<String>,
    /// The instances of the owner the tasks call (`MainInstance`), for paths from outside.
    pub instances: Vec<String>,
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The first name of a path: `Motor` of `Motor.Speed` or `Motor[2]`.
pub fn root(path: &str) -> &str {
    let path = path.trim();
    &path[..path.find(['.', '[']).unwrap_or(path.len())]
}

/// Whether the text is a literal (a number, TRUE/FALSE, a typed or time literal, a string).
pub fn literal(value: &str) -> bool {
    let value = value.trim();
    value.is_empty()
        || value.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '\'' | '"'))
        || value.contains('#')
        || same(value, "TRUE")
        || same(value, "FALSE")
}

impl Target {
    /// Whether a text in `pou` (None: outside any POU) may name the variable bare.
    pub fn bare_in(&self, pou: Option<&str>) -> bool {
        match (&self.owner, pou) {
            (None, _) => true,
            (Some(owner), Some(pou)) => same(owner, pou),
            (Some(_), None) => false,
        }
    }

    /// Whether a value written in `pou` names the variable (`Count`, `Count.X`, `Count[1]`).
    pub fn named_in(&self, value: &str, pou: Option<&str>) -> bool {
        !literal(value)
            && !value.trim().starts_with('@')
            && self.bare_in(pou)
            && same(root(value), &self.name)
    }

    /// Whether a full path from outside the program names the variable: `MainInstance.Count`
    /// (or below it) for a program's variable, `Count` for a global one.
    pub fn path(&self, path: &str) -> bool {
        let path = path.trim();
        let rest = match &self.owner {
            None => path,
            Some(_) => {
                let Some(rest) = self.instances.iter().find_map(|instance| {
                    let head = path.get(..instance.len())?;
                    (same(head, instance) && path[instance.len()..].starts_with('.'))
                        .then(|| &path[instance.len() + 1..])
                }) else {
                    return false;
                };
                rest
            }
        };
        same(root(rest), &self.name)
    }
}

/// One use found in a text: access, char range, line (from 1) and the line's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextUse {
    pub access: Access,
    pub range: Range<usize>,
    pub line: usize,
    pub text: String,
}

/// The uses of `name` (bare, not after a `.`) in ST `source`: declarations in VAR blocks,
/// assignments (`:=`, the target of `=>`, `FOR x :=`), calls (`x(`) and reads; a formal parameter
/// name in a call (`F(x := …)`) is not a use. `expression` is a text without VAR blocks or
/// statements of its own (a transition condition), where everything is a read.
pub fn st_uses(source: &str, name: &str, expression: bool) -> Vec<TextUse> {
    st_names(source, Some(name), expression)
        .into_iter()
        .map(|(_, found)| found)
        .collect()
}

/// Every bare name in `source` (see [`st_uses`]), or only `only`, with its use.
pub fn st_names(source: &str, only: Option<&str>, expression: bool) -> Vec<(String, TextUse)> {
    // Char offset and line of a byte, counted forward from the last one asked.
    let mut counted = (0usize, 0usize, 1usize);
    let mut position = |byte: usize| {
        let (from, chars, lines) = counted;
        let part = &source[from..byte];
        counted = (
            byte,
            chars + part.chars().count(),
            lines + part.matches('\n').count(),
        );
        (counted.1, counted.2)
    };
    let mut tokens: Vec<(Kind, &str, Range<usize>)> = Vec::new();
    for token in lex(source, Dialect::Portable) {
        if matches!(token.kind, Kind::Whitespace | Kind::Comment) {
            continue;
        }
        // `:=` and `=>` may come as two operator characters.
        if let Some(last) = tokens.last_mut() {
            let joined = &source[last.2.start..token.bytes.end];
            if last.2.end == token.bytes.start && matches!(joined, ":=" | "=>") {
                last.1 = joined;
                last.2.end = token.bytes.end;
                continue;
            }
        }
        tokens.push((token.kind, &source[token.bytes.clone()], token.bytes));
    }
    let mut found = Vec::new();
    let mut declarations = false;
    // Per open parenthesis: whether it opens a call.
    let mut parens: Vec<bool> = Vec::new();
    for (index, (kind, text, bytes)) in tokens.iter().enumerate() {
        let previous = index.checked_sub(1).map(|i| tokens[i].1);
        match *kind {
            Kind::Keyword => {
                let upper = text.to_ascii_uppercase();
                if upper == "END_VAR" {
                    declarations = false;
                } else if upper == "VAR" || upper.starts_with("VAR_") {
                    declarations = true;
                }
                continue;
            }
            _ if *text == "(" => {
                let call = index > 0 && tokens[index - 1].0 == Kind::Identifier;
                parens.push(call);
                continue;
            }
            _ if *text == ")" => {
                parens.pop();
                continue;
            }
            Kind::Identifier => {}
            _ => continue,
        }
        if only.is_some_and(|name| !same(text, name)) || previous == Some(".") {
            continue;
        }
        // The end of the path: `.member` and `[ … ]`.
        let mut next = index + 1;
        loop {
            match tokens.get(next).map(|t| t.1) {
                Some(".")
                    if tokens
                        .get(next + 1)
                        .is_some_and(|t| t.0 == Kind::Identifier) =>
                {
                    next += 2
                }
                Some("[") => {
                    let mut depth = 0;
                    while let Some(token) = tokens.get(next) {
                        match token.1 {
                            "[" => depth += 1,
                            "]" => depth -= 1,
                            _ => {}
                        }
                        next += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                }
                _ => break,
            }
        }
        let after = tokens.get(next).map(|t| t.1);
        let in_call = parens.last() == Some(&true);
        let access = if declarations && !expression {
            if matches!(after, Some(":") | Some(",")) || after.is_some_and(|a| same(a, "AT")) {
                Access::Declaration
            } else {
                Access::Read
            }
        } else if in_call
            && matches!(previous, Some("(") | Some(","))
            && matches!(after, Some(":=") | Some("=>"))
        {
            // A formal parameter of a call, not the variable.
            continue;
        } else if expression {
            Access::Read
        } else if previous == Some("=>") || after == Some(":=") {
            Access::Write
        } else if after == Some("(") && next == index + 1 {
            Access::Call
        } else {
            Access::Read
        };
        let (start, line) = position(bytes.start);
        let line_start = source[..bytes.start].rfind('\n').map_or(0, |i| i + 1);
        let line_end = source[bytes.start..]
            .find('\n')
            .map_or(source.len(), |i| bytes.start + i);
        found.push((
            text.to_string(),
            TextUse {
                access,
                range: start..start + text.chars().count(),
                line,
                text: source[line_start..line_end]
                    .trim()
                    .chars()
                    .take(160)
                    .collect(),
            },
        ));
    }
    found
}

/// Whether `source` declares `name` as its own variable: in a VAR block other than VAR_EXTERNAL
/// and VAR_GLOBAL (those name a global variable).
pub fn declares_own(source: &str, name: &str) -> bool {
    let mut block = String::new();
    let mut tokens = lex(source, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .peekable();
    while let Some(token) = tokens.next() {
        let text = &source[token.bytes.clone()];
        if token.kind == Kind::Keyword {
            let upper = text.to_ascii_uppercase();
            if upper == "END_VAR" {
                block.clear();
            } else if upper == "VAR" || upper.starts_with("VAR_") {
                block = upper;
            }
            continue;
        }
        if token.kind == Kind::Identifier
            && !block.is_empty()
            && block != "VAR_EXTERNAL"
            && block != "VAR_GLOBAL"
            && same(text, name)
            && tokens
                .peek()
                .is_some_and(|next| matches!(&source[next.bytes.clone()], ":" | ","))
        {
            return true;
        }
    }
    false
}

/// Whether `source` declares `name` in one of its VAR blocks.
pub fn declares(source: &str, name: &str) -> bool {
    st_uses(source, name, false)
        .iter()
        .any(|u| u.access == Access::Declaration)
}

/// The uses in an FBD network's blocks (Execute blocks are texts, see [`st_uses`]).
pub fn fbd_uses(
    target: &Target,
    pou: &str,
    graph: &crate::fbd::Graph,
) -> Vec<(Access, u64, String)> {
    let mut found = Vec::new();
    for block in &graph.blocks {
        let mut add = |access: Access, text: String| found.push((access, block.id, text));
        match block.kind {
            crate::fbd::BlockKind::Input if target.named_in(&block.binding, Some(pou)) => {
                add(
                    Access::Read,
                    format!("{} {}", crate::i18n::tr("Inngang"), block.binding),
                );
            }
            crate::fbd::BlockKind::Output if target.named_in(&block.binding, Some(pou)) => {
                add(
                    Access::Write,
                    format!("{} {}", crate::i18n::tr("Utgang"), block.binding),
                );
            }
            _ => {}
        }
        for (pin, value) in &block.input_values {
            if target.named_in(value, Some(pou)) {
                add(Access::Read, format!("{} · {pin} = {value}", block.name));
            }
        }
        for (pin, value) in &block.output_values {
            if target.named_in(value, Some(pou)) {
                add(Access::Write, format!("{} · {pin} → {value}", block.name));
            }
        }
        for (pin, value) in &block.port_bindings {
            if target.named_in(value, Some(pou)) {
                add(
                    Access::ReadWrite,
                    format!("{} · {pin} ⇄ {value}", block.name),
                );
            }
        }
    }
    found
}

/// The uses in an LD network (rung).
pub fn ld_uses(target: &Target, pou: &str, rung: &crate::ladder::Rung) -> Vec<(Access, String)> {
    let mut found = Vec::new();
    let named = |value: &str| target.named_in(value, Some(pou));
    for contact in rung.contacts() {
        if named(&contact.variable) {
            let mark = if contact.normally_closed {
                "-|/|-"
            } else {
                "-| |-"
            };
            found.push((Access::Read, format!("{mark} {}", contact.variable)));
        }
    }
    for (output, coil) in rung.all_coils() {
        if coil.writes() && named(output) {
            found.push((Access::Write, format!("-( )- {output}")));
        }
    }
    if let Some(comparison) = &rung.comparison {
        for operand in [&comparison.left, &comparison.right] {
            if named(operand) {
                found.push((
                    Access::Read,
                    format!(
                        "{} {} {}",
                        comparison.left,
                        comparison.operator.symbol(),
                        comparison.right
                    ),
                ));
            }
        }
    }
    if let Some(timer) = &rung.timer {
        if named(&timer.elapsed) {
            found.push((
                Access::Write,
                format!("{} ET → {}", crate::i18n::tr("Tidtaker"), timer.elapsed),
            ));
        }
    }
    for counter in rung.all_counters() {
        if named(&counter.value) {
            found.push((
                Access::Write,
                format!("{} CV → {}", crate::i18n::tr("Teller"), counter.value),
            ));
        }
        for input in [&counter.control, &counter.down, &counter.load] {
            if named(input) {
                found.push((
                    Access::Read,
                    format!("{} {input}", crate::i18n::tr("Teller")),
                ));
            }
        }
    }
    for block in rung.all_boxes() {
        if named(&block.instance) {
            found.push((
                Access::Call,
                format!("{} : {}", block.instance, block.type_name),
            ));
        }
        for (pin, value) in &block.inputs {
            if named(value) {
                found.push((
                    Access::Read,
                    format!("{} · {pin} = {value}", block.type_name),
                ));
            }
        }
        for (pin, value) in &block.outputs {
            if named(value) {
                found.push((
                    Access::Write,
                    format!("{} · {pin} → {value}", block.type_name),
                ));
            }
        }
    }
    found
}

/// The uses in an SFC chart (macro steps included): BOOL actions write, code actions and
/// transition conditions are texts.
pub fn sfc_uses(target: &Target, pou: &str, chart: &crate::sfc::Chart) -> Vec<(Access, String)> {
    let mut found = Vec::new();
    let name = &target.name;
    if target.bare_in(Some(pou)) {
        for used in st_uses(&chart.reset, name, true) {
            found.push((used.access, format!("Reset: {}", used.text)));
        }
    }
    collect_sfc(target, pou, chart, &mut found);
    found
}

fn collect_sfc(
    target: &Target,
    pou: &str,
    chart: &crate::sfc::Chart,
    found: &mut Vec<(Access, String)>,
) {
    let bare = target.bare_in(Some(pou));
    for step in &chart.steps {
        for action in &step.actions {
            match &action.target {
                crate::sfc::Target::Variable(variable) if target.named_in(variable, Some(pou)) => {
                    found.push((
                        Access::Write,
                        format!("{} · {:?} {variable}", step.name, action.qualifier),
                    ));
                }
                crate::sfc::Target::Code(code) if bare => {
                    for used in st_uses(code, &target.name, false) {
                        found.push((used.access, format!("{} · {}", step.name, used.text)));
                    }
                }
                _ => {}
            }
        }
        if let Some(body) = &step.body {
            collect_sfc(target, pou, body, found);
        }
    }
    if bare {
        for transition in &chart.transitions {
            if !st_uses(&transition.condition, &target.name, true).is_empty() {
                found.push((
                    Access::Read,
                    format!(
                        "{} {}",
                        crate::i18n::tr("Overgang"),
                        transition.condition.trim()
                    ),
                ));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accesses(source: &str, name: &str) -> Vec<(Access, usize)> {
        st_uses(source, name, false)
            .into_iter()
            .map(|u| (u.access, u.line))
            .collect()
    }

    #[test]
    fn a_text_gives_declarations_reads_writes_and_calls() {
        let source = "PROGRAM Main\nVAR\n    Count : INT := 0;\n    Timer : TON;\n    Lamp AT %QX0.0 : BOOL;\nEND_VAR\n\
                      Count := Count + 1; (* Count in a comment *)\n\
                      Timer(IN := Count > 5, PT := T#1s);\n\
                      Lamp := Timer.Q;\n\
                      Motor.Count := 3;\n\
                      F(Count := 1, Out => Count);\n\
                      FOR Count := 1 TO 3 DO END_FOR;\nEND_PROGRAM\n";
        assert_eq!(
            accesses(source, "count"),
            [
                (Access::Declaration, 3),
                (Access::Write, 7),
                (Access::Read, 7),
                (Access::Read, 8),
                (Access::Write, 11),
                (Access::Write, 12),
            ]
        );
        assert_eq!(
            accesses(source, "Timer"),
            [
                (Access::Declaration, 4),
                (Access::Call, 8),
                (Access::Read, 9)
            ]
        );
        assert_eq!(
            accesses(source, "Lamp"),
            [(Access::Declaration, 5), (Access::Write, 9)]
        );
        assert!(declares(source, "LAMP") && !declares(source, "Motor"));
        // A condition is only read.
        assert_eq!(
            st_uses("Count > 3 AND Lamp", "Count", true)[0].access,
            Access::Read
        );
    }

    #[test]
    fn paths_from_outside_name_the_variable_of_its_instance_or_the_global() {
        let local = Target {
            name: "Count".into(),
            owner: Some("Main".into()),
            instances: vec!["MainInstance".into()],
        };
        assert!(local.path("MAININSTANCE.COUNT"));
        assert!(local.path("MainInstance.Count.Value"));
        assert!(local.path("MainInstance.Count[2]"));
        assert!(!local.path("MainInstance.Counter"));
        assert!(!local.path("Other.Count"));
        assert!(!local.path("Count"));
        assert!(local.named_in("Count.Q", Some("MAIN")) && !local.named_in("Count", Some("Other")));
        assert!(!local.named_in("16#FF", Some("Main")) && !local.named_in("TRUE", Some("Main")));
        let global = Target {
            name: "Alarm".into(),
            owner: None,
            instances: Vec::new(),
        };
        assert!(
            global.path("alarm")
                && global.named_in("Alarm", Some("Any"))
                && global.named_in("Alarm", None)
        );
    }

    #[test]
    fn diagrams_give_their_reads_writes_and_calls() {
        let target = Target {
            name: "Start".into(),
            owner: Some("Main".into()),
            instances: Vec::new(),
        };
        let rung = crate::ladder::Rung {
            branches: vec![crate::ladder::Branch {
                contacts: vec![crate::ladder::Contact::on("Start", false)],
            }],
            output: "Start".into(),
            ..Default::default()
        };
        assert_eq!(
            ld_uses(&target, "Main", &rung)
                .into_iter()
                .map(|u| u.0)
                .collect::<Vec<_>>(),
            [Access::Read, Access::Write]
        );
        let chart = crate::sfc::Chart {
            reset: "Start AND NOT Stop".into(),
            ..Default::default()
        };
        assert_eq!(
            sfc_uses(&target, "Main", &chart),
            [(Access::Read, "Reset: Start AND NOT Stop".into())]
        );
        assert!(sfc_uses(&target, "Other", &chart).is_empty());
    }
}
