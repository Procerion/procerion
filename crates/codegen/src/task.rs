//! SPDX-License-Identifier: MIT OR Apache-2.0
//!
//! The device's tasks, each with ordered, explicitly named program calls. The first task keeps
//! the fields older projects have; further tasks are in `more`. From runtime v0.18 each task
//! runs on its own thread; older runtimes run them one after another on a base cycle (the
//! shortest interval), each task every n-th cycle, in priority order (0 first).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub program: String,
    pub instance: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub interval_ms: u32,
    #[serde(default = "default_name")]
    pub name: String,
    #[serde(default = "default_instance")]
    pub instance: String,
    /// 0 (highest) – 31, as in IEC 61131-3 and CODESYS. Plain values before the tables (TOML).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Kind::is_cyclic")]
    pub kind: Kind,
    /// An event task's BOOL variable (`SINGLE`), for example `Main_1.Start` or a global.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event: String,
    /// The task that exchanges the I/O and the buses (runtime v0.19); `None` lets the runtime
    /// pick the shortest interval, as CODESYS does when no bus cycle task is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bus_task: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Call>,
    /// The tasks after the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Task>,
}
/// The task types, as in CODESYS. Event and freewheeling tasks need runtime v0.20.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Every interval.
    #[default]
    Cyclic,
    /// On each rising edge of a BOOL variable (`SINGLE`).
    Event,
    /// Again as soon as the previous run has ended (after a 1 ms pause).
    Freewheeling,
}
impl Kind {
    fn is_cyclic(&self) -> bool {
        *self == Self::Cyclic
    }
}
/// One task: the first one as well as the others.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub name: String,
    pub interval_ms: u32,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: u8,
    #[serde(default, skip_serializing_if = "Kind::is_cyclic")]
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub event: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Call>,
}
impl Task {
    /// Its TASK declaration in the CONFIGURATION.
    pub fn declaration(&self) -> String {
        match self.kind {
            Kind::Cyclic => format!("TASK {}(INTERVAL := T#{}ms, PRIORITY := {});\n", self.name, self.interval_ms, self.priority),
            Kind::Event => format!("TASK {}(SINGLE := {}, PRIORITY := {});\n", self.name, self.event, self.priority),
            Kind::Freewheeling => format!("TASK {}(PRIORITY := {});\n", self.name, self.priority),
        }
    }
}
fn is_zero(value: &u8) -> bool {
    *value == 0
}
pub const MAX_TASKS: usize = 16;
pub const MAX_PRIORITY: u8 = 31;
fn default_name() -> String {
    "MainTask".into()
}
fn default_instance() -> String {
    "MainInstance".into()
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            interval_ms: 100,
            name: default_name(),
            instance: default_instance(),
            program: None,
            calls: Vec::new(),
            priority: 0,
            kind: Kind::Cyclic,
            event: String::new(),
            bus_task: None,
            more: Vec::new(),
        }
    }
}
#[derive(Clone, Debug)]
pub struct Finding {
    pub call: Option<usize>,
    pub message: String,
}
pub fn valid_reference(program: &str) -> bool {
    program == "@main"
        || (program.trim() == program && crate::check_name(program).is_ok())
}
fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().enumerate().all(|(index, ch)| {
            ch == b'_' || ch.is_ascii_alphabetic() || (index > 0 && ch.is_ascii_digit())
        })
}
impl Settings {
    /// Every task's calls, task by task: the program instances of the build.
    pub fn entries(&self) -> Vec<Call> {
        let mut calls = self.primary_calls();
        for task in &self.more {
            calls.extend(task.calls.iter().cloned());
        }
        calls
    }
    pub fn task_count(&self) -> usize {
        1 + self.more.len()
    }
    /// Task `index` (0 is the first).
    pub fn task(&self, index: usize) -> Option<Task> {
        if index == 0 {
            return Some(Task {
                name: self.name.clone(),
                interval_ms: self.interval_ms,
                priority: self.priority,
                kind: self.kind,
                event: self.event.clone(),
                calls: self.primary_calls(),
            });
        }
        self.more.get(index - 1).cloned()
    }
    pub fn tasks(&self) -> Vec<Task> {
        (0..self.task_count()).filter_map(|index| self.task(index)).collect()
    }
    /// Replaces task `index`; the first task keeps an old project's format until its calls change.
    pub fn set_task(&mut self, index: usize, task: Task) {
        // A renamed bus cycle task stays the bus cycle task.
        if let Some(old) = self.task(index) {
            if self.bus_task.as_ref().is_some_and(|bus| bus.eq_ignore_ascii_case(&old.name)) {
                self.bus_task = Some(task.name.clone());
            }
        }
        if index == 0 {
            self.name = task.name;
            self.interval_ms = task.interval_ms;
            self.priority = task.priority;
            self.kind = task.kind;
            self.event = task.event;
            if task.calls != self.primary_calls() {
                self.set_calls(task.calls);
            }
        } else if let Some(slot) = self.more.get_mut(index - 1) {
            *slot = task;
        }
    }
    pub fn calls_of(&self, index: usize) -> Vec<Call> {
        self.task(index).map(|task| task.calls).unwrap_or_default()
    }
    pub fn set_calls_of(&mut self, index: usize, calls: Vec<Call>) {
        if let Some(mut task) = self.task(index) {
            task.calls = calls;
            self.set_task(index, task);
        }
    }
    /// Where task `index`'s calls start in [`Self::entries`].
    pub fn call_offset(&self, index: usize) -> usize {
        (0..index.min(self.task_count())).map(|task| self.calls_of(task).len()).sum()
    }
    /// The task and its own call number for call `global` of [`Self::entries`].
    pub fn locate(&self, global: usize) -> Option<(usize, usize)> {
        let mut start = 0;
        for task in 0..self.task_count() {
            let count = self.calls_of(task).len();
            if global < start + count {
                return Some((task, global - start));
            }
            start += count;
        }
        None
    }
    /// Adds a task with a free name, the first task's interval and priority 1; its index.
    pub fn add_task(&mut self) -> Option<usize> {
        if self.task_count() >= MAX_TASKS {
            return None;
        }
        let taken: Vec<String> = self.tasks().iter().map(|task| task.name.to_ascii_uppercase()).collect();
        let name = (2..)
            .map(|number| format!("Task{number}"))
            .find(|name| !taken.contains(&name.to_ascii_uppercase()))?;
        self.more.push(Task { name, interval_ms: self.interval_ms, priority: 1, kind: Kind::Cyclic, event: String::new(), calls: Vec::new() });
        Some(self.more.len())
    }
    /// Removes a task after the first, with its calls.
    pub fn remove_task(&mut self, index: usize) -> bool {
        if index == 0 || index > self.more.len() {
            return false;
        }
        let removed = self.more.remove(index - 1);
        if self.bus_task.as_ref().is_some_and(|bus| bus.eq_ignore_ascii_case(&removed.name)) {
            self.bus_task = None;
        }
        true
    }
    /// The task chosen to exchange the I/O and the buses, if it is one of the tasks.
    pub fn chosen_bus_task(&self) -> Option<usize> {
        let name = self.bus_task.as_ref()?;
        self.tasks().iter().position(|task| task.name.eq_ignore_ascii_case(name))
    }
    /// The task the runtime picks when none is chosen: among the tasks that call programs the
    /// shortest interval, then the most urgent priority, then the first.
    pub fn automatic_bus_task(&self) -> Option<usize> {
        self.tasks()
            .iter()
            .enumerate()
            .filter(|(_, task)| !task.calls.is_empty() && task.kind == Kind::Cyclic)
            .min_by_key(|(index, task)| (task.interval_ms, task.priority, *index))
            .map(|(index, _)| index)
            .or_else(|| {
                self.tasks()
                    .iter()
                    .position(|task| !task.calls.is_empty() && task.kind == Kind::Freewheeling)
            })
    }
    /// The bus cycle task the next build runs with.
    pub fn bus_task_index(&self) -> Option<usize> {
        self.chosen_bus_task().or_else(|| self.automatic_bus_task())
    }
    /// The runtime's base cycle: the shortest interval of the cyclic tasks that call programs.
    pub fn base_cycle_ms(&self) -> u32 {
        self.tasks()
            .iter()
            .filter(|task| !task.calls.is_empty() && task.kind == Kind::Cyclic)
            .map(|task| task.interval_ms)
            .min()
            .unwrap_or(self.interval_ms)
            .max(1)
    }
    /// Notes on timing that do not stop a build: an interval that is not a multiple of the base
    /// cycle runs rounded to one.
    pub fn timing_notes(&self) -> Vec<String> {
        let base = self.base_cycle_ms();
        self.tasks()
            .iter()
            .filter(|task| !task.calls.is_empty() && task.kind == Kind::Cyclic && task.interval_ms % base != 0)
            .map(|task| {
                let every = ((task.interval_ms + base / 2) / base).max(1);
                procerion_i18n::format(
                    "{}: {} ms is not a multiple of the base cycle {} ms; the runtime runs it every {} ms.",
                    &[&task.name, &task.interval_ms.to_string(), &base.to_string(), &(every * base).to_string()],
                )
            })
            .collect()
    }
    /// The first task's own calls.
    pub fn primary_calls(&self) -> Vec<Call> {
        if !self.calls.is_empty() {
            return self.calls.clone();
        }
        self.program
            .as_ref()
            .map(|program| {
                vec![Call {
                    program: program.clone(),
                    instance: self.instance.clone(),
                }]
            })
            .unwrap_or_default()
    }
    pub fn has_calls(&self) -> bool {
        !self.calls.is_empty() || self.program.is_some() || self.more.iter().any(|task| !task.calls.is_empty())
    }
    pub fn set_calls(&mut self, calls: Vec<Call>) {
        self.program = None;
        self.calls = calls;
    }
    /// Lets task `index` call `program`. The first call of a project takes Main along
    /// (`main`): until then Main ran because it was the only program, and it goes on under the
    /// instance name it had.
    pub fn add_call(&mut self, index: usize, program: &str, main: bool) -> bool {
        if main && !self.has_calls() && program != "@main" {
            self.set_calls(vec![Call { program: "@main".into(), instance: self.instance.clone() }]);
        }
        let instance = if program == "@main" && !self.entries().iter().any(|call| call.instance.eq_ignore_ascii_case(&self.instance)) {
            self.instance.clone()
        } else {
            self.suggested_instance(program)
        };
        let mut calls = self.calls_of(index);
        if index >= self.task_count() || calls.len() >= 32 {
            return false;
        }
        calls.push(Call { program: program.into(), instance });
        if index == 0 {
            self.set_calls(calls);
        } else {
            self.set_calls_of(index, calls);
        }
        true
    }
    pub fn suggested_instance(&self, program: &str) -> String {
        let base = if program == "@main" { "Main" } else { program };
        let base: String = base.chars().take(40).collect();
        for index in 1..=33 {
            let name = format!("{base}_{index}");
            if !self
                .entries()
                .iter()
                .any(|call| call.instance.eq_ignore_ascii_case(&name))
            {
                return name;
            }
        }
        unreachable!("at most 32 calls")
    }
    /// The CONFIGURATION for the build: `programs` are (program type, instance) in the order of
    /// [`Self::entries`]. Tasks without calls are left out; the others are declared in priority
    /// order, which is the order the runtime runs them in a cycle.
    pub fn configuration(&self, programs: &[(String, String)]) -> Result<String, String> {
        self.validate()?;
        let mut tasks: Vec<(usize, Task)> = self.tasks().into_iter().enumerate().collect();
        tasks.sort_by_key(|(index, task)| (task.priority, *index));
        let mut source = String::from("\n");
        if let Some(bus) = self.chosen_bus_task().and_then(|index| self.task(index)) {
            // Read by the Procerion toolchain (runtime v0.19); a plain comment to STruC++.
            source.push_str(&format!("// procerion:bus_task {}\n", bus.name));
        }
        source.push_str("CONFIGURATION Config0\nRESOURCE Res0 ON PLC\n");
        let mut lines = String::new();
        let mut declared = false;
        for (index, task) in &tasks {
            let start = self.call_offset(*index);
            let own = programs.get(start..start + task.calls.len()).unwrap_or_default();
            if own.is_empty() {
                continue;
            }
            declared |= *index == 0;
            source.push_str(&task.declaration());
            for (program, instance) in own {
                crate::check_name(program)?;
                crate::check_name(instance)?;
                lines.push_str(&format!("PROGRAM {instance} WITH {} : {program};\n", task.name));
            }
        }
        // Programs past the tasks' calls run in the first task, declared if it has none.
        let rest = programs.get(self.entries().len()..).unwrap_or_default();
        if !rest.is_empty() && !declared {
            source.push_str(&self.task(0).map(|task| task.declaration()).unwrap_or_default());
        }
        for (program, instance) in rest {
            crate::check_name(program)?;
            crate::check_name(instance)?;
            lines.push_str(&format!("PROGRAM {instance} WITH {} : {program};\n", self.name));
        }
        source.push_str(&lines);
        source.push_str("END_RESOURCE\nEND_CONFIGURATION\n");
        Ok(source)
    }
    pub fn findings(&self) -> Vec<Finding> {
        let mut findings = Vec::new();
        for (kind, name) in [("Task", &self.name), ("Instance", &self.instance)] {
            if kind == "Instance" && self.has_calls() {
                continue;
            }
            if !identifier(name) {
                findings.push(Finding { call: None, message: format!("{kind} name must contain 1–64 ASCII letters, digits or underscores and cannot start with a digit.") });
            }
        }
        if !self.calls.is_empty() && self.program.is_some() {
            findings.push(Finding {
                call: None,
                message: "Task contains both legacy and new call bindings. Use only one format."
                    .into(),
            });
        }
        let mut names = std::collections::BTreeSet::new();
        let mut too_many = false;
        for (index, task) in self.tasks().iter().enumerate() {
            if index > 0 && !identifier(&task.name) {
                findings.push(Finding { call: None, message: format!("Task {}: the name must contain 1–64 ASCII letters, digits or underscores and cannot start with a digit.", index + 1) });
            }
            if !names.insert(task.name.to_ascii_uppercase()) {
                findings.push(Finding { call: None, message: format!("Task name '{}' is used twice. Task names must be unique.", task.name) });
            }
            if !(1..=60_000).contains(&task.interval_ms) {
                findings.push(Finding {
                    call: None,
                    message: if index == 0 { "Task interval must be between 1 and 60000 ms.".into() } else { format!("{}: the interval must be between 1 and 60000 ms.", task.name) },
                });
            }
            if task.kind == Kind::Event && !(task.event.split('.').all(identifier) && task.event.len() <= 128) {
                findings.push(Finding { call: None, message: format!("{}: an event task needs a BOOL variable, for example Main_1.Start or a global variable.", task.name) });
            }
            if task.priority > MAX_PRIORITY {
                findings.push(Finding { call: None, message: format!("{}: the priority must be 0–{MAX_PRIORITY}.", task.name) });
            }
            too_many |= task.calls.len() > 32 || (index == 0 && self.calls.len() > 32);
        }
        if let Some(bus) = &self.bus_task {
            match self.chosen_bus_task().and_then(|index| self.task(index)) {
                None => findings.push(Finding { call: None, message: format!("The bus cycle task '{bus}' is not one of the tasks.") }),
                Some(task) if task.kind == Kind::Event => findings.push(Finding { call: None, message: format!("The bus cycle task '{bus}' is an event task; choose a cyclic or freewheeling task.") }),
                Some(task) if task.calls.is_empty() => findings.push(Finding { call: None, message: format!("The bus cycle task '{bus}' calls no programs; add a call or let the runtime choose.") }),
                Some(_) => {}
            }
        }
        if self.task_count() > MAX_TASKS {
            findings.push(Finding { call: None, message: format!("A device supports at most {MAX_TASKS} tasks.") });
        }
        if too_many {
            findings.push(Finding {
                call: None,
                message: "A task supports at most 32 program calls.".into(),
            });
            return findings;
        }
        let mut instances = std::collections::BTreeMap::new();
        for (index, call) in self.entries().iter().enumerate() {
            if !identifier(&call.instance) {
                findings.push(Finding { call: Some(index), message: format!("Call {}: invalid program instance name. Use 1–64 ASCII letters, digits or underscores; start with a letter or underscore.", index+1) });
            } else if let Some(first) = instances.get(&call.instance.to_ascii_uppercase()) {
                findings.push(Finding { call: Some(index), message: format!("Call {}: instance '{}' duplicates call {}. Instance names must be unique across the tasks.", index+1, call.instance, first) });
            } else {
                instances.insert(call.instance.to_ascii_uppercase(), index + 1);
            }
            if !valid_reference(&call.program) {
                findings.push(Finding {
                    call: Some(index),
                    message: format!("Call {}: invalid program reference.", index + 1),
                });
            }
        }
        findings
    }
    pub fn validate(&self) -> Result<(), String> {
        self.findings()
            .into_iter()
            .next()
            .map_or(Ok(()), |finding| Err(finding.message))
    }
}
pub fn program_name(source: &str) -> Option<String> {
    let tokens = crate::lex::lex(source, crate::lex::Dialect::Portable);
    let mut program = false;
    for token in tokens.iter().filter(|token| {
        !matches!(
            token.kind,
            crate::lex::Kind::Whitespace | crate::lex::Kind::Comment
        )
    }) {
        let text = &source[token.bytes.clone()];
        if program {
            return (token.kind == crate::lex::Kind::Identifier).then(|| text.to_owned());
        }
        program = token.kind == crate::lex::Kind::Keyword && text.eq_ignore_ascii_case("PROGRAM");
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_first_call_takes_main_along_with_the_instance_it_had() {
        let mut task = Settings::default();
        assert!(task.add_call(0, "Pumps", true));
        let calls: Vec<_> = task.entries().into_iter().map(|call| (call.program, call.instance)).collect();
        assert_eq!(calls, [("@main".to_owned(), "MainInstance".to_owned()), ("Pumps".to_owned(), "Pumps_1".to_owned())]);
        let second = task.add_task().unwrap();
        assert!(task.add_call(second, "Fans", true));
        assert_eq!(task.calls_of(second).len(), 1);
        assert_eq!(task.entries().len(), 3, "Main only once");
        assert!(!task.add_call(7, "Fans", true));
        // Without a Main to run there is only the program; Main can come later.
        let mut task = Settings::default();
        assert!(task.add_call(0, "Pumps", false) && task.add_call(0, "@main", true));
        let calls: Vec<_> = task.entries().into_iter().map(|call| call.instance).collect();
        assert_eq!(calls, ["Pumps_1", "MainInstance"]);
        assert!(task.validate().is_ok());
    }
    #[test]
    fn program_name_ignores_comments_and_function_blocks() {
        assert_eq!(super::program_name("(* PROGRAM Wrong *) FUNCTION_BLOCK Drive END_FUNCTION_BLOCK PROGRAM Main END_PROGRAM"), Some("Main".into()));
        assert_eq!(
            super::program_name("VAR_GLOBAL Text:STRING:='PROGRAM Wrong'; END_VAR"),
            None
        );
    }
    #[test]
    fn instance_name_defaults_for_old_projects_and_rejects_invalid_identifiers() {
        assert_eq!(
            toml::from_str::<Settings>("interval_ms=100")
                .unwrap()
                .instance,
            "MainInstance"
        );
        for name in ["MotorControl", "_Cycle1", "M"] {
            Settings {
                instance: name.into(),
                ..Default::default()
            }
            .validate()
            .unwrap();
        }
        for name in [
            "",
            "1Motor",
            " Motor",
            "Motor ",
            "Motor-1",
            "x\nPROGRAM Evil",
            &"x".repeat(65),
        ] {
            assert!(Settings {
                instance: name.into(),
                ..Default::default()
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn diagnostics_collect_multiple_errors_with_call_numbers() {
        let settings = Settings {
            name: "".into(),
            interval_ms: 0,
            calls: vec![
                Call {
                    program: "Logic".into(),
                    instance: "Cycle".into(),
                },
                Call {
                    program: "Logic".into(),
                    instance: "cycle".into(),
                },
                Call {
                    program: "Bad reference".into(),
                    instance: "1Bad".into(),
                },
            ],
            ..Default::default()
        };
        let findings = settings.findings();
        assert_eq!(findings.len(), 5);
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.call.is_none())
                .count(),
            2
        );
        assert!(findings.iter().any(
            |finding| finding.call == Some(1) && finding.message.contains("duplicates call 1")
        ));
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.call == Some(2))
                .count(),
            2
        );
        assert!(settings.validate().is_err());
    }

    #[test]
    fn ordered_calls_migrate_legacy_settings_and_reject_duplicate_instances() {
        let mut settings: Settings =
            toml::from_str("interval_ms=100\nprogram='Logic'\ninstance='OldCycle'").unwrap();
        assert_eq!(
            settings.entries(),
            vec![Call {
                program: "Logic".into(),
                instance: "OldCycle".into()
            }]
        );
        let mut calls = settings.entries();
        calls.push(Call {
            program: "Logic".into(),
            instance: settings.suggested_instance("Logic"),
        });
        settings.set_calls(calls);
        assert!(settings.program.is_none());
        settings.validate().unwrap();
        assert_eq!(
            toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(),
            settings
        );
        settings.calls[1].instance = "oldcycle".into();
        assert!(settings.validate().unwrap_err().contains("unique"));
        settings.calls = (0..33)
            .map(|index| Call {
                program: "Logic".into(),
                instance: format!("Cycle{index}"),
            })
            .collect();
        assert!(settings.validate().unwrap_err().contains("32"));
    }

    #[test]
    fn task_name_is_defaulted_validated_and_persisted() {
        assert_eq!(
            toml::from_str::<Settings>("interval_ms=100").unwrap().name,
            "MainTask"
        );
        let settings = Settings {
            name: "FastCycle".into(),
            ..Default::default()
        };
        assert_eq!(
            toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(),
            settings
        );
        for name in ["", "1Bad", " Fast", "Fast;", "Fast\n", &"T".repeat(65)] {
            assert!(Settings {
                name: name.into(),
                ..Default::default()
            }
            .validate()
            .is_err());
        }
    }

    #[test]
    fn several_tasks_build_one_configuration_in_priority_order() {
        let call = |program: &str, instance: &str| Call { program: program.into(), instance: instance.into() };
        let mut settings = Settings { interval_ms: 100, ..Default::default() };
        settings.set_calls(vec![call("Slow", "Slow_1")]);
        let fast = settings.add_task().unwrap();
        let mut task = settings.task(fast).unwrap();
        assert_eq!(task.name, "Task2");
        task.name = "Fast".into();
        task.interval_ms = 10;
        task.priority = 0;
        task.calls = vec![call("Quick", "Quick_1"), call("Quick", "Quick_2")];
        settings.set_task(fast, task);
        settings.priority = 5;
        let empty = settings.add_task().unwrap();
        assert_eq!(settings.entries().len(), 3);
        assert_eq!(settings.call_offset(fast), 1);
        assert_eq!(settings.locate(2), Some((fast, 1)));
        assert_eq!(settings.locate(3), None);
        assert_eq!(settings.base_cycle_ms(), 10);
        assert!(settings.timing_notes().is_empty());
        let programs: Vec<_> = settings.entries().iter().map(|c| (c.program.clone(), c.instance.clone())).collect();
        let text = settings.configuration(&programs).unwrap();
        // The fast task (priority 0) comes first; the empty task is left out.
        assert!(text.find("TASK Fast(INTERVAL := T#10ms, PRIORITY := 0);").unwrap() < text.find("TASK MainTask(INTERVAL := T#100ms, PRIORITY := 5);").unwrap());
        assert!(!text.contains(&settings.task(empty).unwrap().name));
        assert!(text.contains("PROGRAM Quick_2 WITH Fast : Quick;"));
        assert!(text.contains("PROGRAM Slow_1 WITH MainTask : Slow;"));
        // Saved and read back; an instance or task name twice is refused.
        assert_eq!(toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(), settings);
        let mut twice = settings.clone();
        twice.more[0].calls[0].instance = "slow_1".into();
        assert!(twice.validate().unwrap_err().contains("unique"));
        let mut twice = settings.clone();
        twice.more[1].name = "fast".into();
        assert!(twice.validate().unwrap_err().contains("twice"));
        // 25 ms beside 10 ms runs every 30 ms: said, but not refused.
        settings.more[1].interval_ms = 25;
        settings.more[1].calls = vec![call("Other", "Other_1")];
        assert_eq!(settings.timing_notes().len(), 1);
        settings.validate().unwrap();
        assert!(settings.remove_task(empty));
        assert!(!settings.remove_task(0));
        assert_eq!(settings.task_count(), 2);
    }

    #[test]
    fn the_bus_cycle_task_can_be_chosen_and_follows_a_rename() {
        let call = |program: &str, instance: &str| Call {
            program: program.into(),
            instance: instance.into(),
        };
        let mut settings = Settings {
            interval_ms: 100,
            ..Default::default()
        };
        settings.set_calls(vec![call("Main", "Main_1")]);
        let fast = settings.add_task().unwrap();
        let mut task = settings.task(fast).unwrap();
        task.interval_ms = 10;
        task.calls = vec![call("Quick", "Quick_1")];
        settings.set_task(fast, task);
        let programs: Vec<_> = settings
            .entries()
            .iter()
            .map(|c| (c.program.clone(), c.instance.clone()))
            .collect();
        // Not chosen: the shortest interval, and nothing in the configuration.
        assert_eq!(settings.automatic_bus_task(), Some(fast));
        assert_eq!(settings.bus_task_index(), Some(fast));
        assert!(!settings
            .configuration(&programs)
            .unwrap()
            .contains("procerion:bus_task"));
        settings.bus_task = Some("maintask".into());
        assert_eq!(settings.bus_task_index(), Some(0));
        assert!(settings
            .configuration(&programs)
            .unwrap()
            .contains("// procerion:bus_task MainTask\nCONFIGURATION"));
        assert_eq!(
            toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(),
            settings
        );
        // Renamed: still the bus cycle task.
        let mut main = settings.task(0).unwrap();
        main.name = "Slow".into();
        settings.set_task(0, main);
        assert_eq!(settings.bus_task.as_deref(), Some("Slow"));
        // A task without calls cannot be it; a removed one is forgotten.
        settings.bus_task = Some(settings.task(fast).unwrap().name);
        settings.set_calls_of(fast, Vec::new());
        assert!(settings
            .validate()
            .unwrap_err()
            .contains("calls no programs"));
        assert!(settings.remove_task(fast));
        assert_eq!(settings.bus_task, None);
        settings.bus_task = Some("Nowhere".into());
        assert!(settings
            .validate()
            .unwrap_err()
            .contains("not one of the tasks"));
    }

    #[test]
    fn event_and_freewheeling_tasks_are_declared_as_in_iec_61131_3() {
        let call = |program: &str, instance: &str| Call { program: program.into(), instance: instance.into() };
        let mut settings = Settings { interval_ms: 100, ..Default::default() };
        settings.set_calls(vec![call("Main", "Main_1")]);
        let event = settings.add_task().unwrap();
        let mut task = settings.task(event).unwrap();
        task.name = "OnStart".into();
        task.kind = Kind::Event;
        task.interval_ms = 5;
        task.calls = vec![call("Start", "Start_1")];
        settings.set_task(event, task);
        // An event task needs its variable.
        assert!(settings.validate().unwrap_err().contains("needs a BOOL variable"));
        settings.more[0].event = "Main_1.Go".into();
        let free = settings.add_task().unwrap();
        let mut task = settings.task(free).unwrap();
        task.name = "Background".into();
        task.kind = Kind::Freewheeling;
        task.interval_ms = 1;
        task.priority = 20;
        task.calls = vec![call("Slow", "Slow_1")];
        settings.set_task(free, task);
        settings.validate().unwrap();
        let programs: Vec<_> = settings.entries().iter().map(|c| (c.program.clone(), c.instance.clone())).collect();
        let text = settings.configuration(&programs).unwrap();
        assert!(text.contains("TASK OnStart(SINGLE := Main_1.Go, PRIORITY := 1);"), "{text}");
        assert!(text.contains("TASK Background(PRIORITY := 20);"), "{text}");
        assert!(text.contains("TASK MainTask(INTERVAL := T#100ms, PRIORITY := 0);"), "{text}");
        // Only cyclic tasks set the base cycle and the automatic bus cycle task.
        assert_eq!(settings.base_cycle_ms(), 100);
        assert!(settings.timing_notes().is_empty());
        assert_eq!(settings.automatic_bus_task(), Some(0));
        // An event task cannot be the bus cycle task.
        settings.bus_task = Some("OnStart".into());
        assert!(settings.validate().unwrap_err().contains("is an event task"));
        settings.bus_task = None;
        assert_eq!(toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(), settings);
        // The first task can be freewheeling too.
        let mut first = settings.task(0).unwrap();
        first.kind = Kind::Freewheeling;
        settings.set_task(0, first);
        assert_eq!(settings.automatic_bus_task(), Some(0));
        assert_eq!(toml::from_str::<Settings>(&toml::to_string(&settings).unwrap()).unwrap(), settings);
    }

    #[test]
    fn task_settings_are_bounded_and_roundtrip() {
        for interval_ms in [1, 100, 60_000] {
            let task = Settings {
                interval_ms,
                ..Default::default()
            };
            task.validate().unwrap();
            assert_eq!(
                toml::from_str::<Settings>(&toml::to_string(&task).unwrap()).unwrap(),
                task
            );
        }
        for interval_ms in [0, 60_001, u32::MAX] {
            assert!(Settings {
                interval_ms,
                ..Default::default()
            }
            .validate()
            .is_err());
        }
    }
}
