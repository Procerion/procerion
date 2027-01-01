//! Ordered task call editing and a device-scoped POU browser.
use super::*;
#[derive(Clone)]
enum Jump {
    Call(usize),
    St(build_diagnostics::Diagnostic),
    Declaration(usize, build_diagnostics::Diagnostic),
    Block(usize, u64, u64),
    Semantic(build_diagnostics::Diagnostic),
}
#[derive(Default)]
pub(super) struct Navigation {
    revision: String,
    owner: Option<u64>,
    index: Option<usize>,
}
impl Studio {
    fn task_jump_targets(&self) -> Vec<(String, Jump)> {
        if !self.current_runtime().task.has_calls() || self.current_runtime().task.calls.len() > 32
        {
            return Vec::new();
        }
        let mut targets = Vec::new();
        for finding in self.task_findings() {
            if let Some(call) = finding.call {
                targets.push((
                    format!("call {call}: {}", finding.message),
                    Jump::Call(call),
                ));
            }
        }
        for issue in self.task_st_preflight() {
            targets.push((
                format!(
                    "{:?}:{}:{}:{}",
                    issue.object, issue.line, issue.column, issue.message
                ),
                Jump::St(issue),
            ));
        }
        let mut inspected = std::collections::BTreeSet::new();
        for call in self.current_runtime().task.entries() {
            let Ok(Tab::Object(index)) = self.resolve_task_program(&call.program) else {
                continue;
            };
            let object = &self.objects[index];
            if !inspected.insert(index) || object.language != objects::Language::Fbd {
                continue;
            }
            for issue in build_diagnostics::local_structure(
                &object.declarations,
                st_language::Dialect::Portable,
            ) {
                targets.push((
                    format!(
                        "decl {index}:{}:{}:{}",
                        issue.line, issue.column, issue.message
                    ),
                    Jump::Declaration(index, issue),
                ));
            }
            for finding in fbd_compile::block_findings(&object.fbd.document, &object.declarations) {
                targets.push((
                    format!(
                        "block {index}:{}:{}:{}",
                        finding.network, finding.block, finding.message
                    ),
                    Jump::Block(index, finding.network, finding.block),
                ));
            }
        }
        if self.task_check_is_current() {
            if let Some(Ok(report)) = &self.task_semantic.result {
                for finding in self.task_semantic.filter.visible(report) {
                    let issue = &finding.location;
                    targets.push((
                        format!(
                            "semantic {:?}:{}:{}:{}",
                            issue.object, issue.line, issue.column, issue.message
                        ),
                        Jump::Semantic(issue.clone()),
                    ));
                }
            }
        }
        targets
    }
    fn navigate_task_finding(&mut self, previous: bool) {
        let targets = self.task_jump_targets();
        let revision = targets
            .iter()
            .map(|(key, _)| key.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if self.task_navigation.owner != self.active_device
            || self.task_navigation.revision != revision
        {
            self.task_navigation.owner = self.active_device;
            self.task_navigation.revision = revision;
            self.task_navigation.index = None;
        }
        if targets.is_empty() {
            self.task_navigation.index = None;
            return;
        }
        let index = match self.task_navigation.index {
            None if previous => targets.len() - 1,
            None => 0,
            Some(index) if previous => (index + targets.len() - 1) % targets.len(),
            Some(index) => (index + 1) % targets.len(),
        };
        self.task_navigation.index = Some(index);
        match targets[index].1.clone() {
            Jump::Call(call) => {
                self.current_runtime_mut().reveal_task_call(call);
                self.open(Tab::Tasks);
            }
            Jump::St(issue) => self.reveal_task_local_st(issue),
            Jump::Declaration(index, issue) => {
                if self.objects[index].reveal_declaration_issue(&issue) {
                    self.open(Tab::Object(index));
                }
            }
            Jump::Block(index, network, block) => {
                if self.objects[index].fbd.reveal_block(network, block) {
                    self.open(Tab::Object(index));
                }
            }
            Jump::Semantic(issue) => self.reveal_task_diagnostic(issue),
        }
    }
    pub(super) fn task_diagnostic_shortcuts(&mut self, ctx: &egui::Context) {
        if !self.show_messages || self.message_tab != 4 {
            return;
        }
        let previous =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::SHIFT, egui::Key::F4));
        let next = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F4));
        if previous || next {
            self.navigate_task_finding(previous);
        }
    }
    pub(super) fn task_diagnostics_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong(&self.current_runtime().task.name);
            let enabled = !self.task_jump_targets().is_empty();
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(crate::i18n::tr("Forrige task-funn")),
                )
                .on_hover_text("Shift+F4")
                .clicked()
            {
                self.navigate_task_finding(true);
            }
            if ui
                .add_enabled(
                    enabled,
                    egui::Button::new(crate::i18n::tr("Neste task-funn")),
                )
                .on_hover_text("F4")
                .clicked()
            {
                self.navigate_task_finding(false);
            }
            if ui
                .button(crate::i18n::tr("Åpne task-konfigurasjon"))
                .clicked()
            {
                self.open(Tab::Tasks);
            }
        });
        if !self.current_runtime().task.has_calls() {
            ui.weak(crate::i18n::tr(
                "Legg til programkall i task-konfigurasjonen for samlet analyse.",
            ));
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("task-diagnostics-panel")
            .show(ui, |ui| {
                ui.push_id("bottom-task-analysis", |ui| self.task_check_ui(ui));
            });
    }
    pub(super) fn update_task_auto_check(&mut self, ctx: &egui::Context, now: std::time::Instant) {
        if self.task_auto_owner != self.active_device {
            self.task_auto_check.reset();
            self.task_auto_owner = self.active_device;
        }
        if !self.task_auto_check.enabled || !self.current_runtime().task.has_calls() {
            self.task_auto_check.reset();
            return;
        }
        let Ok(source) = self.configured_build_source() else {
            self.task_auto_check.reset();
            return;
        };
        let checked = if self.task_semantic_owner == self.active_device {
            self.task_semantic.source.as_str()
        } else {
            ""
        };
        if self
            .task_auto_check
            .ready(&source, checked, self.task_semantic.busy, now)
        {
            self.task_semantic_owner = self.active_device;
            self.task_semantic.request(source, ctx);
        }
        if let Some(delay) = self.task_auto_check.repaint_after(now) {
            ctx.request_repaint_after(delay);
        }
    }
    fn task_st_preflight(&self) -> Vec<build_diagnostics::Diagnostic> {
        if self.current_runtime().task.calls.len() > 32 {
            return Vec::new();
        }
        let mut selected = std::collections::BTreeSet::new();
        let mut main = false;
        for call in self.current_runtime().task.entries() {
            match self.resolve_task_program(&call.program) {
                Ok(Tab::Main) => main = true,
                Ok(Tab::Object(index)) => {
                    selected.insert(index);
                }
                _ => {}
            }
        }
        let mut findings = Vec::new();
        for (index, object) in self.objects.iter().enumerate() {
            if object.owner != self.active_device
                || object.language != objects::Language::St
                || (object.kind == objects::Kind::Program && !selected.contains(&index))
            {
                continue;
            }
            for mut issue in build_diagnostics::local_structure(&object.source, self.dialect) {
                issue.object = Some(index);
                issue.source = object.name.clone();
                findings.push(issue);
            }
        }
        if main {
            for mut issue in build_diagnostics::local_structure(&self.source, self.dialect) {
                issue.source = "Main".into();
                findings.push(issue);
            }
        }
        findings
    }
    fn reveal_task_local_st(&mut self, issue: build_diagnostics::Diagnostic) {
        if issue.object.is_some() {
            self.reveal_diagnostic(issue);
        } else if self
            .current_runtime()
            .task
            .entries()
            .iter()
            .any(|call| call.program == "@main")
        {
            if let Some(range) = build_diagnostics::range(&self.source, &issue) {
                self.editor.reveal(range);
                self.open(Tab::Main);
            }
        }
    }
    fn task_local_report(&self) -> Vec<String> {
        let mut report: Vec<_> = self
            .task_findings()
            .into_iter()
            .map(|finding| finding.message)
            .collect();
        if self.current_runtime().task.calls.len() > 32 {
            return report;
        }
        report.extend(self.task_st_preflight().iter().map(|issue| {
            format!(
                "{}:{}:{}: {}",
                issue.source, issue.line, issue.column, issue.message
            )
        }));
        let mut inspected = std::collections::BTreeSet::new();
        for call in self.current_runtime().task.entries() {
            let Ok(Tab::Object(index)) = self.resolve_task_program(&call.program) else {
                continue;
            };
            let object = &self.objects[index];
            if !inspected.insert(index) || object.language != objects::Language::Fbd {
                continue;
            }
            let declarations = build_diagnostics::local_structure(
                &object.declarations,
                st_language::Dialect::Portable,
            );
            for issue in &declarations {
                report.push(format!(
                    "{}:{}:{}: {}",
                    object.name, issue.line, issue.column, issue.message
                ));
            }
            if declarations.is_empty() {
                if let Err(error) = bindings::variables(&object.declarations) {
                    report.push(format!("{}: {error}", object.name));
                }
            }
            if let Err(error) = object.fbd.document.validate() {
                report.push(format!("{}: {error}", object.name));
            }
            for finding in fbd_compile::block_findings(&object.fbd.document, &object.declarations) {
                report.push(format!(
                    "{} [network {}, block {}]: {}",
                    object.name, finding.network, finding.block, finding.message
                ));
            }
        }
        report
    }
    pub(super) fn task_check_ui(&mut self, ui: &mut egui::Ui) {
        if !self.current_runtime().task.has_calls() {
            return;
        }
        ui.separator();
        let report = self.task_local_report();
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::i18n::format(
                "Lokale task-funn: {}",
                &[&report.len().to_string()],
            ));
            if ui
                .add_enabled(
                    !report.is_empty(),
                    egui::Button::new(crate::i18n::tr("Kopier lokale task-funn")),
                )
                .clicked()
            {
                ui.ctx().copy_text(report.join("\n"));
            }
        });
        crate::theme::note(ui, crate::i18n::tr("Lokal kontroll omfatter task-oppsett, ST-deklarasjoner og FBD-struktur. Kjør Kontroller task for syntaks og typer."));
        let st_findings = self.task_st_preflight();
        if !st_findings.is_empty() {
            egui::CollapsingHeader::new(format!(
                "{} ({})",
                crate::i18n::tr("Lokal ST-kontroll"),
                st_findings.len()
            ))
            .default_open(true)
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("task-st-preflight")
                    .max_height(160.)
                    .show(ui, |ui| {
                        for issue in st_findings.iter().take(200) {
                            if ui
                                .link(
                                    egui::RichText::new(format!(
                                        "{}:{}:{}: {}",
                                        issue.source, issue.line, issue.column, issue.message
                                    ))
                                    .color(crate::theme::error()),
                                )
                                .clicked()
                            {
                                self.reveal_task_local_st(issue.clone());
                            }
                        }
                    });
                if st_findings.len() > 200 {
                    crate::theme::note(ui, crate::i18n::tr("Viser de første 200 funnene"));
                }
            });
        }
        ui.checkbox(
            &mut self.task_auto_check.enabled,
            crate::i18n::tr("Kontroller task automatisk"),
        )
        .on_hover_text(crate::i18n::tr(
            "Kontroller hele tasken etter 750 ms skrivepause. Ingen bygging eller PLS-kontakt.",
        ));
        let source = self.configured_build_source();
        if ui
            .add_enabled(
                source.is_ok() && !self.task_semantic.busy,
                egui::Button::new(crate::i18n::tr("Kontroller task")),
            )
            .on_hover_text(crate::i18n::tr(
                "Kontroller alle task-kall og avhengigheter uten bygging eller PLS-kontakt.",
            ))
            .clicked()
        {
            self.task_semantic_owner = self.active_device;
            self.task_semantic
                .request(source.as_ref().unwrap().clone(), ui.ctx());
        }
        if let Err(error) = &source {
            ui.colored_label(crate::theme::error(), error);
        }
        let mut inspected = std::collections::BTreeSet::new();
        for call in self.current_runtime().task.entries().into_iter().take(32) {
            if let Ok(Tab::Object(index)) = self.resolve_task_program(&call.program) {
                if !inspected.insert(index)
                    || self.objects[index].language != objects::Language::Fbd
                {
                    continue;
                }
                if ui
                    .push_id(("task-declarations", index), |ui| {
                        self.objects[index].fbd_declaration_problems_ui(ui)
                    })
                    .inner
                {
                    self.open(Tab::Object(index));
                }
                let object = &self.objects[index];
                let findings =
                    fbd_compile::block_findings(&object.fbd.document, &object.declarations);
                if !findings.is_empty() {
                    egui::CollapsingHeader::new(format!(
                        "{}: {} ({})",
                        object.name,
                        crate::i18n::tr("FBD-kontroll"),
                        findings.len()
                    ))
                    .id_salt(("task-fbd-preflight", index))
                    .default_open(true)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(140.)
                            .show(ui, |ui| {
                                for finding in findings.iter().take(200) {
                                    if ui
                                        .link(
                                            egui::RichText::new(&finding.message)
                                                .color(crate::theme::error()),
                                        )
                                        .clicked()
                                    {
                                        self.objects[index]
                                            .fbd
                                            .reveal_block(finding.network, finding.block);
                                        self.open(Tab::Object(index));
                                    }
                                }
                            });
                        if findings.len() > 200 {
                            crate::theme::note(ui, crate::i18n::tr("Viser de første 200 funnene"));
                        }
                    });
                }
            }
        }
        if self.task_semantic.result.is_some() || self.task_semantic.busy {
            let current = if self.task_semantic_owner == self.active_device {
                source.as_deref().unwrap_or("")
            } else {
                ""
            };
            let target = ui
                .push_id("task-semantic", |ui| self.task_semantic.show(ui, current))
                .inner;
            if let Some(issue) = target {
                self.reveal_task_diagnostic(issue);
            }
        }
        crate::theme::note(ui, 
            crate::i18n::tr("FBD-diagnostikk markerer blokken som eier den genererte setningen. Uavklarte plasseringer vises som tekst."),
        );
    }
    fn task_check_is_current(&self) -> bool {
        self.task_semantic_owner == self.active_device
            && self.current_runtime().task.has_calls()
            && self
                .configured_build_source()
                .is_ok_and(|source| source == self.task_semantic.result_source)
    }
    pub(super) fn reveal_task_diagnostic(&mut self, issue: build_diagnostics::Diagnostic) {
        if !self.task_check_is_current() {
            return;
        }
        if let Some(index) = issue.object {
            if let Some(object) = self.objects.get_mut(index).filter(|object| {
                object.owner == self.active_device
                    && object.name == issue.source
                    && matches!(
                        object.language,
                        objects::Language::Fbd | objects::Language::Ld
                    )
            }) {
                if object.reveal_fbd_diagnostic(&issue) {
                    self.open(Tab::Object(index));
                }
            } else {
                self.reveal_diagnostic(issue);
            }
        } else if self
            .current_runtime()
            .task
            .entries()
            .iter()
            .any(|call| call.program == "@main")
        {
            if let Some(range) = build_diagnostics::range(&self.source, &issue) {
                self.editor.reveal(range);
                self.open(Tab::Main);
            }
        }
    }
    pub(super) fn task_findings(&self) -> Vec<task::Finding> {
        let settings = &self.current_runtime().task;
        let mut findings = settings.findings();
        if settings.calls.len() > 32 {
            return findings;
        }
        for (index, call) in settings.entries().iter().enumerate() {
            if !task::valid_reference(&call.program) {
                continue;
            }
            if let Ok(Tab::Object(object_index)) = self.resolve_task_program(&call.program) {
                let object = &self.objects[object_index];
                if object.language == objects::Language::Ld {
                    if let Err(error) = object.ladder.compile(&object.name, &object.declarations) {
                        findings.push(task::Finding {
                            call: Some(index),
                            message: format!(
                                "Call {} [{}] · {}: {error}",
                                index + 1,
                                call.instance,
                                object.name
                            ),
                        });
                    }
                }
            }
            if let Err(error) = self.resolve_task_program(&call.program) {
                findings.push(task::Finding {
                    call: Some(index),
                    message: format!("Call {} [{}]: {error}", index + 1, call.instance),
                });
            }
        }
        findings
    }
    pub(super) fn task_problems_ui(&mut self, ui: &mut egui::Ui) {
        let findings = self.task_findings();
        if findings.is_empty() {
            ui.weak(crate::i18n::tr("Task-oppsettet har ingen kjente konfigurasjonsfeil. Programkildene kontrolleres ved bygging."));
            return;
        }
        egui::CollapsingHeader::new(format!(
            "{} ({})",
            crate::i18n::tr("Task-diagnostikk"),
            findings.len()
        ))
        .default_open(true)
        .show(ui, |ui| {
            crate::theme::note(ui, crate::i18n::tr(
                "Klikk en feil for å markere riktig programkall.",
            ));
            egui::ScrollArea::vertical()
                .max_height(160.)
                .show(ui, |ui| {
                    for finding in &findings {
                        if let Some(index) = finding.call {
                            if ui
                                .link(
                                    egui::RichText::new(&finding.message)
                                        .color(crate::theme::error()),
                                )
                                .clicked()
                            {
                                self.current_runtime_mut().reveal_task_call(index);
                                ui.ctx().request_repaint();
                            }
                        } else {
                            ui.colored_label(crate::theme::error(), &finding.message);
                        }
                    }
                });
            if ui
                .button(crate::i18n::tr("Kopier task-diagnostikk"))
                .clicked()
            {
                ui.ctx().copy_text(
                    findings
                        .iter()
                        .map(|finding| finding.message.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
        });
    }
    pub(super) fn task_view_action(&mut self, action: crate::task::ViewAction) {
        if action != crate::task::ViewAction::None {
            self.task_picker_owner = self.active_device;
        }
        match action {
            crate::task::ViewAction::None => {}
            crate::task::ViewAction::Build => self.build_active_program(),
            crate::task::ViewAction::Open => match self.task_entry() {
                Ok(Some(tab)) => self.open(tab),
                Err(error) => self.project_message = error,
                Ok(None) => {
                    self.task_picker_open = true;
                    self.task_picker_bind = false;
                    self.task_program_filter.clear();
                }
            },
            crate::task::ViewAction::Add | crate::task::ViewAction::Change => {
                self.task_picker_edit = if action == crate::task::ViewAction::Change {
                    Some(self.current_runtime().task_call)
                } else {
                    None
                };
                self.task_picker_open = true;
                self.task_picker_bind = true;
                self.task_program_filter.clear();
            }
        }
    }

    pub(super) fn task_program_dialog(&mut self, ctx: &egui::Context) {
        if !self.task_picker_open {
            return;
        }
        if self.task_picker_owner != self.active_device {
            self.task_picker_open = false;
            self.project_message =
                "Device selection changed. Open the program picker again.".into();
            return;
        }
        let owner = self.active_device;
        let mut candidates = Vec::new();
        if !self.source.trim().is_empty() {
            candidates.push((
                Tab::Main,
                crate::task::program_name(&self.source).unwrap_or_else(|| "Main".into()),
                "ST",
                "Felles Main-buffer",
            ));
        }
        for (index, object) in self.objects.iter().enumerate() {
            if object.owner == owner
                && object.kind == objects::Kind::Program
                && matches!(
                    object.language,
                    objects::Language::St | objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
                )
            {
                candidates.push((
                    Tab::Object(index),
                    object.name.clone(),
                    object.language.id(),
                    "Valgt enhet",
                ));
            }
        }
        let mut open = self.task_picker_open;
        let mut selected = None;
        egui::Window::new(crate::i18n::tr(if self.task_picker_bind {
            "Velg programkall"
        } else {
            "Åpne POU"
        }))
        .id(egui::Id::unique("task-program-browser"))
        .open(&mut open)
        .default_width(560.)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                crate::icons::icon(ui, crate::icons::Icon::Program);
                ui.label(crate::i18n::tr("Programmer i valgt enhet"));
            });
            ui.add(
                crate::theme::field(&mut self.task_program_filter)
                    .hint_text(crate::theme::hint(crate::i18n::tr("Søk etter program"))),
            );
            ui.separator();
            let filter = self.task_program_filter.trim().to_lowercase();
            egui::ScrollArea::vertical()
                .max_height(300.)
                .show(ui, |ui| {
                    egui::Grid::new("task-program-list")
                        .striped(true)
                        .min_col_width(130.)
                        .show(ui, |ui| {
                            for title in [crate::i18n::tr("Navn"), crate::i18n::tr("Type"), crate::i18n::tr("Språk"), crate::i18n::tr("Opprinnelse")] {
                                crate::theme::column(ui, crate::i18n::tr(title));
                            }
                            ui.end_row();
                            for (tab, name, language, origin) in &candidates {
                                if !name.to_lowercase().contains(&filter) {
                                    continue;
                                }
                                ui.horizontal(|ui| {
                                    crate::icons::icon(ui, crate::icons::Icon::Program);
                                    if ui.selectable_label(false, name).clicked() {
                                        selected = Some(*tab);
                                    }
                                });
                                ui.label("PROGRAM");
                                ui.label(language.to_uppercase());
                                ui.label(crate::i18n::tr(origin));
                                ui.end_row();
                            }
                        });
                });
            if candidates.is_empty() {
                ui.weak(crate::i18n::tr("Ingen programmer i valgt enhet."));
            }
            ui.separator();
            ui.weak(crate::i18n::tr(if self.task_picker_bind {
                "Valget lagrer programkallet i tasken. Bygg og opplasting utføres separat."
            } else {
                "Valget åpner editoren. Det oppretter ikke et programkall og endrer ikke PLS-en."
            }));
        });
        self.task_picker_open = open;
        if let Some(tab) = selected {
            self.task_picker_open = false;
            if self.task_picker_bind {
                let program = match tab {
                    Tab::Main => "@main".to_owned(),
                    Tab::Object(index) => self.objects[index].name.clone(),
                    _ => unreachable!(),
                };
                // The call goes to the selected task; edited calls stay in theirs.
                let runtime = self.current_runtime();
                let (task, local) = match self.task_picker_edit {
                    Some(global) => match runtime.task.locate(global) {
                        Some((task, local)) => (task, Some(local)),
                        None => (runtime.task_selected, Some(usize::MAX)),
                    },
                    None => (runtime.task_selected.min(runtime.task.task_count() - 1), None),
                };
                let mut calls = runtime.task.calls_of(task);
                let index = if let Some(index) = local {
                    let Some(call) = calls.get_mut(index) else {
                        self.project_message =
                            "Task call list changed. Open Change Call again.".into();
                        return;
                    };
                    call.program = program;
                    index
                } else {
                    if calls.len() >= 32 {
                        self.project_message = "A task supports at most 32 calls.".into();
                        return;
                    }
                    let instance = self.current_runtime().task.suggested_instance(&program);
                    calls.push(task::Call { program, instance });
                    calls.len() - 1
                };
                let runtime = self.current_runtime_mut();
                runtime.task.set_calls_of(task, calls);
                runtime.task_selected = task;
                runtime.task_call = runtime.task.call_offset(task) + index;
            } else {
                self.open(tab);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn f4_navigation_requires_visible_task_diagnostics_tab() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.objects[0].source = "VAR_GLOBAL\n Motor :\nEND_VAR".into();
        studio.active = Tab::Object(1);
        let ctx = egui::Context::default();
        let input = || egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::F4,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        };
        studio.message_tab = 3;
        let _ = procerion_ui::preview::run(&ctx, input(), |ctx| studio.task_diagnostic_shortcuts(ctx));
        assert_eq!(studio.active, Tab::Object(1));
        studio.message_tab = 4;
        studio.show_messages = false;
        let _ = procerion_ui::preview::run(&ctx, input(), |ctx| studio.task_diagnostic_shortcuts(ctx));
        assert_eq!(studio.active, Tab::Object(1));
        studio.show_messages = true;
        let _ = procerion_ui::preview::run(&ctx, input(), |ctx| studio.task_diagnostic_shortcuts(ctx));
        assert_eq!(studio.active, Tab::Object(0));
    }

    #[test]
    fn task_navigation_cycles_st_and_fbd_findings_and_resets_when_fixed() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.objects[0].source = "VAR_GLOBAL\n Motor :\nEND_VAR".into();
        studio.objects[2].fbd.document.networks[0]
            .graph
            .wires
            .clear();
        assert_eq!(studio.task_jump_targets().len(), 3);
        studio.navigate_task_finding(false);
        assert_eq!(studio.active, Tab::Object(0));
        studio.navigate_task_finding(false);
        assert_eq!(studio.active, Tab::Object(2));
        studio.navigate_task_finding(true);
        assert_eq!(studio.active, Tab::Object(0));
        studio.navigate_task_finding(true);
        assert_eq!(studio.task_navigation.index, Some(2));
        assert_eq!(studio.active, Tab::Object(2));
        studio.objects[0].source = "VAR_GLOBAL Motor:BOOL; END_VAR".into();
        studio.navigate_task_finding(false);
        assert_eq!(studio.task_navigation.index, Some(0));
        studio.objects[2].fbd.document.networks[0].graph = fbd::Graph::default();
        studio.navigate_task_finding(false);
        assert!(studio.task_navigation.index.is_none());
    }
    #[test]
    fn task_navigation_excludes_stale_semantic_findings() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.task_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":1, "diagnostics":[{
                "source":"Producer", "object":1, "line":1, "column":1,
                "message":"test warning", "code_line":"PROGRAM Producer",
                "severity":"warning", "suggestion":""
            }]
        }))
        .unwrap()));
        assert_eq!(studio.task_jump_targets().len(), 1);
        studio.navigate_task_finding(false);
        assert_eq!(studio.active, Tab::Object(1));
        studio.objects[1].source.push_str("\n// changed");
        assert!(studio.task_jump_targets().is_empty());
    }

    #[test]
    fn bottom_task_panel_preserves_open_editor_and_does_not_start_analysis() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.active = Tab::Object(1);
        studio.objects[0].source = "VAR_GLOBAL\n Motor :\nEND_VAR".into();
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.task_diagnostics_panel(ui));
        });
        assert_eq!(studio.active, Tab::Object(1));
        assert!(!studio.task_semantic.busy);
        assert_eq!(studio.task_st_preflight().len(), 1);
    }

    #[test]
    fn task_automatic_analysis_is_opt_in_and_resets_for_invalid_bindings() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        let ctx = egui::Context::default();
        let at = std::time::Instant::now();
        studio.update_task_auto_check(&ctx, at);
        assert!(studio.task_auto_check.repaint_after(at).is_none());
        assert!(!studio.task_semantic.busy);
        studio.task_auto_check.enabled = true;
        studio.update_task_auto_check(&ctx, at);
        assert_eq!(
            studio.task_auto_check.repaint_after(at),
            Some(std::time::Duration::from_millis(750))
        );
        studio.objects[1].source.push_str("\n// edited");
        let later = at + std::time::Duration::from_millis(500);
        studio.update_task_auto_check(&ctx, later);
        assert_eq!(
            studio.task_auto_check.repaint_after(later),
            Some(std::time::Duration::from_millis(750))
        );
        studio.runtime.task.calls[0].program = "Missing".into();
        studio.update_task_auto_check(&ctx, later);
        assert!(studio.task_auto_check.repaint_after(later).is_none());
        assert!(!studio.task_semantic.busy);
    }
    #[test]
    fn task_automatic_analysis_waits_for_worker_and_restarts_owner_delay() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.task_auto_check.enabled = true;
        studio.task_semantic.busy = true;
        let ctx = egui::Context::default();
        let at = std::time::Instant::now();
        studio.update_task_auto_check(&ctx, at);
        studio.update_task_auto_check(&ctx, at + std::time::Duration::from_secs(1));
        assert!(studio.task_semantic.source.is_empty());
        studio.task_auto_owner = Some(42);
        let later = at + std::time::Duration::from_secs(2);
        studio.update_task_auto_check(&ctx, later);
        assert_eq!(
            studio.task_auto_check.repaint_after(later),
            Some(std::time::Duration::from_millis(750))
        );
        studio.task_auto_check.enabled = false;
        studio.update_task_auto_check(&ctx, later);
        assert!(studio.task_auto_check.repaint_after(later).is_none());
    }

    #[test]
    fn local_st_check_includes_bound_programs_and_owned_dependencies_once() {
        let mut studio = Studio::new();
        let (objects, mut calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.objects[0].source = "VAR_GLOBAL\n Motor :\nEND_VAR".into();
        studio.objects[1].source = "PROGRAM Producer\nVAR\n Speed :\nEND_VAR\nEND_PROGRAM".into();
        let mut other = objects::Object::new(
            Some(42),
            "OtherGlobals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        other.source = "VAR_GLOBAL\n Other :\nEND_VAR".into();
        studio.objects.push(other);
        let mut unused = objects::Object::new(
            None,
            "Unused".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        unused.source = "PROGRAM Unused\nVAR\n Value :\nEND_VAR\nEND_PROGRAM".into();
        studio.objects.push(unused);
        calls.push(task::Call {
            program: "Producer".into(),
            instance: "SecondWriter".into(),
        });
        studio.runtime.task.set_calls(calls);
        let issues = studio.task_st_preflight();
        assert_eq!(issues.len(), 2);
        assert_eq!(issues[0].object, Some(0));
        assert_eq!(issues[1].object, Some(1));
        assert_eq!(studio.task_local_report().len(), 2);
        studio.reveal_task_local_st(issues[0].clone());
        assert_eq!(studio.active, Tab::Object(0));
    }
    #[test]
    fn local_main_diagnostics_navigate_independently_of_semantic_entry() {
        let mut studio = Studio::new();
        studio.source = "PROGRAM Main\nVAR\n Motor :\nEND_VAR\nEND_PROGRAM".into();
        studio.runtime.task.set_calls(vec![task::Call {
            program: "@main".into(),
            instance: "Cycle".into(),
        }]);
        studio.semantic_entry = Some(99);
        let issue = studio.task_st_preflight().into_iter().next().unwrap();
        assert_eq!(issue.line, 3);
        studio.active = Tab::Tasks;
        studio.reveal_task_local_st(issue.clone());
        assert_eq!(studio.active, Tab::Main);
        studio.active = Tab::Tasks;
        studio.source = "PROGRAM Main\nVAR\n Motor : BOOL;\nEND_VAR\nEND_PROGRAM".into();
        studio.reveal_task_local_st(issue);
        assert_eq!(studio.active, Tab::Tasks);
    }

    #[test]
    fn local_report_deduplicates_program_instances_and_tracks_current_sources() {
        let mut studio = Studio::new();
        let (objects, mut calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        calls.push(task::Call {
            program: "Diagram".into(),
            instance: "OtherLogic".into(),
        });
        studio.runtime.task.set_calls(calls);
        assert!(studio.task_local_report().is_empty());
        studio.objects[2].fbd.document.networks[0]
            .graph
            .wires
            .clear();
        let report = studio.task_local_report();
        assert_eq!(report.len(), 2);
        assert!(report
            .iter()
            .all(|line| line.contains("Diagram [network 1, block")));
        studio.objects[2].declarations = "VAR\n Motor :\nEND_VAR".into();
        let report = studio.task_local_report();
        assert_eq!(report.len(), 3);
        assert!(report
            .iter()
            .any(|line| line.starts_with("Diagram:2:") && line.contains("Missing datatype")));
        studio.objects[2].fbd.document.networks[0].enabled = false;
        assert_eq!(studio.task_local_report().len(), 1);
    }

    #[test]
    fn task_check_rejects_changed_source_and_device() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        assert!(studio.task_check_is_current());
        studio.objects[1].source.push_str("\n// changed");
        assert!(!studio.task_check_is_current());
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.task_semantic_owner = Some(42);
        assert!(!studio.task_check_is_current());
    }
    #[test]
    fn task_check_opens_closed_st_pou_but_not_generated_fbd() {
        let mut studio = Studio::new();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.active = Tab::Tasks;
        let issue = build_diagnostics::Diagnostic {
            source: "Producer".into(),
            object: Some(1),
            line: 1,
            column: 9,
            message: "test".into(),
            code_line: "PROGRAM Producer".into(),
        };
        studio.reveal_task_diagnostic(issue.clone());
        assert_eq!(studio.active, Tab::Object(1));
        studio.reveal_task_diagnostic(build_diagnostics::Diagnostic {
            source: "Diagram".into(),
            object: Some(2),
            ..issue
        });
        assert_eq!(studio.active, Tab::Object(1));
        let object = &studio.objects[2];
        let generated = fbd_compile::with_declarations(
            &object.fbd.document,
            &object.name,
            &object.declarations,
        )
        .unwrap();
        let line = generated
            .lines()
            .position(|line| line.contains("N1_B1_Enable : BOOL"))
            .unwrap()
            + 1;
        let mut target = build_diagnostics::locate(&generated, line, 5, "test".into());
        target.object = Some(2);
        target.source = "Diagram".into();
        studio.reveal_task_diagnostic(target);
        assert_eq!(studio.active, Tab::Object(2));
    }
    #[test]
    fn standalone_fbd_build_retains_object_identity() {
        let mut studio = Studio::new();
        let (objects, _) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.active = Tab::Object(2);
        let source = studio.active_build_source().unwrap();
        assert!(source.contains(&build_diagnostics::marker("Diagram", Some(2))));
        let line = source
            .lines()
            .position(|line| line.contains("N1_B1_Enable : BOOL"))
            .unwrap()
            + 1;
        let issue = build_diagnostics::locate(&source, line, 5, "test".into());
        assert_eq!(issue.object, Some(2));
        assert_eq!(issue.source, "Diagram");
    }
    #[test]
    fn task_report_includes_missing_sources_and_duplicate_instances_without_mutation() {
        let mut studio = Studio::new();
        studio.runtime.task.set_calls(vec![
            task::Call {
                program: "MissingA".into(),
                instance: "Cycle".into(),
            },
            task::Call {
                program: "MissingB".into(),
                instance: "cycle".into(),
            },
        ]);
        let before = studio.runtime.task.clone();
        let findings = studio.task_findings();
        assert_eq!(findings.len(), 3);
        assert!(findings
            .iter()
            .any(|finding| finding.call == Some(0) && finding.message.contains("MissingA")));
        assert_eq!(
            findings
                .iter()
                .filter(|finding| finding.call == Some(1))
                .count(),
            2
        );
        studio.current_runtime_mut().reveal_task_call(1);
        assert_eq!(studio.current_runtime().task_call, 1);
        assert_eq!(studio.runtime.task, before);
        assert!(studio.runtime.snapshot.is_none());
    }
}
