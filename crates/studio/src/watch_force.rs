//! Forcing variables from Watch. Off until switched on for a connection; every force is
//! confirmed, logged in the project's audit log before it is sent, and listed until it is
//! released. Runtimes cannot list their forces, so the list only knows what Studio did.
use eframe::egui;
use plc_runtime_client::{IecValue, Symbol, WriteMode, WriteTarget};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Write, path::PathBuf};


#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// The runtime accepted the force.
    Accepted,
    /// The force failed, but the runtime may have applied it anyway.
    Uncertain,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Forced {
    pub program: String,
    pub symbol: Symbol,
    pub value: IecValue,
    pub state: State,
}

/// A force waiting for confirmation.
pub struct Draft {
    pub program: String,
    pub symbol: Symbol,
    pub previous: Option<String>,
    pub input: String,
    pub error: String,
}

pub enum Command {
    Force(String, Symbol, IecValue, Option<String>),
    Release(Vec<Forced>),
}

struct Pending {
    program: String,
    mode: WriteMode,
    targets: Vec<(Symbol, Option<IecValue>, Option<String>)>,
}

/// Who forced what, for the audit log. Never holds passwords or tokens.
pub struct Context<'a> {
    pub endpoint: &'a str,
    pub runtime: &'a str,
    pub user: &'a str,
}

pub struct Forces {
    pub enabled: bool,
    active: BTreeMap<String, Forced>,
    pub draft: Option<Draft>,
    pending: Option<Pending>,
    warned: bool,
    audit: PathBuf,
}

impl Default for Forces {
    fn default() -> Self {
        Self {
            enabled: false,
            active: BTreeMap::new(),
            draft: None,
            pending: None,
            warned: false,
            audit: plc_studio::state::path("audit/writes.jsonl"),
        }
    }
}

impl Forces {
    #[cfg(test)]
    pub fn with_audit(audit: PathBuf) -> Self {
        Self {
            audit,
            ..Self::default()
        }
    }

    pub fn is_forced(&self, path: &str) -> bool {
        self.active.contains_key(path)
    }

    pub fn active(&self) -> impl Iterator<Item = &Forced> {
        self.active.values()
    }

    pub fn begin(&mut self, program: &str, symbol: Symbol, previous: Option<String>) {
        self.draft = Some(Draft {
            program: program.into(),
            input: previous.clone().unwrap_or_default(),
            symbol,
            previous,
            error: String::new(),
        });
    }

    /// Whether a connection change or upload may go ahead. With active forces the first
    /// attempt returns the warning; the next one goes ahead.
    pub fn allow_leave(&mut self) -> Result<(), String> {
        if self.active.is_empty() || self.warned {
            return Ok(());
        }
        self.warned = true;
        Err(crate::i18n::format("{} variabler er forcet. Frigi dem først, eller gjenta handlingen for å fortsette: forcingene blir da liggende i runtime.", &[&self.active.len().to_string()]))
    }

    /// Forgets the forces and switches forcing off, logging every force left in the
    /// runtime.
    pub fn reset(&mut self, context: &Context) -> Result<(), String> {
        let left: Vec<_> = std::mem::take(&mut self.active).into_values().collect();
        *self = Self {
            audit: std::mem::take(&mut self.audit),
            ..Self::default()
        };
        for forced in left {
            self.log(
                context,
                &forced.program,
                WriteMode::Force,
                &forced.symbol,
                None,
                Some(&forced.value),
                "left_forced",
                "",
            )?;
        }
        Ok(())
    }

    /// Logs and returns the request for `command`. Nothing is sent when the log cannot
    /// be written.
    pub fn request(
        &mut self,
        command: Command,
        context: &Context,
    ) -> Result<Vec<(String, WriteMode, Vec<WriteTarget>)>, String> {
        if self.pending.is_some() {
            return Err(crate::i18n::tr("En skriving venter allerede på svar fra runtime").into());
        }
        let pending: Vec<Pending> = match command {
            Command::Force(program, symbol, value, previous) => vec![Pending {
                program,
                mode: WriteMode::Force,
                targets: vec![(symbol, Some(value), previous)],
            }],
            Command::Release(forces) => {
                let mut programs: BTreeMap<String, Vec<_>> = BTreeMap::new();
                for forced in forces {
                    programs.entry(forced.program).or_default().push((
                        forced.symbol,
                        None,
                        Some(forced.value.display()),
                    ));
                }
                programs
                    .into_iter()
                    .map(|(program, targets)| Pending {
                        program,
                        mode: WriteMode::Release,
                        targets,
                    })
                    .collect()
            }
        };
        let [pending] = <[Pending; 1]>::try_from(pending).map_err(|_| {
            crate::i18n::tr("Forcingene tilhører flere programmer; frigi dem hver for seg").to_string()
        })?;
        let mut requests = Vec::new();
        for (symbol, value, previous) in &pending.targets {
            self.log(
                context,
                &pending.program,
                pending.mode,
                symbol,
                previous.as_deref(),
                value.as_ref(),
                "requested",
                "",
            )?;
            requests.push(match value {
                Some(value) => WriteTarget::with_value(symbol.clone(), value.clone())?,
                None => WriteTarget::release(symbol.clone()),
            });
        }
        let request = vec![(pending.program.clone(), pending.mode, requests)];
        self.pending = Some(pending);
        Ok(request)
    }

    /// Logs a single write that is not a force (a command from the Visu preview).
    /// `value` is as shown in the log; a secret comes masked.
    pub fn log_write(
        &self,
        context: &Context,
        program: &str,
        symbol: &Symbol,
        value: &str,
        result: Result<(), &str>,
    ) -> Result<(), String> {
        let (outcome, error) = match result {
            Ok(()) => ("accepted", ""),
            Err(error) => ("failed", error),
        };
        self.log_value(context, program, WriteMode::Write, symbol, Some(value), outcome, error)
    }

    /// Records the runtime's answer to the last request and returns the status text.
    pub fn finish(&mut self, result: Result<(), &str>, context: &Context) -> String {
        let Some(pending) = self.pending.take() else {
            return crate::i18n::tr("Svar på en skriving Studio ikke venter på").into();
        };
        let mut log_error = None;
        for (symbol, value, previous) in &pending.targets {
            let (outcome, error) = match result {
                Ok(()) => ("accepted", ""),
                Err(error) => ("failed", error),
            };
            if let Err(error) = self.log(
                context,
                &pending.program,
                pending.mode,
                symbol,
                previous.as_deref(),
                value.as_ref(),
                outcome,
                error,
            ) {
                log_error = Some(error);
            }
            match (pending.mode, value, result) {
                (WriteMode::Release, _, Ok(())) => {
                    self.active.remove(&symbol.path);
                }
                (WriteMode::Release, _, Err(_)) => {
                    if let Some(forced) = self.active.get_mut(&symbol.path) {
                        forced.state = State::Uncertain;
                    }
                }
                (_, Some(value), result) => {
                    self.active.insert(
                        symbol.path.clone(),
                        Forced {
                            program: pending.program.clone(),
                            symbol: symbol.clone(),
                            value: value.clone(),
                            state: if result.is_ok() {
                                State::Accepted
                            } else {
                                State::Uncertain
                            },
                        },
                    );
                }
                _ => {}
            }
        }
        self.warned = false;
        let mut message = match (pending.mode, result) {
            (WriteMode::Release, Ok(())) => {
                crate::i18n::format("{} force frigitt.", &[&pending.targets.len().to_string()])
            }
            (_, Ok(())) => crate::i18n::format("{} forcet. Runtime bruker verdien fra neste scan; Watch viser når den er satt.", &[&crate::spelling::shown(&pending.targets[0].0.path)]),
            (WriteMode::Release, Err(error)) => crate::i18n::format("Frigiving feilet: {}. Variabelen kan fortsatt være forcet.", &[error]),
            (_, Err(error)) => crate::i18n::format("Force feilet: {}. Runtime kan likevel ha brukt verdien; frigi variabelen for å være sikker.", &[error]),
        };
        if let Some(error) = log_error {
            message.push_str(&format!(" {} {error}", crate::i18n::tr("Revisjonsloggen kunne ikke skrives:")));
        }
        message
    }

    #[allow(clippy::too_many_arguments)]
    fn log(
        &self,
        context: &Context,
        program: &str,
        mode: WriteMode,
        symbol: &Symbol,
        previous: Option<&str>,
        value: Option<&IecValue>,
        result: &str,
        error: &str,
    ) -> Result<(), String> {
        let value = value.map(IecValue::display);
        self.record(context, program, mode, symbol, previous, value.as_deref(), result, error)
    }

    /// Logs a write whose value is given as shown (a secret comes masked).
    #[allow(clippy::too_many_arguments)]
    fn log_value(
        &self,
        context: &Context,
        program: &str,
        mode: WriteMode,
        symbol: &Symbol,
        value: Option<&str>,
        result: &str,
        error: &str,
    ) -> Result<(), String> {
        self.record(context, program, mode, symbol, None, value, result, error)
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        context: &Context,
        program: &str,
        mode: WriteMode,
        symbol: &Symbol,
        previous: Option<&str>,
        value: Option<&str>,
        result: &str,
        error: &str,
    ) -> Result<(), String> {
        let record = json!({
            "time": plc_studio::visu_alarms::local_timestamp(),
            "endpoint": context.endpoint,
            "runtime": context.runtime,
            "user": context.user,
            "program": program,
            "mode": mode.as_str(),
            "path": symbol.path,
            "type": symbol.kind,
            "previous": previous,
            "value": value,
            "result": result,
            "error": if error.is_empty() { Value::Null } else { error.into() },
        });
        let write = || -> std::io::Result<()> {
            if let Some(parent) = self.audit.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&self.audit)?;
            writeln!(file, "{record}")
        };
        write().map_err(|error| format!("{}: {error}", self.audit.display()))
    }

    /// The active forces and the confirmation dialog. The switch (`enabled`) is in the Watch
    /// toolbar.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        values: &BTreeMap<String, String>,
        can_send: bool,
    ) -> Option<Command> {
        let mut command = None;
        if !self.active.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.strong(crate::i18n::tr("Forcet av Studio:"));
                for forced in self.active.values() {
                    let shown = values.get(&forced.symbol.path);
                    let status = match forced.state {
                        State::Uncertain => crate::i18n::tr("usikker"),
                        State::Accepted if shown == Some(&forced.value.display()) => crate::i18n::tr("bekreftet"),
                        State::Accepted => crate::i18n::tr("venter på Watch"),
                    };
                    ui.label(format!(
                        "{} = {} ({status})",
                        crate::spelling::shown(&forced.symbol.path),
                        forced.value.display()
                    ));
                    if ui
                        .add_enabled(
                            can_send,
                            egui::Button::new(crate::i18n::tr("Frigi")).small(),
                        )
                        .clicked()
                    {
                        command = Some(Command::Release(vec![forced.clone()]));
                    }
                }
                if ui
                    .add_enabled(can_send, egui::Button::new(crate::i18n::tr("Frigi alle")))
                    .clicked()
                {
                    command = Some(Command::Release(self.active.values().cloned().collect()));
                }
            });
        }
        let mut close = false;
        if let Some(draft) = &mut self.draft {
            egui::Window::new(crate::i18n::tr("Force variabel"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0., 0.])
                .show(ui.ctx(), |ui| {
                    ui.label(format!("{} : {}", crate::spelling::shown(&draft.symbol.path), draft.symbol.kind));
                    ui.label(format!(
                        "{}: {}",
                        crate::i18n::tr("Nåværende verdi"),
                        draft.previous.as_deref().unwrap_or("—")
                    ));
                    ui.horizontal(|ui| {
                        ui.label(crate::i18n::tr("Ny verdi"));
                        ui.add(crate::theme::field(&mut draft.input));
                    });
                    crate::theme::note(ui, hint(&draft.symbol.kind));
                    if !draft.error.is_empty() {
                        ui.colored_label(crate::theme::error(), &draft.error);
                    }
                    ui.colored_label(
                        crate::theme::warning(),
                        crate::i18n::tr(
                            "Runtime låser variabelen til denne verdien til du frigir den.",
                        ),
                    );
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::primary(ui, can_send, crate::i18n::tr("Force"))
                            .clicked()
                        {
                            match parse(&draft.symbol.kind, &draft.input) {
                                Ok(value) => {
                                    command = Some(Command::Force(
                                        draft.program.clone(),
                                        draft.symbol.clone(),
                                        value,
                                        draft.previous.clone(),
                                    ));
                                    close = true;
                                }
                                Err(error) => draft.error = error,
                            }
                        }
                        if ui.button(crate::i18n::tr("Avbryt")).clicked() {
                            close = true;
                        }
                    });
                });
        }
        if close {
            self.draft = None;
        }
        command
    }
}

fn hint(kind: &str) -> &'static str {
    match kind {
        "BOOL" => crate::i18n::tr("TRUE eller FALSE"),
        "REAL" | "LREAL" => crate::i18n::tr("Desimaltall, for eksempel 1.5"),
        "TIME" => crate::i18n::tr("Millisekunder, eller T#1500ms / T#1.5s"),
        _ => crate::i18n::tr("Heltall, også 16#FF og 2#1010"),
    }
}

pub use plc_studio::iec_text::parse;

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(path: &str, kind: &str) -> Symbol {
        Symbol {
            path: path.into(),
            kind: kind.into(),
            address: json!({"array": 0, "element": 1}),
        }
    }

    fn context() -> Context<'static> {
        Context {
            endpoint: "https://localhost:8443",
            runtime: "org.procerion.openplc",
            user: "operator",
        }
    }

    #[test]
    fn typed_input_follows_iec_literals_and_type_ranges() {
        assert_eq!(parse("BOOL", "true").unwrap(), IecValue::Bool(true));
        assert_eq!(parse("BOOL", "0").unwrap(), IecValue::Bool(false));
        assert_eq!(parse("INT", " -20 ").unwrap(), IecValue::Int(-20));
        assert_eq!(parse("WORD", "16#FF_FF").unwrap(), IecValue::Word(u16::MAX));
        assert_eq!(parse("BYTE", "2#1010").unwrap(), IecValue::Byte(10));
        assert_eq!(
            parse("LINT", "9007199254740993").unwrap(),
            IecValue::Lint(9_007_199_254_740_993)
        );
        assert_eq!(
            parse("ULINT", "16#FFFFFFFFFFFFFFFF").unwrap(),
            IecValue::Ulint(u64::MAX)
        );
        assert_eq!(parse("REAL", "1.5").unwrap(), IecValue::Real(1.5));
        assert_eq!(parse("REAL", "1,5").unwrap(), IecValue::Real(1.5), "a decimal comma");
        assert_eq!(
            parse("TIME", "T#1.5s").unwrap(),
            IecValue::Time(1_500_000_000)
        );
        assert_eq!(parse("TIME", "250").unwrap(), IecValue::Time(250_000_000));
        for (kind, input) in [
            ("BOOL", "2"),
            ("INT", "40000"),
            ("USINT", "-1"),
            ("INT", "1.5"),
            ("INT", "3#12"),
            ("REAL", "NaN"),
            ("REAL", "1e39"),
            ("TIME", "T#0.5ns"),
            ("WSTRING", "x"),
        ] {
            assert!(parse(kind, input).is_err(), "{kind} {input}");
        }
    }

    #[test]
    fn forces_are_logged_before_sending_and_tracked_until_released() {
        let dir = std::env::temp_dir().join(format!("procerion-force-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut forces = Forces {
            audit: dir.join("writes.jsonl"),
            ..Forces::default()
        };
        let speed = symbol("MAIN.SPEED", "INT");
        let requests = forces
            .request(
                Command::Force(
                    "p1".into(),
                    speed.clone(),
                    IecValue::Int(7),
                    Some("3".into()),
                ),
                &context(),
            )
            .unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].1, WriteMode::Force);
        assert_eq!(requests[0].2[0].value, Some(json!(7)));
        assert!(forces
            .request(Command::Release(Vec::new()), &context())
            .is_err());
        assert!(forces.finish(Ok(()), &context()).contains("forced"));
        assert!(forces.is_forced("MAIN.SPEED"));
        let forced: Vec<_> = forces.active().cloned().collect();
        assert_eq!(forced[0].state, State::Accepted);

        assert!(forces.allow_leave().is_err());
        assert!(forces.allow_leave().is_ok());

        forces
            .request(Command::Release(forced.clone()), &context())
            .unwrap();
        assert!(forces
            .finish(Err("timeout"), &context())
            .contains("still"));
        assert_eq!(forces.active().next().unwrap().state, State::Uncertain);
        forces
            .request(Command::Release(forced), &context())
            .unwrap();
        forces.finish(Ok(()), &context());
        assert!(!forces.is_forced("MAIN.SPEED"));

        forces
            .request(
                Command::Force("p1".into(), speed, IecValue::Int(9), None),
                &context(),
            )
            .unwrap();
        assert!(forces.finish(Err("lost"), &context()).contains("release"));
        assert_eq!(forces.active().next().unwrap().state, State::Uncertain);
        forces.enabled = true;
        forces.reset(&context()).unwrap();
        assert!(!forces.enabled);
        assert_eq!(forces.active().count(), 0);

        let log = std::fs::read_to_string(dir.join("writes.jsonl")).unwrap();
        let records: Vec<Value> = log
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let results: Vec<_> = records
            .iter()
            .map(|r| r["result"].as_str().unwrap())
            .collect();
        assert_eq!(
            results,
            [
                "requested",
                "accepted",
                "requested",
                "failed",
                "requested",
                "accepted",
                "requested",
                "failed",
                "left_forced"
            ]
        );
        assert_eq!(records[0]["previous"], "3");
        assert_eq!(records[0]["value"], "7");
        assert_eq!(records[0]["user"], "operator");
        assert!(!log.to_lowercase().contains("password"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn nothing_is_sent_when_the_audit_log_cannot_be_written() {
        let blocker =
            std::env::temp_dir().join(format!("procerion-force-file-{}", std::process::id()));
        std::fs::write(&blocker, "").unwrap();
        let mut forces = Forces {
            audit: blocker.join("writes.jsonl"),
            ..Forces::default()
        };
        let request = forces.request(
            Command::Force("p1".into(), symbol("A", "BOOL"), IecValue::Bool(true), None),
            &context(),
        );
        assert!(request.is_err());
        assert!(forces.finish(Ok(()), &context()).contains("not waiting"));
        std::fs::remove_file(&blocker).unwrap();
    }
}
