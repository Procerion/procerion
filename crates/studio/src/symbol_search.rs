//! Search only fresh analyzed symbols with verified project source locations.
use crate::ladder::LadderEditor;
use super::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Origin {
    Device,
    Task,
    Program,
}
#[derive(Default)]
pub(super) struct Search {
    pub open: bool,
    query: String,
    category: usize,
    selected: usize,
    focus: bool,
}
impl Search {
    pub fn begin(&mut self) {
        self.open = true;
        self.focus = true;
        self.selected = 0;
    }
}
fn matching(symbol: &semantic::Symbol, query: &str, category: usize) -> bool {
    let kind = match category {
        1 => symbol.kind == "variable",
        2 => matches!(symbol.kind.as_str(), "function" | "functionBlock"),
        3 => symbol.kind == "type",
        4 => symbol.kind == "program",
        _ => true,
    };
    let text = format!(
        "{} {} {} {}",
        symbol.name, symbol.datatype, symbol.scope, symbol.location.source
    )
    .to_lowercase();
    kind && query
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
}
impl Studio {
    fn analyzed_symbol_choices(&self) -> Option<(Origin, Vec<semantic::Symbol>)> {
        let task = self.current_runtime().task.has_calls()
            && self.task_semantic_owner == self.active_device
            && self
                .configured_build_source()
                .is_ok_and(|source| source == self.task_semantic.result_source);
        let clean = |report: &semantic::Report| {
            !report
                .diagnostics
                .iter()
                .any(|finding| finding.severity == "error")
        };
        let task_report = if task {
            self.task_semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .filter(|report| clean(report))
        } else {
            None
        };
        let device_report = if self.device_analysis_current() {
            self.device_semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .filter(|report| clean(report))
        } else {
            None
        };
        let editor_current = self.semantic.result_source == self.analysis_source();
        let report = device_report.or(task_report).or(if editor_current {
            self.semantic
                .result
                .as_ref()
                .and_then(|result| result.as_ref().ok())
                .filter(|report| clean(report))
        } else {
            None
        })?;
        let origin = if device_report.is_some() {
            Origin::Device
        } else if task_report.is_some() {
            Origin::Task
        } else {
            Origin::Program
        };
        let mut symbols: Vec<_> = report
            .symbols
            .iter()
            .filter(|symbol| {
                if symbol.external {
                    return false;
                }
                let issue = symbol.member_location.as_ref().unwrap_or(&symbol.location);
                if let Some(index) = issue.object {
                    let Some(object) = self.objects.get(index).filter(|object| {
                        object.owner == self.active_device && object.name == issue.source
                    }) else {
                        return false;
                    };
                    match object.language {
                        objects::Language::Ld => object
                            .ladder
                            .compile(&object.name, &object.declarations)
                            .is_ok_and(|source| {
                                build_diagnostics::range(&source, issue).is_some()
                                    && (symbol.kind == "program"
                                        || fbd_compile::declaration_range(
                                            &object.declarations,
                                            issue,
                                        )
                                        .is_some()
                                        || object
                                            .ladder
                                            .diagnostic_network(
                                                &object.name,
                                                &object.declarations,
                                                issue,
                                            )
                                            .is_some())
                            }),
                        objects::Language::St => {
                            build_diagnostics::range(&object.source, issue).is_some()
                        }
                        objects::Language::Fbd => fbd_compile::with_declarations(
                            &object.fbd.document,
                            &object.name,
                            &object.declarations,
                        )
                        .is_ok_and(|source| {
                            build_diagnostics::range(&source, issue).is_some()
                                && (symbol.kind == "program"
                                    || fbd_compile::declaration_range(&object.declarations, issue)
                                        .is_some()
                                    || fbd_compile::diagnostic_target(
                                        &object.fbd.document,
                                        &object.name,
                                        &object.declarations,
                                        issue,
                                    )
                                    .is_some())
                        }),
                        _ => false,
                    }
                } else {
                    let included = if origin == Origin::Device {
                        self.device_includes_main()
                    } else if origin == Origin::Task {
                        self.current_runtime()
                            .task
                            .entries()
                            .iter()
                            .any(|call| call.program == "@main")
                    } else {
                        self.semantic_entry.is_none()
                    };
                    included && build_diagnostics::range(&self.source, issue).is_some()
                }
            })
            .cloned()
            .collect();
        symbols.sort_by(|a, b| {
            (
                &a.name,
                &a.scope,
                &a.location.source,
                a.location.line,
                a.location.column,
            )
                .cmp(&(
                    &b.name,
                    &b.scope,
                    &b.location.source,
                    b.location.line,
                    b.location.column,
                ))
        });
        Some((origin, symbols))
    }
    pub(super) fn symbol_search_shortcut(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::T)) {
            self.symbol_search.begin();
        }
    }
    pub(super) fn symbol_search_dialog(&mut self, ctx: &egui::Context) {
        if !self.symbol_search.open {
            return;
        }
        let mut search = std::mem::take(&mut self.symbol_search);
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            search.open = false;
            self.symbol_search = search;
            return;
        }
        let candidates = self.analyzed_symbol_choices();
        let mut chosen = None;
        let mut open = true;
        egui::Window::new(crate::i18n::tr("G\u{00e5} til analysert symbol")).id(egui::Id::unique("go-to-symbol"))
            .open(&mut open).collapsible(false).default_width(680.).show(ctx, |ui| {
                let device_source = self.device_analysis_source();
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(device_source.is_ok() && !self.device_semantic.busy,
                        egui::Button::new(crate::i18n::tr("Analyser symboler på valgt enhet"))).clicked() {
                        self.request_device_analysis(ctx);
                    }
                    if self.device_semantic.busy { ui.spinner(); }
                });
                if let Err(error) = &device_source { ui.colored_label(crate::theme::error(), error); }
                let device_errors = self.device_semantic_owner == self.active_device && self.device_semantic.result.as_ref()
                    .is_some_and(|result| result.as_ref().map_or(true, |report| report.diagnostics.iter().any(|finding| finding.severity == "error")));
                if device_errors {
                    let current = device_source.as_deref().unwrap_or("");
                    let mut target = None;
                    egui::CollapsingHeader::new(crate::i18n::tr("Diagnostikk fra enhetsanalyse")).default_open(true).show(ui, |ui| {
                        target = self.device_semantic.show(ui, current);
                    });
                    if let Some(issue) = target { self.reveal_device_diagnostic(issue); }
                }
                let old = (search.query.clone(), search.category);
                let input = ui.add(crate::theme::field(&mut search.query).desired_width(f32::INFINITY)
                    .hint_text(crate::theme::hint(crate::i18n::tr("S\u{00f8}k etter navn, datatype eller scope"))));
                if search.focus { input.request_focus(); search.focus = false; }
                egui::ComboBox::from_id_salt("symbol-category").selected_text(crate::i18n::tr(
                    ["Alle symboler", "Variables", "Funksjoner og funksjonsblokker", "Datatyper", "Programmer"][search.category]))
                    .show_ui(ui, |ui| { for (index, label) in ["Alle symboler", "Variables", "Funksjoner og funksjonsblokker", "Datatyper", "Programmer"].iter().enumerate() {
                        ui.selectable_value(&mut search.category, index, crate::i18n::tr(label));
                    }});
                if old != (search.query.clone(), search.category) { search.selected = 0; }
                crate::theme::note(ui, crate::i18n::tr("S\u{00f8}ket gjelder innlastede symboler fra fersk analyse, ikke hele prosjektet."));
                let Some((origin, symbols)) = &candidates else {
                    ui.colored_label(theme::accent(), crate::i18n::tr("Kj\u{00f8}r enhetsanalyse, Check ST eller Check task uten feil f\u{00f8}rst.")); return;
                };
                crate::theme::note(ui, match origin { Origin::Device => crate::i18n::tr("Enhetsanalyse"), Origin::Task => crate::i18n::tr("Check task"), Origin::Program => crate::i18n::tr("Check ST") });
                let visible: Vec<_> = symbols.iter().filter(|symbol| matching(symbol, &search.query, search.category)).collect();
                search.selected = search.selected.min(visible.len().saturating_sub(1));
                let previous = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp));
                let next = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown));
                let enter = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                if !visible.is_empty() {
                    if previous { search.selected = (search.selected + visible.len() - 1) % visible.len(); }
                    if next { search.selected = (search.selected + 1) % visible.len(); }
                    if enter { chosen = Some((*origin, visible[search.selected].clone())); }
                }
                ui.label(format!("{} / {}", visible.len(), symbols.len()));
                egui::ScrollArea::vertical().max_height(360.).show(ui, |ui| {
                    for (index, symbol) in visible.iter().enumerate() {
                        let issue = symbol.member_location.as_ref().unwrap_or(&symbol.location);
                        let response = ui.selectable_label(search.selected == index, format!("{} : {}  |  {}  |  {}:{}", symbol.name, symbol.datatype, symbol.scope, issue.source, issue.line));
                        if (previous || next) && search.selected == index { response.scroll_to_me(Some(egui::Align::Center)); }
                        if response.clicked() { chosen = Some((*origin, (*symbol).clone())); }
                    }
                });
            });
        search.open = open && chosen.is_none();
        self.symbol_search = search;
        if let Some((origin, symbol)) = chosen {
            let issue = symbol.member_location.unwrap_or(symbol.location);
            if symbol.kind == "program"
                && issue.object.is_some_and(|index| {
                    matches!(
                        self.objects[index].language,
                        objects::Language::Fbd | objects::Language::Ld | objects::Language::Sfc
                    )
                })
            {
                self.open(Tab::Object(issue.object.unwrap()));
            } else if origin == Origin::Device {
                self.reveal_device_diagnostic(issue);
            } else if origin == Origin::Task {
                self.reveal_task_diagnostic(issue);
            } else {
                self.reveal_diagnostic(issue);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Studio {
        let mut studio = Studio::new();
        studio.objects.clear();
        studio.source = "PROGRAM P\nVAR Flag:BOOL; END_VAR\nFlag:=TRUE;\nEND_PROGRAM".into();
        let location = serde_json::json!({"source":"Entry program","object":null,"line":2,"column":5,"message":"Declaration","code_line":"VAR Flag:BOOL; END_VAR"});
        studio.semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({"engine":"test","diagnostics":[],"total":0,
            "symbols":[{"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":location},
                {"name":"EXTERNAL","kind":"variable","scope":"GLOBAL","datatype":"BOOL","external":true,"location":location}]
        })).unwrap()));
        studio.semantic.result_source = studio.analysis_source();
        studio
    }
    #[test]
    fn symbol_search_filters_types_and_scopes_and_rejects_stale_or_external_symbols() {
        let mut studio = fixture();
        let (_, symbols) = studio.analyzed_symbol_choices().unwrap();
        assert_eq!(symbols.len(), 1);
        assert!(matching(&symbols[0], "bool p", 1));
        assert!(!matching(&symbols[0], "bool", 2));
        assert!(!matching(&symbols[0], "unknown", 0));
        studio.source.push_str(" // changed");
        assert!(studio.analyzed_symbol_choices().is_none());
    }
    #[test]
    fn fresh_device_index_takes_priority_and_stale_index_falls_back() {
        let mut studio = fixture();
        let mut extra = objects::Object::new(
            None,
            "Extra".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        extra.source = "PROGRAM Extra VAR Hidden:INT; END_VAR END_PROGRAM".into();
        let column = extra.source.find("Hidden").unwrap() + 1;
        studio.objects.push(extra);
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({"engine":"test","total":0,"diagnostics":[],
            "symbols":[{"name":"HIDDEN","kind":"variable","scope":"EXTRA","datatype":"INT",
                "location":{"source":"Extra","object":0,"line":1,"column":column,"message":"Declaration","code_line":studio.objects[0].source}}]
        })).unwrap()));
        let (origin, symbols) = studio.analyzed_symbol_choices().unwrap();
        assert_eq!(origin, Origin::Device);
        assert_eq!(symbols[0].name, "HIDDEN");
        studio.objects[0].source.push_str(" // changed");
        let (origin, symbols) = studio.analyzed_symbol_choices().unwrap();
        assert_eq!(origin, Origin::Program);
        assert_eq!(symbols[0].name, "FLAG");
    }
    #[test]
    fn enter_opens_selected_symbol_without_editing_source() {
        let mut studio = fixture();
        let original = studio.source.clone();
        studio.active = Tab::Tasks;
        studio.symbol_search.begin();
        studio.symbol_search.query = "flag".into();
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            studio.symbol_search_dialog(ctx)
        });
        let _ = procerion_ui::preview::run(&ctx, 
            egui::RawInput {
                events: vec![egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ctx| studio.symbol_search_dialog(ctx),
        );
        assert_eq!(studio.active, Tab::Main);
        assert!(!studio.symbol_search.open);
        assert_eq!(studio.source, original);
    }
}
