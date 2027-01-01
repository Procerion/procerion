//! Alarm Configuration (Studio 0.999.195): alarms evaluated in the PLC program, as CODESYS's
//! Alarm Configuration. The PLC keeps one configuration; at build Studio writes ST into the
//! chosen program (by default the first one a task calls), right after its declarations and on
//! the same line, so the program's own line numbers stay. Each alarm has a condition (a BOOL
//! on or off, a value above or below a limit with hysteresis, or an ST expression), an on
//! delay, a severity and whether it must be acknowledged. The program gets, per alarm,
//! `Alarm_<Name>_Active`, `_Unacked`, `_Ack` (write TRUE to acknowledge) and `_Count`, and in
//! total `Alarms_Active`, `Alarms_Unacked`, `Alarms_Highest` (0 none, 1 info … 4 high) and
//! `Alarms_AckAll`. The alarms are evaluated at the start of every run of the program.
use crate::icons::Icon;
use crate::{Studio, Tab};
use eframe::egui;
use plc_studio::visu_design::{valid_language, Severity, MAX_LABEL_LANGUAGES};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_ALARMS: usize = 512;
const MAX_NAME: usize = 40;
const MAX_MESSAGE: usize = 200;

/// When an alarm is raised; with the generator in procerion-codegen (MIT).
pub use procerion_codegen::alarms::Condition;

fn yes() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// One alarm. Plain values only (TOML).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(default)]
    pub severity: Severity,
    #[serde(default)]
    pub condition: Condition,
    /// The variable (as written in the program), or the expression.
    #[serde(default)]
    pub variable: String,
    /// A number or a variable (Above/Below).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub limit: String,
    /// A number ≥ 0 (Above/Below); empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hysteresis: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub delay_ms: u32,
    /// The alarm stays unacknowledged until the operator acknowledges it.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub acknowledge: bool,
    /// The message in the configuration's other languages, by language code (Studio
    /// 0.999.197). A table, so it stays last (TOML).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub messages: BTreeMap<String, String>,
}

impl Alarm {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            message: String::new(),
            severity: Severity::High,
            condition: Condition::On,
            variable: String::new(),
            limit: String::new(),
            hysteresis: String::new(),
            delay_ms: 0,
            acknowledge: true,
            messages: BTreeMap::new(),
        }
    }

    fn id(&self, part: &str) -> String {
        procerion_codegen::alarms::variable(&self.name, part)
    }
}

/// The PLC's alarm configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    /// The program the alarms run in (a task's call); empty: the first one a task calls.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    /// The languages the messages are also written in (`de`, `fr`, …): an HMI shows the
    /// message of its own language, else the message itself (Studio 0.999.197).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<Alarm>,
}

/// `A`, `A.B`, `A[3].B`, `G.Values[i]`.
fn is_path(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.split('.').all(|part| {
            let name = part.split('[').next().unwrap_or("");
            let bracket = &part[name.len()..];
            crate::add_device::valid_name(name, &[]).is_ok()
                && (bracket.is_empty()
                    || (bracket.starts_with('[')
                        && bracket.ends_with(']')
                        && bracket[1..bracket.len() - 1].chars().all(|c| {
                            c.is_ascii_alphanumeric() || matches!(c, '_' | ',' | ' ' | '+' | '-')
                        })))
        })
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.parse::<f64>().is_ok_and(f64::is_finite)
}

/// The severity as `Alarms_Highest` gives it.
fn rank(severity: Severity) -> u8 {
    match severity {
        Severity::High => 4,
        Severity::Medium => 3,
        Severity::Low => 2,
        Severity::Info => 1,
    }
}

impl Settings {
    /// The program the alarms run in among the tasks' calls (program names).
    pub fn program_among<'a>(&'a self, calls: &'a [crate::task::Call]) -> Option<&'a str> {
        crate::task::program_among(&self.program, calls)
    }

    /// The instance that runs the alarms, for their paths.
    pub fn instance(&self, calls: &[crate::task::Call]) -> Option<String> {
        let program = self.program_among(calls)?;
        calls
            .iter()
            .find(|call| call.program.eq_ignore_ascii_case(program))
            .map(|call| call.instance.clone())
    }

    /// What is wrong: (alarm, message), the configuration's own first.
    pub fn problems(&self) -> Vec<(Option<usize>, String)> {
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let mut problems = Vec::new();
        if self.alarms.len() > MAX_ALARMS {
            problems.push((
                None,
                format("At most {} alarms.", &[&MAX_ALARMS.to_string()]),
            ));
        }
        if self.languages.len() > MAX_LABEL_LANGUAGES {
            problems.push((
                None,
                format("At most {} languages.", &[&MAX_LABEL_LANGUAGES.to_string()]),
            ));
        }
        for (index, code) in self.languages.iter().enumerate() {
            if !valid_language(code) {
                problems.push((
                    None,
                    format("«{}» is not a language code (de, fr, pt-BR).", &[code]),
                ));
            } else if self.languages[..index]
                .iter()
                .any(|other| other.eq_ignore_ascii_case(code))
            {
                problems.push((None, format("The language {} is there twice.", &[code])));
            }
        }
        for (index, alarm) in self.alarms.iter().enumerate() {
            let name = alarm.name.trim();
            let mut problem = |message: String| {
                problems.push((
                    Some(index),
                    format!("{}: {message}", if name.is_empty() { "?" } else { name }),
                ))
            };
            if crate::add_device::valid_name(name, &[]).is_err()
                || name.len() > MAX_NAME
                || name.contains("__")
                || name.ends_with('_')
            {
                problem(format("The name must be 1–{} letters, digits and single underscores, starting with a letter.", &[&MAX_NAME.to_string()]));
            } else if self.alarms[..index]
                .iter()
                .any(|other| other.name.trim().eq_ignore_ascii_case(name))
            {
                problem(tr("Another alarm has this name.").into());
            }
            if std::iter::once(&alarm.message)
                .chain(alarm.messages.values())
                .any(|message| {
                    message.chars().count() > MAX_MESSAGE || message.chars().any(char::is_control)
                })
            {
                problem(format(
                    "The message has at most {} characters and no control characters.",
                    &[&MAX_MESSAGE.to_string()],
                ));
            }
            let variable = alarm.variable.trim();
            match alarm.condition {
                Condition::Expression => {
                    if variable.is_empty() {
                        problem(tr("Write the condition as an ST expression, for example Level > 80 AND Pump.Run.").into());
                    } else if variable.contains(';') || variable.contains("(*") || variable.contains("//") || variable.contains("/*") {
                        problem(tr("The expression cannot hold ; or comments.").into());
                    } else if variable.matches('(').count() != variable.matches(')').count() {
                        problem(tr("The brackets of the expression do not match.").into());
                    }
                }
                _ if !is_path(variable) => problem(tr("Choose the variable, as the program names it (Level, Tank.Level, G.Values[2]).").into()),
                _ => {}
            }
            if alarm.condition.has_limit() {
                if !is_number(&alarm.limit) && !is_path(&alarm.limit) {
                    problem(tr("The limit is a number or a variable.").into());
                }
                if !alarm.hysteresis.trim().is_empty()
                    && !(is_number(&alarm.hysteresis)
                        && alarm
                            .hysteresis
                            .trim()
                            .parse::<f64>()
                            .is_ok_and(|h| h >= 0.0))
                {
                    problem(tr("The hysteresis is a number ≥ 0, or empty.").into());
                }
            }
        }
        problems
    }

    /// The declarations and the statements, one per line (the build joins them on one line).
    pub fn generate(&self) -> Result<(Vec<String>, Vec<String>), String> {
        if let Some((_, problem)) = self.problems().into_iter().next() {
            return Err(problem);
        }
        let alarms: Vec<procerion_codegen::alarms::AlarmCode> = self
            .alarms
            .iter()
            .map(|alarm| procerion_codegen::alarms::AlarmCode {
                name: alarm.name.trim().to_owned(),
                condition: alarm.condition,
                variable: alarm.variable.clone(),
                limit: alarm.limit.clone(),
                hysteresis: alarm.hysteresis.clone(),
                delay_ms: alarm.delay_ms,
                acknowledge: alarm.acknowledge,
                rank: rank(alarm.severity),
            })
            .collect();
        Ok(procerion_codegen::alarms::generate(&alarms))
    }

    /// `source` with the alarms in PROGRAM `program`: declarations and statements right after
    /// its declarations, on that same line.
    pub fn inject(&self, source: &str, program: &str) -> Result<String, String> {
        let (declarations, code) = self.generate()?;
        let at = declarations_end(source, program).ok_or_else(|| {
            crate::i18n::format("The program {} for the alarms was not found.", &[program])
        })?;
        let inserted = format!(" {} {}", declarations.join(" "), code.join(" "));
        Ok(format!("{}{inserted}{}", &source[..at], &source[at..]))
    }

    /// The rows an HMI alarm list shows for these alarms (Studio 0.999.196): bound to
    /// `<instance>.Alarm_<Name>_Active`, with the message (or the name) and the severity.
    pub fn hmi_rows(&self, instance: &str) -> Vec<plc_studio::visu_design::DataRow> {
        self.alarms
            .iter()
            .filter(|alarm| crate::add_device::valid_name(alarm.name.trim(), &[]).is_ok())
            .take(plc_studio::visu_design::MAX_PLC_ALARMS)
            .map(|alarm| plc_studio::visu_design::DataRow {
                label: if alarm.message.trim().is_empty() {
                    alarm.name.trim().to_owned()
                } else {
                    alarm.message.trim().chars().take(MAX_MESSAGE).collect()
                },
                binding: format!("{instance}.{}", alarm.id("Active")),
                severity: alarm.severity,
                plc: true,
                labels: self.translations(alarm),
                ..Default::default()
            })
            .collect()
    }

    /// An alarm's messages in the configuration's languages, those that are written.
    fn translations(&self, alarm: &Alarm) -> BTreeMap<String, String> {
        self.languages
            .iter()
            .filter(|code| valid_language(code))
            .take(MAX_LABEL_LANGUAGES)
            .filter_map(|code| {
                let text = alarm.messages.get(code)?.trim();
                (!text.is_empty()).then(|| (code.clone(), text.chars().take(MAX_MESSAGE).collect()))
            })
            .collect()
    }

    /// Adds a language (Studio 0.999.197); false when it is not a code or already there.
    pub fn add_language(&mut self, code: &str) -> bool {
        let code = code.trim();
        if !valid_language(code)
            || self.languages.len() >= MAX_LABEL_LANGUAGES
            || self.languages.iter().any(|c| c.eq_ignore_ascii_case(code))
        {
            return false;
        }
        self.languages.push(code.to_owned());
        true
    }

    /// Removes a language with its messages.
    pub fn remove_language(&mut self, code: &str) {
        self.languages.retain(|c| c != code);
        for alarm in &mut self.alarms {
            alarm.messages.remove(code);
        }
    }

    /// The messages as CSV for translators: Name;Message;<language>…, one row per alarm.
    pub fn texts_csv(&self) -> String {
        let field = |text: &str| {
            if text.contains([';', '"', ',']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.to_owned()
            }
        };
        let mut lines = vec![std::iter::once("Name".to_owned())
            .chain(std::iter::once("Message".to_owned()))
            .chain(self.languages.iter().cloned())
            .collect::<Vec<_>>()
            .join(";")];
        for alarm in &self.alarms {
            let mut fields = vec![field(alarm.name.trim()), field(&alarm.message)];
            fields.extend(
                self.languages
                    .iter()
                    .map(|code| field(alarm.messages.get(code).map_or("", String::as_str))),
            );
            lines.push(fields.join(";"));
        }
        lines.join("\r\n") + "\r\n"
    }

    /// Takes the messages of a translated CSV (as `texts_csv` writes it): each row's alarm by
    /// name gets its message and the languages' columns; new languages are added. Returns
    /// (alarms changed, names not found).
    pub fn take_texts_csv(&mut self, text: &str) -> Result<(usize, Vec<String>), String> {
        let rows = crate::recipes::parse_csv(text.trim_start_matches('\u{feff}'));
        let Some(heading) = rows.first() else {
            return Err(crate::i18n::tr("The file is empty.").into());
        };
        let heading: Vec<&str> = heading.iter().map(|h| h.trim()).collect();
        if heading.len() < 2
            || !heading[0].eq_ignore_ascii_case("Name")
            || !heading[1].eq_ignore_ascii_case("Message")
        {
            return Err(crate::i18n::tr(
                "The first row must be Name;Message and then a language code per column.",
            )
            .into());
        }
        let codes: Vec<&str> = heading[2..].to_vec();
        if let Some(wrong) = codes.iter().find(|code| !valid_language(code)) {
            return Err(crate::i18n::format(
                "«{}» is not a language code (de, fr, pt-BR).",
                &[wrong],
            ));
        }
        let mut languages = self.languages.clone();
        for code in &codes {
            if !languages.iter().any(|c| c.eq_ignore_ascii_case(code)) {
                languages.push((*code).to_owned());
            }
        }
        if languages.len() > MAX_LABEL_LANGUAGES {
            return Err(crate::i18n::format(
                "At most {} languages.",
                &[&MAX_LABEL_LANGUAGES.to_string()],
            ));
        }
        let mut alarms = self.alarms.clone();
        let (mut changed, mut missing) = (0, Vec::new());
        for row in &rows[1..] {
            let name = row.first().map_or("", |s| s.trim());
            if name.is_empty() {
                continue;
            }
            let Some(alarm) = alarms
                .iter_mut()
                .find(|a| a.name.trim().eq_ignore_ascii_case(name))
            else {
                missing.push(name.to_owned());
                continue;
            };
            let before = alarm.clone();
            let cell = |i: usize| row.get(i).map_or("", |s| s.trim()).to_owned();
            alarm.message = cell(1);
            for (i, code) in codes.iter().enumerate() {
                let code = languages
                    .iter()
                    .find(|c| c.eq_ignore_ascii_case(code))
                    .cloned()
                    .unwrap_or_default();
                match cell(2 + i) {
                    text if text.is_empty() => alarm.messages.remove(&code),
                    text => alarm.messages.insert(code, text),
                };
            }
            if std::iter::once(&alarm.message)
                .chain(alarm.messages.values())
                .any(|m| m.chars().count() > MAX_MESSAGE || m.chars().any(char::is_control))
            {
                return Err(crate::i18n::format(
                    "{}: the message has at most {} characters and no control characters.",
                    &[name, &MAX_MESSAGE.to_string()],
                ));
            }
            changed += usize::from(*alarm != before);
        }
        self.languages = languages;
        self.alarms = alarms;
        Ok((changed, missing))
    }

    /// `alarms.json` for the program package (Studio 0.999.198, runtime v0.43.0): the alarms
    /// whose history the PLC keeps, with their `_Active` and (when acknowledged) `_Unacked`
    /// under `instance`. None when no alarm has a usable name.
    pub fn history_setup(&self, instance: &str) -> Option<String> {
        use plc_runtime_client::alarms::{AlarmDefinition, AlarmSetup, DEFAULT_KEEP};
        let alarms: Vec<AlarmDefinition> = self
            .alarms
            .iter()
            .filter(|alarm| crate::add_device::valid_name(alarm.name.trim(), &[]).is_ok())
            .take(plc_runtime_client::alarms::MAX_ALARMS)
            .map(|alarm| AlarmDefinition {
                name: alarm.name.trim().to_owned(),
                message: alarm
                    .message
                    .trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_MESSAGE)
                    .collect(),
                severity: rank(alarm.severity),
                active: format!("{instance}.{}", alarm.id("Active")),
                unacked: alarm
                    .acknowledge
                    .then(|| format!("{instance}.{}", alarm.id("Unacked"))),
            })
            .collect();
        if alarms.is_empty() {
            return None;
        }
        let setup = AlarmSetup {
            format: 1,
            alarms,
            keep: DEFAULT_KEEP,
        };
        setup.check().ok()?;
        serde_json::to_string_pretty(&setup).ok()
    }

    /// Paths the editor reads online: (key, path) for each alarm's Active, Unacked and Count.
    pub fn live_paths(&self, instance: &str) -> Vec<(String, String)> {
        let mut paths = Vec::new();
        for alarm in &self.alarms {
            for part in ["Active", "Unacked", "Count"] {
                let id = alarm.id(part);
                paths.push((id.to_ascii_uppercase(), format!("{instance}.{id}")));
            }
        }
        paths
    }
}

/// A free alarm name `Alarm1`, `Alarm2`, …
fn free_name(alarms: &[Alarm]) -> String {
    (1..)
        .map(|n| format!("Alarm{n}"))
        .find(|name| !alarms.iter().any(|a| a.name.eq_ignore_ascii_case(name)))
        .unwrap_or_default()
}

/// The PLC's alarm history in the alarm editor (Studio 0.999.198): newest first, read again
/// every few seconds while shown.
fn history_ui(ui: &mut egui::Ui, runtime: &mut crate::runtime::RuntimePanel, device_name: &str) {
    let tr = crate::i18n::tr;
    runtime.alarm_history_tick(ui.ctx());
    match runtime.alarm_history_supported() {
        None => {
            ui.weak(tr("Connect to the PLC to read its alarm history."));
        }
        Some(false) => {
            ui.colored_label(
                crate::theme::warning(),
                tr("The connected runtime keeps no alarm history (Procerion runtime v0.43.0 or newer)."),
            );
        }
        Some(true) => {}
    }
    let erase_supported = runtime.alarm_erase_supported();
    let busy = runtime.busy();
    let history = &mut runtime.alarm_history;
    let confirm_id = egui::Id::unique("alarm-history-erase");
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Read again")).clicked() {
            history.ask_now();
        }
        ui.add(
            crate::theme::field(&mut history.filter)
                .hint_text(crate::theme::hint(tr("Filter")))
                .desired_width(172.),
        );
        let complete = history.complete();
        if ui
            .add_enabled(complete && !history.events.is_empty(), egui::Button::new(tr("Export CSV…")))
            .on_hover_text(tr("Everything the PLC keeps, oldest first"))
            .on_disabled_hover_text(tr("Reading the rest of the history from the PLC…"))
            .clicked()
        {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("CSV", &["csv"])
                .set_file_name(format!("{device_name}-alarm-history.csv"))
                .save_file()
            {
                if let Err(error) = std::fs::write(&path, history.csv()) {
                    history.error = Some(error.to_string());
                }
            }
        }
        let erasable = erase_supported && !busy && !history.erasing() && !history.events.is_empty();
        if ui
            .add_enabled(erasable, egui::Button::new(tr("Erase on the PLC…")))
            .on_hover_text(tr("Deletes the alarm history on the PLC for good; one event says who erased it and when"))
            .on_disabled_hover_text(if erase_supported {
                tr("Nothing to erase, or the connection is busy.")
            } else {
                tr("The connected runtime cannot erase its alarm history (Procerion runtime v0.44.0 or newer).")
            })
            .clicked()
        {
            ui.data_mut(|data| data.insert_temp(confirm_id, true));
        }
        match history.configured {
            Some(false) => {
                ui.weak(tr("The program on the PLC brought no alarms: build and upload it with the alarm configuration."));
            }
            Some(true) => {
                ui.weak(crate::i18n::format(
                    "{} alarms watched · {} events",
                    &[&history.alarms.to_string(), &history.events.len().to_string()],
                ));
            }
            None => {}
        }
    });
    if let Some(message) = &history.message {
        ui.colored_label(crate::theme::warning(), message);
    }
    if let Some(notice) = &history.notice {
        ui.weak(notice);
    }
    let events = history.events.len();
    if ui.data(|data| data.get_temp::<bool>(confirm_id).unwrap_or(false)) {
        let mut open = true;
        let mut erase = false;
        egui::Window::new(tr("Erase the alarm history on the PLC?"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
            .open(&mut open)
            .show(ui.ctx(), |ui| {
                ui.label(crate::i18n::format(
                    "The {} events kept on {} are deleted for good. One event says who erased the history and when, and the alarms on now stay in it. Export a CSV first to keep them.",
                    &[&events.to_string(), device_name],
                ));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Erase"))
                        .clicked()
                    {
                        erase = true;
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        ui.data_mut(|data| data.remove::<bool>(confirm_id));
                    }
                });
            });
        if !open || erase {
            ui.data_mut(|data| data.remove::<bool>(confirm_id));
        }
        if erase {
            runtime.alarm_erase();
        }
    }
    let history = &mut runtime.alarm_history;
    if let Some(error) = &history.error {
        ui.colored_label(crate::theme::error(), error);
    }
    let shown = history.shown();
    if shown.is_empty() {
        ui.weak(tr("No alarm events yet."));
        return;
    }
    let widths = [150., 150., 110., 80.];
    let height = ui.text_style_height(&egui::TextStyle::Body) + 6.;
    ui.horizontal(|ui| {
        for (heading, width) in ["Time", "Alarm", "Event", "Severity"].iter().zip(widths) {
            ui.add_sized(
                [width, height],
                egui::Label::new(egui::RichText::new(tr(heading)).strong()),
            );
        }
        ui.strong(tr("Message"));
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .id_salt("alarm-history")
        .auto_shrink([false, false])
        .show_rows(ui, height, shown.len(), |ui, range| {
            for event in &shown[range] {
                ui.horizontal(|ui| {
                    let color = match event.event.as_str() {
                        plc_runtime_client::alarms::EVENT_RAISED if event.severity >= 3 => {
                            crate::theme::error()
                        }
                        plc_runtime_client::alarms::EVENT_RAISED
                        | plc_runtime_client::alarms::EVENT_SUPPRESSED => crate::theme::warning(),
                        _ => ui.visuals().text_color(),
                    };
                    let cells = [
                        plc_studio::visu_alarms::local_text_of(event.time_ms),
                        event.alarm.clone(),
                        crate::alarm_history::event_text(&event.event).to_owned(),
                        crate::alarm_history::severity_text(event.severity).to_owned(),
                    ];
                    for (index, (text, width)) in cells.into_iter().zip(widths).enumerate() {
                        let text = egui::RichText::new(text);
                        let text = if index == 2 { text.color(color) } else { text };
                        ui.add_sized([width, height], egui::Label::new(text).truncate());
                    }
                    ui.label(&event.message)
                        .on_hover_text(format!("#{}", event.seq));
                });
            }
        });
}

/// The editor's own state.
#[derive(Default)]
pub struct View {
    online: bool,
    pick: Option<usize>,
    filter: String,
    message: String,
    remove: Option<u64>,
    language: String,
    /// The PLC's alarm history is shown instead of the alarms (Studio 0.999.198).
    history: bool,
}

/// `rows` of an alarm list with its PLC alarms replaced by `plc` (none when the list does
/// not show them); whether anything changed.
pub fn place_hmi_rows(
    rows: &mut Vec<plc_studio::visu_design::DataRow>,
    shows: bool,
    plc: &[plc_studio::visu_design::DataRow],
) -> bool {
    let mut wanted: Vec<_> = rows.iter().filter(|row| !row.plc).cloned().collect();
    if shows {
        wanted.extend(plc.iter().cloned());
    }
    if *rows == wanted {
        return false;
    }
    *rows = wanted;
    true
}

impl Studio {
    /// The PLC alarms HMI alarm lists show: the selected PLC's configuration, else the first
    /// PLC's that has one.
    fn hmi_alarm_rows(&self) -> Vec<plc_studio::visu_design::DataRow> {
        let chosen = self
            .instances
            .iter()
            .filter(|device| {
                device
                    .runtime
                    .alarms
                    .as_ref()
                    .is_some_and(|a| !a.alarms.is_empty())
            })
            .min_by_key(|device| Some(device.id) != self.active_device);
        let Some(device) = chosen else {
            return Vec::new();
        };
        let Some(settings) = device.runtime.alarms.as_ref() else {
            return Vec::new();
        };
        let calls = device.runtime.task.entries();
        let instance = settings.instance(&calls).or_else(|| {
            calls
                .is_empty()
                .then(|| device.runtime.task.instance.clone())
        });
        instance
            .map(|instance| settings.hmi_rows(&instance))
            .unwrap_or_default()
    }

    /// Keeps the PLC alarms of every alarm list that shows them in step with the alarm
    /// configuration (Studio 0.999.196); called each frame.
    pub(super) fn sync_hmi_alarm_rows(&mut self) {
        let shows = |design: &plc_studio::visu_design::Design| {
            design.widgets.iter().any(|w| {
                w.preset.kind == plc_studio::visu_design::Kind::AlarmList
                    && (w.preset.plc_alarms || w.preset.rows.iter().any(|r| r.plc))
            })
        };
        if !self.visualization_list().iter().any(|v| shows(&v.design)) {
            return;
        }
        let rows = self.hmi_alarm_rows();
        let Some(info) = self.project_info.as_mut() else {
            return;
        };
        for visualization in &mut info.visualizations {
            for widget in &mut visualization.design.widgets {
                if widget.preset.kind == plc_studio::visu_design::Kind::AlarmList {
                    let shows = widget.preset.plc_alarms;
                    place_hmi_rows(&mut widget.preset.rows, shows, &rows);
                }
            }
        }
    }

    /// The menu's «Alarm Configuration …»: makes the PLC's configuration and opens it.
    pub(super) fn begin_alarm_configuration(&mut self, owner: Option<u64>) {
        let tr = crate::i18n::tr;
        let Some(index) = owner.and_then(|id| self.instances.iter().position(|d| d.id == id))
        else {
            self.project_message =
                tr("An alarm configuration belongs to a PLC: add a device first.").into();
            return;
        };
        if !self.instances[index].entry.package.programmable() {
            self.project_message =
                tr("This device runs no program of its own, so it has no alarms.").into();
            return;
        }
        let runtime = &mut self.instances[index].runtime;
        if runtime.alarms.is_none() {
            runtime.alarms = Some(Settings {
                program: String::new(),
                languages: Vec::new(),
                alarms: vec![Alarm::new("Alarm1")],
            });
        }
        self.select_device(owner);
        self.open(Tab::Alarms);
    }

    /// The tree row under a PLC with an alarm configuration.
    pub(super) fn alarm_tree_row(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let id = self.instances[index].id;
        let Some(count) = self.instances[index]
            .runtime
            .alarms
            .as_ref()
            .map(|s| s.alarms.len())
        else {
            return;
        };
        let selected = self.active == Tab::Alarms && self.active_device == Some(id);
        let response = crate::icon_tree_row(
            ui,
            Icon::Alarm,
            &format!("{} ({count})", tr("Alarm Configuration")),
            selected,
        )
        .on_hover_text(tr("Alarms evaluated in the PLC program"));
        if response.clicked() {
            self.select_device(Some(id));
            self.open(Tab::Alarms);
        }
        procerion_ui::menu::context(&response, |ui| {
            if ui.button(tr("Åpne")).clicked() {
                self.select_device(Some(id));
                self.open(Tab::Alarms);
                procerion_ui::menu::close(ui);
            }
            ui.separator();
            if ui.button(tr("Slett …")).clicked() {
                self.alarm_view.remove = Some(id);
                procerion_ui::menu::close(ui);
            }
        });
    }

    pub(super) fn alarm_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        let Some(id) = self.alarm_view.remove else {
            return;
        };
        let (mut keep, mut decided) = (true, false);
        egui::Window::new(tr("Delete the alarm configuration"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .collapsible(false)
            .resizable(false)
            .open(&mut keep)
            .show(ctx, |ui| {
                ui.label(tr(
                    "The alarms leave the program at the next build and upload.",
                ));
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::danger(ui, true, tr("Slett")).clicked() {
                        if let Some(device) = self.instances.iter_mut().find(|d| d.id == id) {
                            device.runtime.alarms = None;
                        }
                        if self.active == Tab::Alarms && self.active_device == Some(id) {
                            self.close(Tab::Alarms);
                        }
                        decided = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        decided = true;
                    }
                });
            });
        if decided || !keep {
            self.alarm_view.remove = None;
        }
    }

    /// The editor: one row per alarm, online state and acknowledge when connected.
    pub(super) fn alarms_ui(&mut self, ui: &mut egui::Ui) {
        let tr = crate::i18n::tr;
        let format = crate::i18n::format;
        let Some(index) = self
            .instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
        else {
            ui.label(tr("Velg en enhet i prosjekttreet."));
            return;
        };
        let mut view = std::mem::take(&mut self.alarm_view);
        let device_name = self.instances[index].name.clone();
        let runtime = &mut self.instances[index].runtime;
        let Some(mut settings) = runtime.alarms.clone() else {
            self.alarm_view = view;
            if crate::page::empty(
                ui,
                crate::icons::Icon::Alarm,
                tr("No alarms yet"),
                tr("The PLC evaluates the alarms itself, and the HMI shows and acknowledges them."),
                Some(tr("Add alarm configuration")),
            ) {
                self.begin_alarm_configuration(self.active_device);
            }
            return;
        };
        let calls = runtime.task.entries();
        let program = settings.program_among(&calls).map(str::to_owned);
        // Without task calls the program built runs as the task's own instance.
        let instance = settings
            .instance(&calls)
            .or_else(|| calls.is_empty().then(|| runtime.task.instance.clone()));
        let variables: Vec<(String, String)> = match (&instance, runtime.built_variables()) {
            (Some(instance), Some((_, list))) => {
                let prefix = format!("{}.", instance.to_ascii_uppercase());
                list.iter()
                    .filter(|v| v.path.to_ascii_uppercase().starts_with(&prefix))
                    .map(|v| (v.path[prefix.len()..].to_owned(), v.kind.clone()))
                    .filter(|(path, _)| {
                        let upper = path.to_ascii_uppercase();
                        !upper.starts_with("ALARM_") && !upper.starts_with("ALARMS_")
                    })
                    .collect()
            }
            _ => Vec::new(),
        };
        let live = match (&instance, view.online) {
            (Some(instance), true) => Some(runtime.visu_live(&settings.live_paths(instance))),
            _ => None,
        };
        let value = |key: String| -> Option<String> {
            live.as_ref()?.values.get(&key).map(|signal| match signal {
                plc_studio::visu_signals::Signal::Text(text) => text.clone(),
                plc_studio::visu_signals::Signal::Series(_) => String::new(),
            })
        };
        let mut acknowledge: Vec<String> = Vec::new();
        let mut open_black_box = false;

        crate::page::header(
            ui,
            crate::icons::Icon::Alarm,
            tr("Alarm Configuration"),
            &device_name,
            tr("The alarms are evaluated in the PLC program: Studio writes them into the program at build, after its declarations, and they run at the start of each of its scans. Each alarm gives the program Alarm_<Name>_Active, _Unacked, _Ack (write TRUE to acknowledge) and _Count; Alarms_Active, Alarms_Unacked, Alarms_Highest (0–4) and Alarms_AckAll count them all."),
            |_| (),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Program"));
            let shown = if settings.program.trim().is_empty() {
                format!(
                    "{} ({})",
                    tr("First task call"),
                    match program.as_deref() {
                        Some("@main") => "Main",
                        Some(program) => program,
                        None => "—",
                    }
                )
            } else {
                settings.program.replace("@main", "Main")
            };
            egui::ComboBox::from_id_salt("alarm-program")
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut settings.program,
                        String::new(),
                        tr("First task call"),
                    );
                    let mut seen = Vec::new();
                    for call in &calls {
                        if !seen
                            .iter()
                            .any(|p: &String| p.eq_ignore_ascii_case(&call.program))
                        {
                            seen.push(call.program.clone());
                            ui.selectable_value(
                                &mut settings.program,
                                call.program.clone(),
                                if call.program == "@main" { "Main" } else { call.program.as_str() },
                            );
                        }
                    }
                });
            match &instance {
                Some(instance) => ui.weak(format("Instance {}", &[instance])),
                None => ui.colored_label(
                    crate::theme::warning(),
                    tr("No task calls this program; add it to a task."),
                ),
            };
            ui.separator();
            if ui
                .add_enabled(
                    settings.alarms.len() < MAX_ALARMS,
                    egui::Button::new(tr("Add alarm")),
                )
                .clicked()
            {
                let name = free_name(&settings.alarms);
                settings.alarms.push(Alarm::new(&name));
            }
            ui.separator();
            ui.checkbox(&mut view.online, tr("Online"))
                .on_hover_text(tr("Reads the alarms' state from the PLC"));
            // A button that stays pressed, so it does not read as a heading (Studio 0.999.275).
            if ui
                .add(egui::Button::new(tr("History on the PLC")).selected(view.history))
                .on_hover_text(tr("What happened to the alarms, as the PLC keeps it (Procerion runtime v0.43.0 or newer)"))
                .clicked()
            {
                view.history = !view.history;
            }
            // Everything about the texts in one menu, so the table starts higher (0.999.366).
            let languages = if settings.languages.is_empty() {
                tr("Languages and texts").to_owned()
            } else {
                format!("{} ({})", tr("Languages and texts"), settings.languages.join(", "))
            };
            procerion_ui::menu::button(ui, languages, |ui| {
            ui.label(tr("Languages"))
                .on_hover_text(tr("The message is shown when an HMI has no message in its own language. Add languages to write the message in them as well."));
            let mut gone = None;
            for code in &settings.languages {
                if ui
                    .small_button(format!("{code} ×"))
                    .on_hover_text(tr("Remove the language and its messages"))
                    .clicked()
                {
                    gone = Some(code.clone());
                }
            }
            if let Some(code) = gone {
                settings.remove_language(&code);
            }
            procerion_ui::menu::button(ui, tr("+ Language"), |ui| {
                for (code, name) in procerion_i18n::CODES.iter().zip(procerion_i18n::NAMES) {
                    let present = settings.languages.iter().any(|c| c.eq_ignore_ascii_case(code));
                    if ui.add_enabled(!present, egui::Button::new(format!("{name} ({code})"))).clicked() {
                        settings.add_language(code);
                        procerion_ui::menu::close(ui);
                    }
                }
                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        crate::theme::field(&mut view.language)
                            .desired_width(82.)
                            .hint_text(crate::theme::hint("sv, pt-BR")),
                    );
                    if ui
                        .add_enabled(valid_language(view.language.trim()), egui::Button::new(tr("Add")))
                        .clicked()
                        && settings.add_language(&view.language)
                    {
                        view.language.clear();
                        procerion_ui::menu::close(ui);
                    }
                });
            });
            ui.separator();
            if ui
                .button(tr("Export texts…"))
                .on_hover_text(tr("The messages in every language as CSV, for translation"))
                .clicked()
            {
                procerion_ui::menu::close(ui);
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name(format!("{device_name}-alarms.csv"))
                    .save_file()
                {
                    view.message = match std::fs::write(&path, settings.texts_csv()) {
                        Ok(()) => format("Saved {}", &[&path.display().to_string()]),
                        Err(error) => error.to_string(),
                    };
                }
            }
            if ui
                .button(tr("Import texts…"))
                .on_hover_text(tr("Takes the messages of a translated CSV: alarms by name, a column per language"))
                .clicked()
            {
                procerion_ui::menu::close(ui);
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv", "txt"])
                    .pick_file()
                {
                    view.message = match std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|text| settings.take_texts_csv(&text))
                    {
                        Ok((changed, missing)) if missing.is_empty() => {
                            format("Messages of {} alarms changed.", &[&changed.to_string()])
                        }
                        Ok((changed, missing)) => format(
                            "Messages of {} alarms changed; not in the configuration: {}",
                            &[&changed.to_string(), &missing.join(", ")],
                        ),
                        Err(error) => error,
                    };
                }
            }
            });
            // The black box in one button that tells how it is set up (Studio 0.999.204).
            let black_box = match &runtime.scope.black_box {
                Some(config) if config.on_alarm => tr("Black box: saved when an alarm comes"),
                Some(_) => tr("Black box: on, but not saved at alarms"),
                None => tr("Black box: not set up"),
            };
            if ui
                .button(black_box)
                .on_hover_text(tr("The black box is set up in the scope: the channels to record, the window, and «Save when an alarm comes». The alarms of this configuration save it with Procerion runtime v0.45.0 or newer."))
                .clicked()
            {
                open_black_box = true;
            }
            if let Some(live) = &live {
                ui.weak(&live.status);
                if ui
                    .add_enabled(
                        runtime.visu_write_ready(),
                        egui::Button::new(tr("Acknowledge all")),
                    )
                    .clicked()
                {
                    if let Some(instance) = &instance {
                        acknowledge.push(format!("{instance}.Alarms_AckAll"));
                    }
                }
            }
        });
        if !view.message.is_empty() {
            ui.label(&view.message);
        }
        let problems = settings.problems();
        for (_, problem) in problems.iter().take(5) {
            ui.colored_label(crate::theme::error(), problem);
        }
        if let Some(row) = view.pick.filter(|row| *row < settings.alarms.len()) {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(format("Variable for {}", &[&settings.alarms[row].name]));
                    ui.add(
                        crate::theme::field(&mut view.filter)
                            .desired_width(212.)
                            .hint_text(crate::theme::hint(tr("Path or type"))),
                    );
                    if ui.button("×").on_hover_text(tr("Lukk")).clicked() {
                        view.pick = None;
                    }
                });
                if variables.is_empty() {
                    ui.weak(tr("Build the program to choose from its variables."));
                }
                let filter = view.filter.trim().to_ascii_uppercase();
                let shown: Vec<&(String, String)> = variables
                    .iter()
                    .filter(|(p, k)| {
                        filter.is_empty()
                            || p.to_ascii_uppercase().contains(&filter)
                            || k.to_ascii_uppercase().contains(&filter)
                    })
                    .collect();
                let height = ui.text_style_height(&egui::TextStyle::Body) + 6.;
                egui::ScrollArea::vertical()
                    .id_salt("alarm-picker")
                    .max_height(180.)
                    .show_rows(ui, height, shown.len(), |ui, range| {
                        for (path, kind) in &shown[range] {
                            if ui
                                .selectable_label(false, format!("{path}  ·  {kind}"))
                                .clicked()
                            {
                                let alarm = &mut settings.alarms[row];
                                alarm.variable = path.clone();
                                if alarm.condition != Condition::Expression {
                                    alarm.condition = if kind == "BOOL" {
                                        if alarm.condition == Condition::Off {
                                            Condition::Off
                                        } else {
                                            Condition::On
                                        }
                                    } else if alarm.condition.has_limit() {
                                        alarm.condition
                                    } else {
                                        Condition::Above
                                    };
                                }
                                view.pick = None;
                            }
                        }
                    });
            });
        }
        ui.separator();
        let mut remove = None;
        if view.history {
            history_ui(ui, runtime, &device_name);
        } else {
            // The code under the table keeps its place: the table takes what is left above it.
            let code_id = ui.make_persistent_id("alarm-st");
            let code_open = egui::collapsing_header::CollapsingState::load(ui.ctx(), code_id)
                .is_some_and(|state| state.is_open());
            let room = ui.available_height();
            let height = (room - if code_open { room * 0.5 } else { 34. }).max(120.);
            crate::wide_table::scroll(ui, "alarm-table", height, |ui| {
                let mut names = crate::wide_table::Pinned::new(154.);
                let mut wrong_rows = Vec::new();
                egui::Grid::new("alarm-grid")
                    .striped(true)
                    .min_col_width(40.)
                    .show(ui, |ui| {
                        // A grid gives each cell the width its column had: the headings hold the
                        // fields' widths, else the text fields shrink to the heading's (Studio
                        // 0.999.275: «Mash» for «MashTooHot»).
                        let head = |ui: &mut egui::Ui, text: &str, width: f32| {
                            ui.horizontal(|ui| {
                                ui.set_min_width(width);
                                crate::theme::column(ui, text);
                            });
                        };
                        names.cell(ui);
                        if live.is_some() {
                            head(ui, tr("State"), 0.);
                        }
                        head(ui, tr("Message"), 180.);
                        for code in &settings.languages {
                            head(ui, &format("Message ({})", &[code]), 160.);
                        }
                        for (heading, width) in [
                            ("Severity", 0.),
                            ("Condition", 0.),
                            ("Variable or expression", 250.),
                            ("Limit", 70.),
                            ("Hysteresis", 60.),
                            ("Delay", 70.),
                            ("Acknowledge", 0.),
                        ] {
                            head(ui, tr(heading), width);
                        }
                        ui.label("");
                        ui.end_row();
                        let languages = settings.languages.clone();
                        for (row, alarm) in settings.alarms.iter_mut().enumerate() {
                            names.cell(ui);
                            wrong_rows.push(problems.iter().any(|(at, _)| *at == Some(row)));
                            if live.is_some() {
                                let on = |part: &str| {
                                    value(alarm.id(part).to_ascii_uppercase())
                                        .is_some_and(|v| v.eq_ignore_ascii_case("TRUE"))
                                };
                                let count = value(alarm.id("Count").to_ascii_uppercase())
                                    .unwrap_or_default();
                                ui.horizontal(|ui| {
                                    let (text, color) = match (on("Active"), on("Unacked")) {
                                        (true, true) => {
                                            (tr("Active, not acknowledged"), crate::theme::error())
                                        }
                                        (true, false) => (tr("Active"), crate::theme::warning()),
                                        (false, true) => (
                                            tr("Cleared, not acknowledged"),
                                            crate::theme::warning(),
                                        ),
                                        (false, false) => {
                                            (tr("Normal"), ui.visuals().weak_text_color())
                                        }
                                    };
                                    ui.colored_label(color, format!("● {text}"))
                                        .on_hover_text(format("Raised {} times", &[&count]));
                                    if on("Unacked") && ui.small_button(tr("Acknowledge")).clicked()
                                    {
                                        if let Some(instance) = &instance {
                                            acknowledge
                                                .push(format!("{instance}.{}", alarm.id("Ack")));
                                        }
                                    }
                                });
                            }
                            ui.add(
                                crate::theme::field(&mut alarm.message)
                                    .desired_width(192.)
                                    .hint_text(crate::theme::hint(tr("Text for the operator")))
                                    .id_salt(("alarm-message", row)),
                            );
                            for code in &languages {
                                let mut text =
                                    alarm.messages.get(code).cloned().unwrap_or_default();
                                let hint = if alarm.message.trim().is_empty() {
                                    alarm.name.trim()
                                } else {
                                    alarm.message.trim()
                                };
                                if ui
                                    .add(
                                        crate::theme::field(&mut text)
                                            .desired_width(172.)
                                            .hint_text(crate::theme::hint(hint))
                                            .id_salt(("alarm-message-in", row, code.as_str())),
                                    )
                                    .changed()
                                {
                                    if text.is_empty() {
                                        alarm.messages.remove(code);
                                    } else {
                                        alarm.messages.insert(code.clone(), text);
                                    }
                                }
                            }
                            egui::ComboBox::from_id_salt(("alarm-severity", row))
                                .selected_text(tr(alarm.severity.label()))
                                .show_ui(ui, |ui| {
                                    for severity in Severity::ALL {
                                        ui.selectable_value(
                                            &mut alarm.severity,
                                            severity,
                                            tr(severity.label()),
                                        );
                                    }
                                });
                            egui::ComboBox::from_id_salt(("alarm-condition", row))
                                .selected_text(alarm.condition.label())
                                .show_ui(ui, |ui| {
                                    for condition in Condition::ALL {
                                        ui.selectable_value(
                                            &mut alarm.condition,
                                            condition,
                                            condition.label(),
                                        );
                                    }
                                });
                            ui.horizontal(|ui| {
                                ui.add(
                                    crate::theme::field(&mut alarm.variable)
                                        .desired_width(
                                            if alarm.condition == Condition::Expression {
                                                232.
                                            } else {
                                                162.
                                            },
                                        )
                                        .font(egui::TextStyle::Monospace)
                                        .id_salt(("alarm-variable", row)),
                                );
                                if alarm.condition != Condition::Expression
                                    && ui
                                        .small_button("…")
                                        .on_hover_text(tr("Choose from the build's variables"))
                                        .clicked()
                                {
                                    view.pick = Some(row);
                                }
                            });
                            let limits = alarm.condition.has_limit();
                            ui.add_enabled(
                                limits,
                                crate::theme::field(&mut alarm.limit)
                                    .desired_width(82.)
                                    .id_salt(("alarm-limit", row)),
                            );
                            ui.add_enabled(
                                limits,
                                crate::theme::field(&mut alarm.hysteresis)
                                    .desired_width(72.)
                                    .id_salt(("alarm-hysteresis", row)),
                            );
                            let mut delay = if alarm.delay_ms == 0 {
                                String::new()
                            } else {
                                plc_studio::visu_design::time_text(i64::from(alarm.delay_ms))
                            };
                            let response = ui.add(
                                crate::theme::field(&mut delay)
                                    .desired_width(82.)
                                    .hint_text(crate::theme::hint("0s"))
                                    .id_salt(("alarm-delay", row)),
                            );
                            if response.changed() {
                                if delay.trim().is_empty() {
                                    alarm.delay_ms = 0;
                                } else if let Some(ms) =
                                    plc_studio::visu_design::parse_time_ms(&delay)
                                        .filter(|ms| (0..=86_400_000).contains(ms))
                                {
                                    alarm.delay_ms = ms as u32;
                                }
                            }
                            response.on_hover_text(tr(
                                "On delay: the condition must hold this long (30s, 2m, T#1m30s)",
                            ));
                            ui.checkbox(&mut alarm.acknowledge, "");
                            if ui
                                .small_button("×")
                                .on_hover_text(tr("Delete the alarm"))
                                .clicked()
                            {
                                remove = Some(row);
                            }
                            ui.end_row();
                        }
                    });
                names.show(ui, |ui, row| {
                    let Some(at) = row.checked_sub(1) else {
                        crate::theme::column(ui, tr("Name"));
                        return;
                    };
                    let name = crate::theme::field(&mut settings.alarms[at].name)
                        .desired_width(152.)
                        .id_salt(("alarm-name", at));
                    ui.add(if wrong_rows[at] {
                        name.text_color(crate::theme::error())
                    } else {
                        name
                    });
                });
                if settings.alarms.is_empty() {
                    ui.weak(tr("Add the PLC's alarms with «Add alarm»."));
                }
            });
            egui::CollapsingHeader::new(tr("Generated ST"))
                .id_salt("alarm-st")
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("alarm-st-code")
                        .show(ui, |ui| match settings.generate() {
                            Ok((declarations, code)) => {
                                let mut text =
                                    format!("{}\n\n{}", declarations.join("\n"), code.join("\n"));
                                ui.add(
                                    egui::TextEdit::multiline(&mut text)
                                        .font(egui::TextStyle::Monospace)
                                        .desired_width(f32::INFINITY)
                                        .interactive(false),
                                );
                            }
                            Err(error) => {
                                ui.colored_label(crate::theme::error(), error);
                            }
                        });
                });
        }
        if let Some(row) = remove {
            settings.alarms.remove(row);
            view.pick = None;
        }
        for path in acknowledge {
            view.message = match runtime.visu_write(&path, "TRUE", false) {
                Ok(()) => format("Acknowledged ({})", &[&path]),
                Err(error) => error,
            };
        }
        if runtime.alarms.as_ref() != Some(&settings) {
            runtime.alarms = Some(settings);
        }
        self.alarm_view = view;
        if open_black_box {
            let device = self.instances[index].id;
            self.open_black_box(device);
        }
    }
}

pub use procerion_codegen::injected::declarations_end;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Settings {
        let mut high = Alarm::new("TankHigh");
        high.message = "Tank level high".into();
        high.condition = Condition::Above;
        high.variable = "Level".into();
        high.limit = "80".into();
        high.hysteresis = "5".into();
        high.delay_ms = 30;
        let mut fault = Alarm::new("PumpFault");
        fault.variable = "Fault".into();
        fault.severity = Severity::Medium;
        let mut info = Alarm::new("Running");
        info.condition = Condition::Expression;
        info.variable = "Run AND NOT Fault".into();
        info.severity = Severity::Info;
        info.acknowledge = false;
        Settings {
            program: String::new(),
            languages: Vec::new(),
            alarms: vec![high, fault, info],
        }
    }

    #[test]
    fn the_package_names_the_alarms_whose_history_the_plc_keeps() {
        use plc_runtime_client::alarms::{AlarmSetup, FILE};
        let settings = sample();
        let setup = AlarmSetup::parse(&settings.history_setup("MAININSTANCE").unwrap()).unwrap();
        let alarms: Vec<_> = setup
            .alarms
            .iter()
            .map(|a| {
                (
                    a.name.as_str(),
                    a.severity,
                    a.active.as_str(),
                    a.unacked.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            alarms,
            [
                (
                    "TankHigh",
                    4,
                    "MAININSTANCE.Alarm_TankHigh_Active",
                    Some("MAININSTANCE.Alarm_TankHigh_Unacked")
                ),
                (
                    "PumpFault",
                    3,
                    "MAININSTANCE.Alarm_PumpFault_Active",
                    Some("MAININSTANCE.Alarm_PumpFault_Unacked")
                ),
                ("Running", 1, "MAININSTANCE.Alarm_Running_Active", None),
            ]
        );
        assert_eq!(setup.alarms[0].message, "Tank level high");
        assert!(Settings::default().history_setup("MAININSTANCE").is_none());

        // The build takes it for the Procerion runtime, under the task's instance.
        let mut panel = crate::runtime::RuntimePanel::default();
        panel.alarms = Some(settings);
        assert!(
            panel.alarms_file_for_test().is_none(),
            "not for another runtime"
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(
            catalog
                .packages
                .iter()
                .find(|p| p.id == "org.procerion.runtime")
                .unwrap()
                .clone(),
        );
        let (name, text) = panel.alarms_file_for_test().unwrap();
        assert_eq!(name, FILE);
        let instance = panel.task.instance.clone();
        assert!(
            text.contains(&format!("{instance}.Alarm_TankHigh_Active")),
            "{text}"
        );
        // A connected runtime without the history: left out, the alarms run all the same.
        let snapshot = |history: bool| -> plc_runtime_client::Snapshot {
            serde_json::from_value(serde_json::json!({
                "version": "procerion-runtime 0.43.0", "state": "RUNNING", "test_server": false,
                "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false, "alarm_history": history},
            }))
            .unwrap()
        };
        panel.snapshot = Some(snapshot(false));
        assert!(panel.alarms_file_for_test().is_none());
        assert_eq!(panel.alarm_history_supported(), Some(false));
        panel.snapshot = Some(snapshot(true));
        assert!(panel.alarms_file_for_test().is_some());
    }

    #[test]
    fn alarms_are_checked_and_go_into_the_program_without_moving_its_lines() {
        let settings = sample();
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        let source = "PROGRAM Main\nVAR\n    Level : REAL;\n    Fault : BOOL;\n    Run : BOOL;\nEND_VAR\nVAR_TEMP\n    X : INT;\nEND_VAR\nRun := TRUE;\nEND_PROGRAM\n";
        let injected = settings.inject(source, "MAIN").unwrap();
        assert_eq!(injected.lines().count(), source.lines().count());
        let line = injected.lines().nth(8).unwrap();
        assert!(
            line.starts_with("END_VAR VAR ")
                && line.contains("Alarm_TankHigh_Timer : TON;")
                && line.contains("Alarms_AckAll := FALSE;"),
            "{line}"
        );
        assert!(line.contains("Alarm_TankHigh_Raw := ((Level > 80) OR (Alarm_TankHigh_Raw AND (Level > (80) - (5))));"), "{line}");
        assert!(
            line.contains(
                "IF Alarm_Running_Raw AND NOT Alarm_Running_Active THEN Alarm_Running_Count"
            ),
            "{line}"
        );
        assert!(
            !line.contains("Alarm_Running_Unacked := TRUE"),
            "no acknowledgement needed"
        );
        assert!(settings.inject(source, "Other").is_err());
        // A program without declarations takes them after its name.
        let bare = settings
            .inject("PROGRAM P\nX := 1;\nEND_PROGRAM", "P")
            .unwrap();
        assert!(bare.starts_with("PROGRAM P VAR "), "{bare}");
        // Mistakes are found before the build.
        let mut bad = sample();
        bad.alarms[1].name = "tankhigh".into();
        bad.alarms[0].limit = "8 0".into();
        bad.alarms[2].variable = "Run; Stop := TRUE".into();
        let problems = bad.problems();
        assert_eq!(
            problems.iter().map(|(at, _)| *at).collect::<Vec<_>>(),
            [Some(0), Some(1), Some(2)],
            "{problems:?}"
        );
        assert!(bad.generate().is_err());
        assert!(
            is_path("G.Values[2].X") && is_path("Tank.Level") && !is_path("A..B") && !is_path("1A")
        );
    }

    #[test]
    fn the_program_and_paths_follow_the_task_calls() {
        let calls = vec![
            crate::task::Call {
                program: "Main".into(),
                instance: "MainInstance".into(),
            },
            crate::task::Call {
                program: "Fast".into(),
                instance: "FastInstance".into(),
            },
        ];
        let mut settings = sample();
        assert_eq!(settings.instance(&calls).as_deref(), Some("MainInstance"));
        settings.program = "fast".into();
        assert_eq!(settings.instance(&calls).as_deref(), Some("FastInstance"));
        let paths = settings.live_paths("FastInstance");
        assert_eq!(
            paths[0],
            (
                "ALARM_TANKHIGH_ACTIVE".into(),
                "FastInstance.Alarm_TankHigh_Active".into()
            )
        );
        assert_eq!(paths.len(), 9);
        #[derive(Serialize, Deserialize)]
        struct Holder {
            alarms: Settings,
        }
        let text = toml::to_string(&Holder {
            alarms: settings.clone(),
        })
        .unwrap();
        assert_eq!(toml::from_str::<Holder>(&text).unwrap().alarms, settings);
    }

    #[test]
    fn the_build_writes_the_alarms_into_the_task_program_and_the_project_keeps_them() {
        let mut studio = Studio::new();
        studio.begin_alarm_configuration(None);
        assert!(!studio.project_message.is_empty());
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
        let id = studio.instances[0].id;
        studio.begin_alarm_configuration(Some(id));
        assert!(studio.active == Tab::Alarms);
        let mut settings = Settings::default();
        let mut alarm = Alarm::new("Probe");
        alarm.condition = Condition::Expression;
        alarm.variable = "TRUE".into();
        settings.alarms.push(alarm);
        studio.instances[0].runtime.alarms = Some(settings.clone());
        // Without task calls the program built (Main) takes them.
        studio.open(Tab::Main);
        studio.source =
            "PROGRAM Main\nVAR\n    X : INT;\nEND_VAR\nX := X + 1;\nEND_PROGRAM\n".into();
        let source = studio.configured_build_source().unwrap();
        assert!(source.contains("Alarm_Probe_Raw := (TRUE);"), "{source}");
        // A program no task calls is refused.
        studio.instances[0].runtime.alarms.as_mut().unwrap().program = "Nowhere".into();
        assert!(studio
            .configured_build_source()
            .unwrap_err()
            .contains("Nowhere"));
        studio.instances[0].runtime.alarms = Some(settings.clone());
        // The editor draws without a connection.
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.alarms_ui(ui));
        });
        assert_eq!(studio.instances[0].runtime.alarms.as_ref(), Some(&settings));
        // «Open the black box …» (0.999.204): the scope with its black box panel.
        let device = studio.instances[0].id;
        assert!(!studio.instances[0].runtime.scope.black_box_shown());
        studio.open_black_box(device);
        assert!(studio.tabs.contains(&crate::Tab::Scope) && studio.active == crate::Tab::Scope);
        assert!(studio.instances[0].runtime.scope.black_box_shown());
        let text = studio.project_text().unwrap();
        let path =
            std::env::temp_dir().join(format!("procerion-alarms-{}.procerion", std::process::id()));
        std::fs::write(&path, &text).unwrap();
        let mut opened = Studio::new();
        opened.runtimes = std::mem::take(&mut studio.runtimes);
        assert!(opened.load_project(&path), "{}", opened.project_message);
        let _ = std::fs::remove_file(&path);
        assert_eq!(opened.instances[0].runtime.alarms, Some(settings));
    }

    #[test]
    fn messages_per_language_reach_the_hmi_and_go_through_csv() {
        let mut settings = sample();
        assert!(settings.add_language("de"));
        assert!(settings.add_language("pt-BR"));
        assert!(!settings.add_language("de"));
        assert!(!settings.add_language("Deutsch"));
        settings.alarms[0]
            .messages
            .insert("de".into(), "Tank hoch".into());
        settings.alarms[0]
            .messages
            .insert("pt-BR".into(), " ".into());
        assert!(settings.problems().is_empty(), "{:?}", settings.problems());
        let rows = settings.hmi_rows("MainInstance");
        assert_eq!(rows[0].label, "Tank level high");
        assert_eq!(rows[0].label_in("de"), "Tank hoch");
        // An empty text is not a translation.
        assert_eq!(rows[0].label_in("pt-BR"), "Tank level high");
        assert!(rows[1].labels.is_empty());

        // Translators get a CSV and send it back with another column.
        let csv = settings.texts_csv();
        assert!(
            csv.starts_with("Name;Message;de;pt-BR\r\nTankHigh;Tank level high;Tank hoch;"),
            "{csv}"
        );
        let translated = "\u{feff}Name;Message;de;fr\r\nTankHigh;Tank level high;\"Tank \"\"hoch\"\"\";Cuve haute\r\nPumpFault;;Pumpenstörung;\r\nGone;x;y;z\r\n";
        let (changed, missing) = settings.take_texts_csv(translated).unwrap();
        assert_eq!((changed, missing), (2, vec!["Gone".to_owned()]));
        assert_eq!(settings.languages, ["de", "pt-BR", "fr"]);
        assert_eq!(settings.alarms[0].messages["de"], "Tank \"hoch\"");
        assert_eq!(settings.alarms[0].messages["fr"], "Cuve haute");
        assert_eq!(settings.alarms[1].messages["de"], "Pumpenstörung");
        assert!(!settings.alarms[1].messages.contains_key("fr"));
        assert!(settings.take_texts_csv("Alarm;Text\r\n").is_err());
        assert!(settings.take_texts_csv("Name;Message;Deutsch\r\n").is_err());

        // The project file keeps them (TOML: tables after the plain values).
        let text = toml::to_string(&settings).unwrap();
        assert_eq!(
            toml::from_str::<Settings>(&text).unwrap(),
            settings,
            "{text}"
        );

        settings.alarms[2]
            .messages
            .insert("fr".into(), "x".repeat(MAX_MESSAGE + 1));
        assert!(!settings.problems().is_empty());
        settings.remove_language("fr");
        assert!(settings
            .alarms
            .iter()
            .all(|alarm| !alarm.messages.contains_key("fr")));
        assert!(settings.problems().is_empty());
        settings.languages.push("x".into());
        assert!(!settings.problems().is_empty());
    }

    #[test]
    fn an_alarm_list_follows_the_alarm_configuration_and_the_hmi_may_acknowledge() {
        use plc_studio::visu_design::{DataRow, Design, Kind, Preset, Widget};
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
        studio.instances[0].runtime.alarms = Some(sample());
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = vec![DataRow {
            label: "Door".into(),
            binding: "Main.Door".into(),
            ..Default::default()
        }];
        design.widgets.push(list);
        let at = studio.add_visualization("Plant", design);
        // Not shown until the list asks for them.
        studio.sync_device_settings();
        assert_eq!(
            studio.visualization_list()[at].design.widgets[0]
                .preset
                .rows
                .len(),
            1
        );
        studio.project_info.as_mut().unwrap().visualizations[at]
            .design
            .widgets[0]
            .preset
            .plc_alarms = true;
        studio.sync_device_settings();
        let rows = &studio.visualization_list()[at].design.widgets[0]
            .preset
            .rows;
        let instance = studio.instances[0].runtime.task.instance.clone();
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert_eq!((rows[0].label.as_str(), rows[0].plc), ("Door", false));
        assert_eq!(rows[1].label, "Tank level high");
        assert_eq!(rows[1].binding, format!("{instance}.Alarm_TankHigh_Active"));
        assert_eq!(
            (rows[2].label.as_str(), rows[2].severity),
            ("PumpFault", Severity::Medium)
        );
        assert!(rows[1..].iter().all(|row| row.plc));
        assert!(studio.visualization_list()[at].design.validate().is_ok());
        // A change in the configuration follows; with writes the gateway may write the _Ack.
        studio.instances[0]
            .runtime
            .alarms
            .as_mut()
            .unwrap()
            .alarms
            .remove(2);
        studio.sync_device_settings();
        assert_eq!(
            studio.visualization_list()[at].design.widgets[0]
                .preset
                .rows
                .len(),
            3
        );
        let hmis = studio.instances[0].runtime.plc_hmi_hmis.clone().unwrap();
        let needs = crate::symbol_config::hmi_needs(&hmis, true);
        let access = |path: &str| {
            needs
                .iter()
                .find(|(p, _)| *p == path.to_ascii_uppercase())
                .map(|(_, a)| *a)
        };
        assert_eq!(
            access(&format!("{instance}.Alarm_TankHigh_Unacked")),
            Some(crate::symbol_config::Access::Read)
        );
        assert_eq!(
            access(&format!("{instance}.Alarm_TankHigh_Ack")),
            Some(crate::symbol_config::Access::ReadWrite)
        );
        // Switched off: the PLC rows go, the list's own stay.
        studio.project_info.as_mut().unwrap().visualizations[at]
            .design
            .widgets[0]
            .preset
            .plc_alarms = false;
        studio.sync_device_settings();
        assert_eq!(
            studio.visualization_list()[at].design.widgets[0]
                .preset
                .rows
                .len(),
            1
        );
    }

    /// The generated alarms on the runtime:
    /// `cargo test alarm_config::tests::alarms_run -- --ignored` (needs the STruC++ toolchain).
    #[test]
    #[ignore]
    fn alarms_run_on_the_procerion_runtime() {
        let mut settings = sample();
        settings.alarms[0].delay_ms = 0;
        // Level climbs 1 per scan from 0; Fault is on from the start; nobody acknowledges.
        let source = "PROGRAM Main\nVAR\n    Level : REAL;\n    Fault : BOOL := TRUE;\n    Run : BOOL := TRUE;\n    Scans : DINT;\nEND_VAR\nScans := Scans + 1;\nLevel := DINT_TO_REAL(Scans);\nIF Scans = 50 THEN Alarm_PumpFault_Ack := TRUE; END_IF;\nEND_PROGRAM\n";
        let main = settings.inject(source, "Main").unwrap();
        let program = format!("{main}\nCONFIGURATION Config0\nRESOURCE Res0 ON PLC\nTASK T(INTERVAL := T#10ms, PRIORITY := 1);\nPROGRAM MainInstance WITH T : Main;\nEND_RESOURCE\nEND_CONFIGURATION\n");
        let values = crate::sfc::tests::run_native(&program, 100, "MAININSTANCE.ALARM_TANKHIGH_ACTIVE,MAININSTANCE.ALARM_TANKHIGH_COUNT,MAININSTANCE.ALARM_PUMPFAULT_ACTIVE,MAININSTANCE.ALARM_PUMPFAULT_UNACKED,MAININSTANCE.ALARM_RUNNING_ACTIVE,MAININSTANCE.ALARMS_ACTIVE,MAININSTANCE.ALARMS_UNACKED,MAININSTANCE.ALARMS_HIGHEST");
        assert_eq!(
            values["MAININSTANCE.ALARM_TANKHIGH_ACTIVE"], true,
            "{values}"
        );
        assert_eq!(values["MAININSTANCE.ALARM_TANKHIGH_COUNT"], 1, "{values}");
        assert_eq!(
            values["MAININSTANCE.ALARM_PUMPFAULT_ACTIVE"], true,
            "{values}"
        );
        assert_eq!(
            values["MAININSTANCE.ALARM_PUMPFAULT_UNACKED"], false,
            "acknowledged at scan 50: {values}"
        );
        assert_eq!(
            values["MAININSTANCE.ALARM_RUNNING_ACTIVE"], false,
            "{values}"
        );
        assert_eq!(values["MAININSTANCE.ALARMS_ACTIVE"], 2, "{values}");
        assert_eq!(values["MAININSTANCE.ALARMS_UNACKED"], 1, "{values}");
        assert_eq!(values["MAININSTANCE.ALARMS_HIGHEST"], 4, "{values}");
    }
}
