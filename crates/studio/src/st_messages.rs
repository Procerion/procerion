//! Local ST hints and mapped ST/LD/FBD compiler findings in Messages.
use crate::ladder::LadderEditor;
use crate::{build_diagnostics, message_filter, message_navigation, objects, theme, Studio, Tab};
use eframe::egui;
use std::sync::Arc;

pub(super) const MAIN_SCOPE: usize = usize::MAX;
#[derive(Clone, Copy)]
enum AnalysisKind {
    Entry,
    Task,
    Device,
    /// The errors of a failed build (Studio 0.999.388).
    Build,
}
impl AnalysisKind {
    fn label(self) -> &'static str {
        match self {
            Self::Entry => crate::i18n::tr("Check ST"),
            Self::Task => crate::i18n::tr("Task diagnostics"),
            Self::Device => crate::i18n::tr("Device analysis"),
            Self::Build => crate::i18n::tr("Bygg"),
        }
    }
}
#[derive(Clone)]
struct AnalysisSnapshot {
    kind: AnalysisKind,
    source: Arc<str>,
}

#[derive(Clone)]
pub(super) struct StMessage {
    owner: Option<u64>,
    issue: build_diagnostics::Diagnostic,
    snapshot: Arc<str>,
    compiler_context: Option<AnalysisSnapshot>,
    suggestion: String,
    warning: bool,
    mapped_location: Option<String>,
    generated_fallback: bool,
}
pub(super) struct GeneratedView {
    message: StMessage,
    reveal: bool,
}
#[derive(Clone)]
struct Report {
    source: Arc<str>,
    issues: Vec<build_diagnostics::Diagnostic>,
}
impl StMessage {
    pub(super) fn tree_issue(&self) -> (Option<usize>, bool, String) { (self.issue.object, self.warning, self.issue.message.clone()) }
    pub(super) fn is_error(&self) -> bool {
        !self.warning
    }
    /// One line for the assistant: kind, source, line and the message.
    pub(super) fn summary(&self) -> String {
        format!(
            "{} · {} line {}:{} · {}",
            if self.warning { "warning" } else { "error" },
            self.issue.source,
            self.issue.line,
            self.issue.column,
            self.issue.message
        )
    }
    pub(super) fn key(&self) -> String {
        format!(
            "ST:{}:{}:{:?}:{}:{}:{}:{}",
            if self.warning { "warning" } else { "error" },
            self.compiler_context
                .as_ref()
                .map_or("local", |context| context.kind.label()),
            self.issue.object,
            self.issue.source,
            self.issue.line,
            self.issue.column,
            self.issue.message
        )
    }
    fn location(&self) -> String {
        format!(
            "{} · {}{}",
            self.mapped_location
                .as_deref()
                .unwrap_or(&self.issue.source),
            crate::i18n::format(
                if self.mapped_location.is_some() {
                    "Generated ST line {} · Column {}"
                } else {
                    "Line {} · Column {}"
                },
                &[&self.issue.line.to_string(), &self.issue.column.to_string()],
            ),
            self.compiler_context
                .as_ref()
                .map_or(String::new(), |context| format!(
                    " · {}",
                    context.kind.label()
                ))
        )
    }
    pub(super) fn matches(&self, filter: &message_filter::Filter, active: Option<usize>) -> bool {
        filter.matches_level(
            &self.issue.message,
            &self.location(),
            if self.warning {
                message_filter::Level::Warnings
            } else {
                message_filter::Level::Errors
            },
            Some(self.issue.object.unwrap_or(MAIN_SCOPE)),
            active,
        )
    }
}
fn diagram_location(
    object: &objects::Object,
    issue: &build_diagnostics::Diagnostic,
) -> Option<String> {
    if crate::fbd_compile::declaration_range(&object.declarations, issue).is_some() {
        return Some(format!("{} · Declarations", object.name));
    }
    if object.language == objects::Language::Ld {
        let index = object
            .ladder
            .diagnostic_network(&object.name, &object.declarations, issue)?;
        return Some(format!(
            "{} · Network {} · {}",
            object.name,
            index + 1,
            object.ladder.rungs[index].name
        ));
    }
    let (network, block) = crate::fbd_compile::diagnostic_target(
        &object.fbd.document,
        &object.name,
        &object.declarations,
        issue,
    )?;
    let (index, network) = object
        .fbd
        .document
        .networks
        .iter()
        .enumerate()
        .find(|(_, n)| n.id == network)?;
    let block = network.graph.blocks.iter().find(|b| b.id == block)?;
    Some(format!(
        "{} · Network {} · {} · {}",
        object.name,
        index + 1,
        network.name,
        block.name
    ))
}
fn diagram_source(object: &objects::Object) -> Option<String> {
    match object.language {
        objects::Language::Fbd => crate::fbd_compile::with_declarations(
            &object.fbd.document,
            &object.name,
            &object.declarations,
        )
        .ok(),
        objects::Language::Ld => object
            .ladder
            .compile(&object.name, &object.declarations)
            .ok(),
        objects::Language::Sfc => object.sfc_source().ok(),
        _ => None,
    }
}
pub(super) fn shortcut(ui: &mut egui::Ui, count: usize, errors: usize) -> bool {
    let text = egui::RichText::new(crate::i18n::format("Messages ({})", &[&count.to_string()]));
    let text = if errors > 0 {
        text.color(crate::theme::error())
    } else if count > 0 {
        text.color(theme::accent())
    } else {
        text
    };
    ui.small_button(text).on_hover_text(crate::i18n::tr("Show ST messages for this document, including current entry, task and device analysis errors and warnings. Run Check ST for full syntax and type checks.")).clicked()
}
impl Studio {
    pub(super) fn open_st_messages(&mut self, ctx: &egui::Context, object: Option<usize>) {
        let messages = self
            .st_messages(ctx)
            .into_iter()
            .filter(|m| m.issue.object == object)
            .collect::<Vec<_>>();
        ctx.data_mut(|data| {
            data.insert_temp(
                message_filter::id(),
                message_filter::Filter {
                    level: message_filter::Level::All,
                    active_only: true,
                    ..Default::default()
                },
            )
        });
        self.show_messages = true;
        self.message_tab = 0;
        if let Some(message) = messages.first() {
            message_navigation::select(ctx, message.key());
        }
        ctx.request_repaint();
    }
    pub(super) fn st_message_counts(
        &self,
        ctx: &egui::Context,
        object: Option<usize>,
    ) -> (usize, usize) {
        let messages = self.st_messages(ctx);
        let messages = messages
            .iter()
            .filter(|message| message.issue.object == object)
            .collect::<Vec<_>>();
        (
            messages.len(),
            messages.iter().filter(|message| message.is_error()).count(),
        )
    }
    fn st_analysis_current(&self, kind: AnalysisKind, source: &str) -> bool {
        match kind {
            AnalysisKind::Entry => {
                self.semantic.result_source == source && self.analysis_source() == source
            }
            AnalysisKind::Task => {
                self.task_semantic_owner == self.active_device
                    && self.task_semantic.result_source == source
                    && self
                        .configured_build_source()
                        .is_ok_and(|current| current == source)
            }
            AnalysisKind::Build => self.build_errors_current() && self.current_runtime().build_input() == source,
            AnalysisKind::Device => {
                self.device_semantic_owner == self.active_device
                    && self.device_semantic.result_source == source
                    && self
                        .device_analysis_source()
                        .is_ok_and(|current| current == source)
            }
        }
    }
    pub(super) fn st_messages(&self, ctx: &egui::Context) -> Vec<StMessage> {
        let sources = std::iter::once((None, "Main", self.main_source(self.active_device))).chain(
            self.objects
                .iter()
                .enumerate()
                .filter(|(_, o)| {
                    o.owner == self.active_device && o.language == objects::Language::St
                })
                .map(|(index, o)| (Some(index), o.name.as_str(), o.source.as_str())),
        );
        let mut messages = Vec::new();
        for (object, name, source) in sources {
            let id = egui::Id::unique((
                "st-message-cache",
                self.active_device,
                object,
                name,
                format!("{:?}", self.dialect),
            ));
            let report = ctx.data_mut(|data| {
                if let Some(report) = data
                    .get_temp::<Report>(id)
                    .filter(|r| r.source.as_ref() == source)
                {
                    return report;
                }
                let mut issues = build_diagnostics::local_structure(source, self.dialect);
                for issue in &mut issues {
                    issue.source = name.into();
                    issue.object = object;
                }
                let report = Report {
                    source: Arc::from(source),
                    issues,
                };
                data.insert_temp(id, report.clone());
                report
            });
            messages.extend(report.issues.into_iter().map(|issue| StMessage {
                owner: self.active_device,
                issue,
                snapshot: report.source.clone(),
                compiler_context: None,
                suggestion: String::new(),
                warning: false,
                mapped_location: None,
                generated_fallback: false,
            }));
        }
        // Reuse completed Check ST results only while the entire analyzed bundle is current.
        // A change in a dependency can invalidate a type error even if its own line is unchanged.
        fn checked(client: &crate::semantic::Client) -> &[crate::semantic::Finding] {
            match &client.result {
                Some(Ok(report)) => &report.diagnostics,
                _ => &[],
            }
        }
        let runtime = self.current_runtime();
        for (kind, result_source, findings) in [
            (AnalysisKind::Device, self.device_semantic.result_source.as_str(), checked(&self.device_semantic)),
            (AnalysisKind::Task, self.task_semantic.result_source.as_str(), checked(&self.task_semantic)),
            (AnalysisKind::Entry, self.semantic.result_source.as_str(), checked(&self.semantic)),
            (AnalysisKind::Build, runtime.build_input(), runtime.build_findings()),
        ] {
            if result_source.is_empty() || !self.st_analysis_current(kind, result_source) {
                continue;
            }
            if !findings.is_empty() {
                let context = AnalysisSnapshot {
                    kind,
                    source: Arc::from(result_source),
                };
                for finding in findings
                    .iter()
                    .filter(|finding| matches!(finding.severity.as_str(), "error" | "warning"))
                {
                    let issue = &finding.location;
                    let (source, mapped_location) = if let Some(index) = issue.object {
                        let Some(object) = self.objects.get(index).filter(|object| {
                            object.owner == self.active_device && object.name == issue.source
                        }) else {
                            continue;
                        };
                        if object.language == objects::Language::St {
                            (object.source.clone(), None)
                        } else {
                            let Some(source) = diagram_source(object) else {
                                continue;
                            };
                            let location = diagram_location(object, issue)
                                .unwrap_or_else(|| format!("{} · Generated source", object.name));
                            (source, Some(location))
                        }
                    } else {
                        if !context
                            .source
                            .contains(&build_diagnostics::marker("Entry program", None))
                        {
                            continue;
                        }
                        (self.main_source(self.active_device).to_owned(), None)
                    };
                    if build_diagnostics::range(&source, issue).is_none() {
                        continue;
                    }
                    if messages.iter().any(|message| {
                        message.warning == (finding.severity == "warning")
                            && message.issue.object == issue.object
                            && message.issue.line == issue.line
                            && message.issue.column == issue.column
                            && message.issue.message == issue.message
                    }) {
                        continue;
                    }
                    let mut issue = issue.clone();
                    if issue.object.is_none() {
                        issue.source = "Main".into();
                    }
                    let generated_fallback = issue
                        .object
                        .and_then(|index| self.objects.get(index))
                        .is_some_and(|object| {
                            object.language != objects::Language::St
                                && diagram_location(object, &issue).is_none()
                        });
                    messages.push(StMessage {
                        owner: self.active_device,
                        issue,
                        snapshot: Arc::from(source),
                        compiler_context: Some(context.clone()),
                        suggestion: finding.suggestion.clone(),
                        warning: finding.severity == "warning",
                        mapped_location,
                        generated_fallback,
                    });
                }
            }
        }
        messages
    }
    pub(super) fn reveal_st_message(&mut self, message: &StMessage) -> bool {
        if message.owner != self.active_device {
            return false;
        }
        if message
            .compiler_context
            .as_ref()
            .is_some_and(|context| !self.st_analysis_current(context.kind, &context.source))
        {
            return false;
        }
        let issue = &message.issue;
        if message.generated_fallback {
            if !self.generated_message_current(message) {
                return false;
            }
            self.generated_diagnostic = Some(GeneratedView {
                message: message.clone(),
                reveal: true,
            });
            self.open(Tab::Object(issue.object.expect("Generated object")));
            return true;
        }
        if message.mapped_location.is_some() {
            let Some(index) = issue.object else {
                return false;
            };
            let Some(object) = self.objects.get_mut(index).filter(|object| {
                object.owner == message.owner
                    && object.name == issue.source
                    && diagram_source(object)
                        .is_some_and(|source| source == message.snapshot.as_ref())
            }) else {
                return false;
            };
            if !object.reveal_fbd_diagnostic(issue) {
                return false;
            }
            self.open(Tab::Object(index));
            return true;
        }
        if let Some(index) = issue.object {
            let Some(object) = self.objects.get_mut(index).filter(|o| {
                o.owner == message.owner
                    && o.name == issue.source
                    && o.language == objects::Language::St
                    && o.source == message.snapshot.as_ref()
            }) else {
                return false;
            };
            let Some(range) = build_diagnostics::range(&object.source, issue) else {
                return false;
            };
            object.editor.reveal(range);
            self.open(Tab::Object(index));
        } else {
            if self.main_source(message.owner) != message.snapshot.as_ref() {
                return false;
            }
            self.select_device(message.owner);
            let Some(range) = build_diagnostics::range(&self.source, issue) else {
                return false;
            };
            self.editor.reveal(range);
            self.open(Tab::Main);
        }
        true
    }
    fn generated_message_current(&self, message: &StMessage) -> bool {
        message.owner == self.active_device
            && message
                .compiler_context
                .as_ref()
                .is_some_and(|context| self.st_analysis_current(context.kind, &context.source))
            && message
                .issue
                .object
                .and_then(|index| self.objects.get(index))
                .is_some_and(|object| {
                    object.owner == message.owner
                        && object.name == message.issue.source
                        && diagram_source(object)
                            .is_some_and(|source| source == message.snapshot.as_ref())
                })
    }
    pub(super) fn generated_diagnostic_ui(&mut self, ctx: &egui::Context) {
        let Some(mut view) = self.generated_diagnostic.take() else {
            return;
        };
        let current = self.generated_message_current(&view.message);
        let mut open = true;
        let mut close = false;
        egui::Window::new(crate::i18n::format("Generated ST · {}", &[&view.message.issue.source.to_string()]))
            .id(egui::Id::unique("generated-diagnostic-view")).open(&mut open).default_width(800.).resizable(true)
            .show(ctx, |ui| {
                ui.colored_label(if view.message.warning { theme::accent() } else { crate::theme::error() }, &view.message.issue.message);
                crate::theme::note(ui, view.message.location());
                if !view.message.suggestion.is_empty() { ui.label(&view.message.suggestion); }
                if current { ui.weak(crate::i18n::tr("Read-only generated source. This finding has no unique diagram target.")); }
                else { ui.colored_label(theme::accent(), crate::i18n::tr("Historical snapshot: source or analysis changed. Open a current message to review the updated program.")); }
                ui.separator();
                egui::ScrollArea::both().id_salt("generated-diagnostic-lines").max_height((ctx.content_rect().height()*0.55).max(100.)).show(ui, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    for (index,line) in view.message.snapshot.lines().enumerate() {
                        let target = index+1 == view.message.issue.line;
                        let response = egui::Frame::new().fill(if target { theme::header() } else { egui::Color32::TRANSPARENT }).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(format!("{:>5}",index+1)).monospace().color(if target { theme::accent() } else { theme::muted() }));
                                ui.monospace(line);
                            });
                        }).response;
                        if target && view.reveal { ui.scroll_to_rect(response.rect,Some(egui::Align::Center)); }
                    }
                });
                view.reveal = false;
                if ui.button(crate::i18n::tr("Close")).clicked() { close = true; }
            });
        if open && !close {
            self.generated_diagnostic = Some(view);
        }
    }
    pub(super) fn st_message_rows(
        &mut self,
        ui: &mut egui::Ui,
        messages: &[StMessage],
        offset: usize,
    ) {
        let mut clicked = None;
        for (row, message) in messages.iter().enumerate() {
            let key = message.key();
            let help = if let Some(context) = &message.compiler_context {
                format!(
                    "{} · {}\n{}\nClick to open the source.",
                    context.kind.label(),
                    message.issue.message,
                    message.suggestion
                )
            } else {
                crate::i18n::tr("Click to open the ST source. Local structural checks; use Check ST for compiler syntax and type checks.").into()
            };
            let response = theme::table_row(
                ui,
                &[
                    if message.warning { crate::i18n::tr("Warning") } else { crate::i18n::tr("Error") },
                    &message.issue.message,
                    &message.location(),
                ],
                &[1., 7., 2.],
                offset + row,
                message_navigation::selected(ui.ctx(), &key),
                false,
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(help);
            if message_navigation::scroll_to(ui.ctx(), &key) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
            }
            if response.clicked() {
                clicked = Some(message.clone());
            }
        }
        if let Some(message) = clicked {
            if self.reveal_st_message(&message) {
                message_navigation::select(ui.ctx(), message.key());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_gvl_refreshes_and_stale_links_do_not_navigate() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main\nEND_PROGRAM".into();
        let mut object = objects::Object::new(
            None,
            "GVL".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        object.source = "VAR_GLOBAL\n Enable : BOOL := FALSE;\n Motor : \nEND_VAR".into();
        studio.objects.push(object);
        let messages = studio.st_messages(&ctx);
        assert!(!messages.is_empty());
        assert!(messages.iter().all(|m| m.issue.source == "GVL"));
        assert!(studio.reveal_st_message(&messages[0]));
        assert!(matches!(studio.active, Tab::Object(0)));
        studio.objects[0].source = "VAR_GLOBAL\n Motor : BOOL;\nEND_VAR".into();
        studio.active = Tab::Main;
        assert!(!studio.reveal_st_message(&messages[0]));
        assert!(matches!(studio.active, Tab::Main));
        assert!(studio.st_messages(&ctx).is_empty());
    }
    #[test]
    fn main_errors_support_active_filter_and_navigation() {
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main\nVAR\n Motor :\nEND_VAR\nEND_PROGRAM".into();
        let messages = studio.st_messages(&ctx);
        assert!(!messages.is_empty());
        let filter = message_filter::Filter {
            active_only: true,
            ..Default::default()
        };
        assert!(messages[0].matches(&filter, Some(MAIN_SCOPE)));
        assert!(!messages[0].matches(&filter, Some(0)));
        assert!(studio.reveal_st_message(&messages[0]));
        assert!(matches!(studio.active, Tab::Main));
    }
    #[test]
    fn shared_panel_renders_clickable_st_source_in_small_window() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main\nVAR\n Motor :\nEND_VAR\nEND_PROGRAM".into();
        studio.message_tab = 0;
        studio.active = Tab::Libraries;
        let source = studio.source.clone();
        let location = studio.st_messages(&ctx)[0].location();
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 500.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.messages(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        let target = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, &location))
            .expect("ST source row visible");
        for pressed in [true, false] {
            let _ = render(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(matches!(studio.active, Tab::Main));
        assert_eq!(studio.source, source);
    }
    #[test]
    fn editor_shortcut_reopens_filtered_messages_without_moving_or_editing_document() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        for object in [None, Some(0)] {
            let ctx = egui::Context::default();
            let mut studio = Studio::new();
            studio.select_device(None);
            studio.objects.clear();
            studio.source = "PROGRAM Main\nVAR\n Motor :\nEND_VAR\nEND_PROGRAM".into();
            let mut gvl = objects::Object::new(
                None,
                "GVL".into(),
                objects::Kind::Gvl,
                objects::Language::St,
                "BOOL",
            );
            gvl.source = "VAR_GLOBAL\nMotor :\nEND_VAR".into();
            studio.objects.push(gvl);
            studio.active = object.map_or(Tab::Main, Tab::Object);
            studio.show_messages = false;
            studio.message_tab = 2;
            ctx.data_mut(|data| {
                data.insert_temp(
                    message_filter::id(),
                    message_filter::Filter {
                        query: "unrelated old search".into(),
                        level: message_filter::Level::Info,
                        active_only: false,
                    },
                )
            });
            let main_before = studio.source.clone();
            let gvl_before = studio.objects[0].source.clone();
            let caret = studio.editor.caret();
            let object_caret = studio.objects[0].editor.caret();
            let count = studio.st_message_counts(&ctx, object).0;
            assert!(count > 0);
            let render = |studio: &mut Studio, events| {
                procerion_ui::preview::run(&ctx, 
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1200., 600.),
                        )),
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
                    },
                )
            };
            let _ = render(&mut studio, vec![]);
            let output = render(&mut studio, vec![]);
            let target = output
                .shapes
                .iter()
                .find_map(|s| position(&s.shape, &format!("Messages ({count})")))
                .expect("shortcut in ST document header");
            for pressed in [true, false] {
                let _ = render(
                    &mut studio,
                    vec![
                        egui::Event::PointerMoved(target),
                        egui::Event::PointerButton {
                            pos: target,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                );
            }
            assert!(studio.show_messages);
            assert_eq!(studio.message_tab, 0);
            assert_eq!(studio.active, object.map_or(Tab::Main, Tab::Object));
            assert_eq!(studio.source, main_before);
            assert_eq!(studio.objects[0].source, gvl_before);
            assert_eq!(studio.editor.caret(), caret);
            assert_eq!(studio.objects[0].editor.caret(), object_caret);
            let filter = ctx
                .data_mut(|data| data.get_temp::<message_filter::Filter>(message_filter::id()))
                .unwrap();
            assert!(filter.query.is_empty());
            assert!(filter.active_only);
            assert!(filter.level == message_filter::Level::All);
            let messages = studio.st_messages(&ctx);
            let visible = messages
                .iter()
                .filter(|m| m.matches(&filter, Some(object.unwrap_or(MAIN_SCOPE))))
                .collect::<Vec<_>>();
            assert_eq!(visible.len(), count);
            assert!(visible.iter().all(|m| m.issue.object == object));
            assert!(message_navigation::selected(&ctx, &visible[0].key()));
            match object {
                None => studio.source = "PROGRAM Main\nEND_PROGRAM".into(),
                Some(index) => {
                    studio.objects[index].source = "VAR_GLOBAL\nMotor : BOOL;\nEND_VAR".into()
                }
            }
            assert_eq!(studio.st_message_counts(&ctx, object).0, 0);
        }
    }
    fn compiler_fixture() -> Studio {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.semantic_entry = None;
        studio.source =
            "PROGRAM Main\nVAR\nLamp : BOOL;\nEND_VAR\nLamp := Missing;\nEND_PROGRAM".into();
        let mut gvl = objects::Object::new(
            None,
            "Globals".into(),
            objects::Kind::Gvl,
            objects::Language::St,
            "BOOL",
        );
        gvl.source = "VAR_GLOBAL\nEnable : BOOL;\nEND_VAR".into();
        studio.objects.push(gvl);
        studio.semantic.result_source = studio.analysis_source();
        studio.semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"fixture compiler", "total":2, "diagnostics":[
                {"source":"Entry program", "object":null, "line":5,"column":9,
                 "message":"Unknown variable 'Missing'", "code_line":"Lamp := Missing;",
                 "severity":"error", "suggestion":"Declare Missing before using it."},
                {"source":"Entry program", "object":null, "line":3,"column":1,
                 "message":"Unused variable", "code_line":"Lamp : BOOL;",
                 "severity":"info", "suggestion":""}
            ]
        }))
        .unwrap()));
        studio
    }
    #[test]
    fn compiler_errors_navigate_and_dependency_edits_invalidate_entire_report() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0]
            .location()
            .contains("Main · Line 5 · Column 9 · Check ST"));
        assert!(messages[0].suggestion.contains("Declare Missing"));
        studio.active = Tab::Libraries;
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Main);
        // The failing line is untouched, but its dependency changed.
        studio.objects[0].source = "VAR_GLOBAL\nMissing : BOOL;\nEND_VAR".into();
        studio.active = Tab::Libraries;
        assert!(!studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Libraries);
        assert!(studio.st_messages(&ctx).is_empty());
    }
    #[test]
    fn compiler_object_errors_are_scoped_and_invalid_locations_are_excluded() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        let report = studio.semantic.result.as_mut().unwrap().as_mut().unwrap();
        let finding = &mut report.diagnostics[0];
        finding.location.object = Some(0);
        finding.location.source = "Globals".into();
        finding.location.line = 2;
        finding.location.column = 1;
        finding.location.code_line = "Enable : BOOL;".into();
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        let filter = message_filter::Filter {
            active_only: true,
            ..Default::default()
        };
        assert!(messages[0].matches(&filter, Some(0)));
        assert!(!messages[0].matches(&filter, Some(MAIN_SCOPE)));
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Object(0));
        studio
            .semantic
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .diagnostics[0]
            .location
            .code_line = "Different code".into();
        assert!(studio.st_messages(&ctx).is_empty());
    }
    #[test]
    fn warning_filter_scope_counts_and_stale_dependency_guard() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        let report = studio.semantic.result.as_mut().unwrap().as_mut().unwrap();
        report.diagnostics[1].severity = "warning".into();
        let messages = studio.st_messages(&ctx);
        assert_eq!(studio.st_message_counts(&ctx, None), (2, 1));
        let warning = messages.iter().find(|m| !m.is_error()).unwrap();
        let mut filter = message_filter::Filter {
            level: message_filter::Level::Warnings,
            active_only: true,
            query: "unused Main".into(),
        };
        assert!(warning.matches(&filter, Some(MAIN_SCOPE)));
        assert!(!warning.matches(&filter, Some(0)));
        assert!(!messages[0].matches(&filter, Some(MAIN_SCOPE)));
        filter.level = message_filter::Level::Errors;
        assert!(!warning.matches(&filter, Some(MAIN_SCOPE)));
        filter.level = message_filter::Level::Info;
        assert!(!warning.matches(&filter, Some(MAIN_SCOPE)));
        studio.open_st_messages(&ctx, None);
        let filter = ctx
            .data_mut(|d| d.get_temp::<message_filter::Filter>(message_filter::id()))
            .unwrap();
        assert!(warning.matches(&filter, Some(MAIN_SCOPE)));
        studio.objects[0].source.push_str("\n// dependency changed");
        assert!(studio.st_messages(&ctx).is_empty());
        assert!(!studio.reveal_st_message(warning));
    }
    #[test]
    fn warning_row_is_visible_and_navigable_in_shared_panel() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        let report = studio.semantic.result.as_mut().unwrap().as_mut().unwrap();
        report.diagnostics.remove(0);
        report.diagnostics[0].severity = "warning".into();
        studio.message_tab = 0;
        studio.active = Tab::Libraries;
        let before = studio.source.clone();
        let messages = studio.st_messages(&ctx);
        assert_eq!(studio.st_message_counts(&ctx, None), (1, 0));
        let key = messages[0].key();
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 500.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| studio.messages(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Warnings (1)").is_some()));
        assert!(!output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Errors (1)").is_some()));
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Warning").is_some()));
        let target = crate::icons::tool_position(&ctx, "Next issue").unwrap();
        for pressed in [true, false] {
            let _ = render(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(studio.active, Tab::Main);
        assert_eq!(studio.source, before);
        assert!(message_navigation::selected(&ctx, &key));
        let _ = render(&mut studio, vec![]);
        assert!(message_navigation::selected(&ctx, &key));
    }
    #[test]
    fn task_findings_expire_when_task_configuration_changes() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        studio.active = Tab::Main;
        studio.runtime.task.set_calls(vec![crate::task::Call {
            program: "@main".into(),
            instance: "MainInstance".into(),
        }]);
        studio.task_semantic.result = studio.semantic.result.take();
        studio.semantic.result_source.clear();
        studio.task_semantic_owner = None;
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0].location().ends_with("Task diagnostics"));
        studio.active = Tab::Libraries;
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Main);
        studio.runtime.task.interval_ms = 200;
        assert!(studio.st_messages(&ctx).is_empty());
        assert!(!studio.reveal_st_message(&messages[0]));
    }
    #[test]
    fn device_findings_open_unbound_pou_and_reject_foreign_owner_or_changed_bundle() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        let mut extra = objects::Object::new(
            None,
            "Auxiliary".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        extra.source = "PROGRAM Auxiliary\nMissing := TRUE;\nEND_PROGRAM".into();
        studio.objects.push(extra);
        studio.device_semantic.result = studio.semantic.result.take();
        studio.semantic.result_source.clear();
        let finding = &mut studio
            .device_semantic
            .result
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .diagnostics[0];
        finding.location.source = "Auxiliary".into();
        finding.location.object = Some(1);
        finding.location.line = 2;
        finding.location.column = 1;
        finding.location.code_line = "Missing := TRUE;".into();
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic_owner = Some(99);
        assert!(studio.st_messages(&ctx).is_empty());
        studio.device_semantic_owner = None;
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0]
            .location()
            .contains("Auxiliary · Line 2 · Column 1 · Device analysis"));
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Object(1));
        studio.objects[0].source.push_str("\n// changed dependency");
        assert!(!studio.reveal_st_message(&messages[0]));
        assert!(studio.st_messages(&ctx).is_empty());
    }
    #[test]
    fn identical_findings_from_all_three_analyses_use_one_device_row() {
        let ctx = egui::Context::default();
        let mut studio = compiler_fixture();
        studio.active = Tab::Main;
        // Reports are independent; duplicate messages must not inflate the counters.
        let report = || {
            serde_json::from_value::<crate::semantic::Report>(serde_json::json!({
                "engine":"fixture", "total":1, "diagnostics":[
                    {"source":"Entry program", "object":null,"line":5,"column":9,
                    "message":"Unknown variable 'Missing'","code_line":"Lamp := Missing;",
                    "severity":"error","suggestion":"Declare Missing."}
                ]
            }))
            .unwrap()
        };
        studio.task_semantic.result = Some(Ok(report()));
        studio.task_semantic_owner = None;
        studio.task_semantic.result_source = studio.configured_build_source().unwrap();
        studio.device_semantic.result = Some(Ok(report()));
        studio.device_semantic_owner = None;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0].location().ends_with("Device analysis"));
        assert_eq!(studio.st_message_counts(&ctx, None), (1, 1));
    }
    fn generated_fixture(language: objects::Language, execute: bool) -> (Studio, String) {
        let mut studio = Studio::new();
        studio.select_device(None);
        studio.objects.clear();
        studio.source = "PROGRAM Main\nEND_PROGRAM".into();
        let mut object = objects::Object::new(
            None,
            "Diagram".into(),
            objects::Kind::Program,
            language,
            "BOOL",
        );
        if language == objects::Language::Fbd {
            object.fbd.document.networks[0].graph = crate::fbd::Graph::default();
            if execute {
                object.fbd.document.networks[0].graph.blocks[1].kind =
                    crate::fbd::BlockKind::Execute;
                object.fbd.document.networks[0].graph.blocks[1].execute_code =
                    "Count := Count + 1;".into();
                object.declarations = "VAR Count : INT; END_VAR".into();
            }
        } else {
            object.declarations = "VAR Enable, Lamp : BOOL; END_VAR".into();
        }
        let source = diagram_source(&object).expect("valid generated program");
        studio.objects.push(object);
        studio.semantic_entry = Some(0);
        studio.active = Tab::Object(0);
        (studio, source)
    }
    fn set_generated_finding(studio: &mut Studio, source: &str, line: usize) {
        let mut issue =
            build_diagnostics::locate(source, line, 1, "Generated compiler error".into());
        issue.source = "Diagram".into();
        issue.object = Some(0);
        let mut finding = serde_json::to_value(issue).unwrap();
        finding["severity"] = "error".into();
        finding["suggestion"] = "Review diagram binding.".into();
        studio.semantic.result = Some(Ok(serde_json::from_value(
            serde_json::json!({"engine":"fixture","total":1,"diagnostics":[finding]}),
        )
        .unwrap()));
        studio.semantic.result_source = studio.analysis_source();
    }
    #[test]
    fn fbd_compiler_message_reveals_exact_block_and_rejects_changed_diagram() {
        let ctx = egui::Context::default();
        let (mut studio, source) = generated_fixture(objects::Language::Fbd, false);
        let line = source
            .lines()
            .position(|line| line.contains("N1_B2_") && line.contains("NOT N1_B1_"))
            .unwrap()
            + 1;
        set_generated_finding(&mut studio, &source, line);
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0].location().contains("Diagram · Network 1"));
        studio.active = Tab::Libraries;
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.objects[0].fbd.selected_block(), Some((1, 2)));
        studio.objects[0].fbd.document.networks[0].enabled = false;
        assert!(studio.st_messages(&ctx).is_empty());
        assert!(!studio.reveal_st_message(&messages[0]));
    }
    #[test]
    fn execute_compiler_message_maps_embedded_code_to_its_block() {
        let ctx = egui::Context::default();
        let (mut studio, source) = generated_fixture(objects::Language::Fbd, true);
        let line = source
            .lines()
            .position(|line| line.contains("Count := Count + 1;"))
            .unwrap()
            + 1;
        set_generated_finding(&mut studio, &source, line);
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.objects[0].fbd.selected_block(), Some((1, 2)));
        studio.objects[0].fbd.document.networks[0].graph.blocks[1].execute_code =
            "Count := 0;".into();
        assert!(!studio.reveal_st_message(&messages[0]));
    }
    #[test]
    fn ladder_compiler_message_reveals_network_without_changing_document() {
        let ctx = egui::Context::default();
        let (mut studio, source) = generated_fixture(objects::Language::Ld, false);
        let line = source
            .lines()
            .position(|line| line.starts_with("Lamp :="))
            .unwrap()
            + 1;
        set_generated_finding(&mut studio, &source, line);
        let messages = studio.st_messages(&ctx);
        assert_eq!(messages.len(), 1);
        assert!(messages[0].location().contains("Diagram · Network 1"));
        let before = studio.objects[0].ladder.clone();
        studio.active = Tab::Libraries;
        assert!(studio.reveal_st_message(&messages[0]));
        assert_eq!(studio.active, Tab::Object(0));
        assert_eq!(studio.objects[0].ladder_reveal, Some(0));
        assert_eq!(studio.objects[0].ladder, before);
    }
    #[test]
    fn unmapped_generated_findings_open_read_only_source_for_both_languages() {
        let ctx = egui::Context::default();
        for language in [objects::Language::Fbd, objects::Language::Ld] {
            let (mut studio, source) = generated_fixture(language, false);
            let line = source
                .lines()
                .position(|line| line == "END_PROGRAM")
                .unwrap()
                + 1;
            set_generated_finding(&mut studio, &source, line);
            let messages = studio.st_messages(&ctx);
            assert_eq!(messages.len(), 1);
            assert!(messages[0].generated_fallback);
            assert!(messages[0]
                .location()
                .contains("Generated source · Generated ST line"));
            let original = diagram_source(&studio.objects[0]).unwrap();
            assert!(studio.reveal_st_message(&messages[0]));
            let view = studio
                .generated_diagnostic
                .as_ref()
                .expect("generated source view");
            assert_eq!(view.message.snapshot.as_ref(), source);
            assert_eq!(view.message.issue.line, line);
            assert!(view.reveal);
            assert_eq!(diagram_source(&studio.objects[0]).unwrap(), original);
        }
    }
    #[test]
    fn generated_view_marks_changed_source_historical_and_can_be_closed() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => {
                    Some(t.pos + t.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(v) => v.iter().find_map(|s| position(s, text)),
                _ => None,
            }
        }
        let ctx = egui::Context::default();
        let (mut studio, source) = generated_fixture(objects::Language::Fbd, false);
        let line = source.lines().count();
        set_generated_finding(&mut studio, &source, line);
        let message = studio.st_messages(&ctx).remove(0);
        assert!(studio.reveal_st_message(&message));
        studio.objects[0].fbd.document.networks[0].graph.blocks[0].name = "ChangedInput".into();
        assert!(!studio.reveal_st_message(&message));
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 850.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |_| {});
                    studio.generated_diagnostic_ui(ctx);
                },
            )
        };
        // The window grows to its contents over some frames.
        for _ in 0..5 {
            let _ = render(&mut studio, vec![]);
        }
        let output = render(&mut studio, vec![]);
        assert!(output
            .shapes
            .iter()
            .any(|s| position(&s.shape, "Generated ST · Diagram").is_some()));
        assert!(output.shapes.iter().any(|s|position(&s.shape,"Historical snapshot: source or analysis changed. Open a current message to review the updated program.").is_some()));
        assert_eq!(
            studio
                .generated_diagnostic
                .as_ref()
                .unwrap()
                .message
                .snapshot
                .as_ref(),
            source
        );
        let target = output
            .shapes
            .iter()
            .find_map(|s| position(&s.shape, "Close"))
            .expect("close generated source");
        for pressed in [true, false] {
            let _ = render(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(target),
                    egui::Event::PointerButton {
                        pos: target,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        assert!(studio.generated_diagnostic.is_none());
    }
}
