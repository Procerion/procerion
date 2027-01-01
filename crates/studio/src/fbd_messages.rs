//! Cached live FBD checks with source navigation in the shared Messages panel.
use crate::{build_diagnostics, fbd_compile, networks, objects, theme, Studio, Tab};
use eframe::egui;
use std::sync::Arc;

#[derive(Clone)]
enum Target {
    Declaration(build_diagnostics::Diagnostic),
    Block(u64, u64),
    Diagram,
}
#[derive(Clone)]
struct Issue {
    message: String,
    source: String,
    target: Target,
}
struct Report {
    document: Arc<networks::Document>,
    declarations: Arc<str>,
    name: String,
    /// The modules of the selected device the check saw: a block that takes a module as
    /// port is checked again when they change (they are empty until a project is open).
    ports: Vec<crate::module_ports::Port>,
    /// And its structures, whose members a pin can name.
    structures: u64,
    /// The language the messages were made in.
    language: usize,
    issues: Vec<Issue>,
}
#[derive(Clone, Default)]
struct Cache {
    report: Option<Arc<Report>>,
}
#[derive(Clone)]
pub(super) struct FbdMessage {
    object: usize,
    issue: Issue,
    report: Arc<Report>,
}

impl FbdMessage {
    pub(super) fn tree_object(&self) -> usize {self.object}
    pub(super) fn tree_text(&self) -> String { self.issue.message.clone() }
    pub(super) fn key(&self) -> String {
        format!(
            "FBD:{}:{}:{}",
            self.object, self.issue.source, self.issue.message
        )
    }

    pub(super) fn matches(
        &self,
        filter: &crate::message_filter::Filter,
        active: Option<usize>,
    ) -> bool {
        filter.matches(
            &self.issue.message,
            &self.issue.source,
            true,
            Some(self.object),
            active,
        )
    }
}
pub(super) fn for_object(
    ctx: &egui::Context,
    index: usize,
    object: &objects::Object,
) -> Vec<FbdMessage> {
    if object.language != objects::Language::Fbd {
        return vec![];
    }
    let id = egui::Id::unique(("fbd-live-messages", object.owner, &object.name));
    let ports = crate::module_ports::active();
    let structures = procerion_codegen::structures::version();
    let report = ctx.data_mut(|data| {
        let cache = data.get_temp_mut_or_default::<Cache>(id);
        let current = cache.report.as_ref().is_some_and(|report| {
            *report.document == object.fbd.document
                && report.declarations.as_ref() == object.declarations.as_str()
                && report.name == object.name
                && report.ports == ports
                && report.structures == structures
                && report.language == crate::i18n::index()
        });
        if !current {
            let document = &object.fbd.document;
            let mut issues = Vec::new();
            if let Err(message) = document.validate() {
                issues.push(Issue {
                    message,
                    source: crate::i18n::format("{} · Diagram", &[&object.name.to_string()]),
                    target: Target::Diagram,
                });
            } else {
                for issue in build_diagnostics::local_structure(
                    &object.declarations,
                    st_language::Dialect::Portable,
                ) {
                    issues.push(Issue {
                        message: issue.message.clone(),
                        source: crate::i18n::format("{} · Declarations · Line {}", &[&object.name.to_string(), &issue.line.to_string()]),
                        target: Target::Declaration(issue),
                    });
                }
                if issues.is_empty() {
                    for finding in fbd_compile::block_findings(document, &object.declarations) {
                        let network = document
                            .networks
                            .iter()
                            .find(|network| network.id == finding.network)
                            .expect("Current finding network");
                        let block = network
                            .graph
                            .blocks
                            .iter()
                            .find(|block| block.id == finding.block)
                            .expect("Current finding block");
                        issues.push(Issue {
                            message: finding.message,
                            source: format!("{} · {} · {}", object.name, network.name, block.name),
                            target: Target::Block(finding.network, finding.block),
                        });
                    }
                    if issues.is_empty() {
                        if let Err(message) = fbd_compile::with_declarations(
                            document,
                            &object.name,
                            &object.declarations,
                        ) {
                            issues.push(Issue {
                                message,
                                source: crate::i18n::format("{} · Diagram / declarations", &[&object.name.to_string()]),
                                target: Target::Diagram,
                            });
                        }
                    }
                }
            }
            cache.report = Some(Arc::new(Report {
                document: Arc::new(document.clone()),
                declarations: Arc::from(object.declarations.as_str()),
                name: object.name.clone(),
                ports,
                structures,
                language: crate::i18n::index(),
                issues,
            }));
        }
        cache.report.as_ref().unwrap().clone()
    });
    report
        .issues
        .iter()
        .cloned()
        .map(|issue| FbdMessage {
            object: index,
            issue,
            report: report.clone(),
        })
        .collect()
}
impl Studio {
    pub(super) fn fbd_messages(&self, ctx: &egui::Context) -> Vec<FbdMessage> {
        let (definitions, _) = self.project_fb_definitions();
        let mut messages = Vec::new();
        for (index, object) in self.objects.iter().enumerate().filter(|(_, object)| {
            object.owner == self.active_device && object.language == objects::Language::Fbd
        }) {
            messages.extend(for_object(ctx, index, object));
            let findings = crate::user_fb::interface_findings(&object.fbd.document, &definitions);
            if findings.is_empty() {
                continue;
            }
            let report = Arc::new(Report {
                document: Arc::new(object.fbd.document.clone()),
                declarations: Arc::from(object.declarations.as_str()),
                name: object.name.clone(),
                ports: Vec::new(),
                structures: 0,
                language: crate::i18n::index(),
                issues: vec![],
            });
            for finding in findings {
                let network = object
                    .fbd
                    .document
                    .networks
                    .iter()
                    .find(|n| n.id == finding.network)
                    .unwrap();
                let block = network
                    .graph
                    .blocks
                    .iter()
                    .find(|b| b.id == finding.block)
                    .unwrap();
                let issue = Issue {
                    message: finding.message,
                    source: format!("{} · {} · {}", object.name, network.name, block.name),
                    target: Target::Block(finding.network, finding.block),
                };
                messages.push(FbdMessage {
                    object: index,
                    issue,
                    report: report.clone(),
                });
            }
        }
        messages
    }
    pub(super) fn reveal_fbd_message(&mut self, message: &FbdMessage) -> bool {
        let Some(object) = self.objects.get_mut(message.object).filter(|object| {
            object.owner == self.active_device
                && object.language == objects::Language::Fbd
                && object.name == message.report.name
                && object.fbd.document == *message.report.document
                && object.declarations.as_str() == message.report.declarations.as_ref()
        }) else {
            return false;
        };
        let revealed = match &message.issue.target {
            Target::Block(network, block) => object.fbd.reveal_block(*network, *block),
            Target::Declaration(issue) => object.reveal_declaration_issue(issue),
            Target::Diagram => {
                object.open_declarations();
                true
            }
        };
        if revealed {
            self.open(Tab::Object(message.object));
        }
        revealed
    }
    pub(super) fn fbd_message_rows(
        &mut self,
        ui: &mut egui::Ui,
        messages: &[FbdMessage],
        offset: usize,
    ) {
        let mut selected = None;
        for (row, message) in messages.iter().enumerate() {
            let key = message.key();
            let active = crate::message_navigation::selected(ui.ctx(), &key);
            let response=theme::table_row(ui,&[crate::i18n::tr("Error"),&message.issue.message,&message.issue.source],&[1.,7.,2.],offset+row,active,false).on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(crate::i18n::format("{}\n{}\nClick to open the source. Local FBD checks; compiler checks are still required.", &[&message.issue.source.to_string(), &message.issue.message.to_string()]));
            if crate::message_navigation::scroll_to(ui.ctx(), &key) {
                ui.scroll_to_rect(response.rect, Some(egui::Align::Center));
            }
            if response.clicked() {
                selected = Some(message.clone());
            }
        }
        if let Some(message) = selected {
            if self.reveal_fbd_message(&message) {
                crate::message_navigation::select(ui.ctx(), message.key());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn studio() -> Studio {
        let mut studio = Studio::new();
        studio.active_device = None;
        studio.objects.clear();
        studio.message_tab = 0;
        let mut object = objects::Object::new(
            None,
            "BrokenFBD".into(),
            objects::Kind::Program,
            objects::Language::Fbd,
            "BOOL",
        );
        object.fbd.document.networks[0].graph = crate::fbd::Graph::default();
        object.fbd.document.networks[0].graph.wires.clear();
        studio.objects.push(object);
        studio.active = Tab::Object(0);
        studio
    }
    #[test]
    fn findings_refresh_use_stable_ids_and_reject_changed_snapshot() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        let messages = studio.fbd_messages(&ctx);
        assert_eq!(messages.len(), 2);
        assert_eq!(studio.fbd_messages(&ctx).len(), 2);
        let original = studio.objects[0].fbd.document.clone();
        let target = match messages[0].issue.target {
            Target::Block(network, block) => (network, block),
            _ => panic!("block issue"),
        };
        assert!(studio.reveal_fbd_message(&messages[0]));
        assert_eq!(studio.objects[0].fbd.selected_block(), Some(target));
        assert_eq!(studio.objects[0].fbd.document, original);
        studio.objects[0].fbd.document.networks[0].enabled = false;
        assert!(studio
            .fbd_messages(&ctx)
            .iter()
            .all(|message| !matches!(message.issue.target, Target::Block(..))));
        assert!(!studio.reveal_fbd_message(&messages[0]));
        studio.objects[0].fbd.document = crate::networks::Document::default();
        studio.objects[0].fbd.document.networks[0].graph = crate::fbd::Graph::default();
        assert!(studio.fbd_messages(&ctx).is_empty());
        studio.objects[0].declarations = "VAR Motor : END_VAR".into();
        let issues = studio.fbd_messages(&ctx);
        assert_eq!(issues.len(), 1);
        assert!(matches!(issues[0].issue.target, Target::Declaration(_)));
        assert!(studio.reveal_fbd_message(&issues[0]));
    }
    #[test]
    fn message_row_is_visible_once_and_clicks_through_to_the_block_in_a_small_window() {
        fn position(shape: &egui::epaint::Shape, text: &str) -> Option<egui::Pos2> {
            match shape {
                egui::epaint::Shape::Text(value) if value.galley.text() == text => {
                    Some(value.pos + value.galley.size() / 2.)
                }
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().find_map(|shape| position(shape, text))
                }
                _ => None,
            }
        }
        fn count(shape: &egui::epaint::Shape, text: &str) -> usize {
            match shape {
                egui::epaint::Shape::Text(value) => usize::from(value.galley.text() == text),
                egui::epaint::Shape::Vec(shapes) => {
                    shapes.iter().map(|shape| count(shape, text)).sum()
                }
                _ => 0,
            }
        }
        let ctx = egui::Context::default();
        let mut studio = studio();
        let message = studio.fbd_messages(&ctx).remove(0);
        let target = match message.issue.target {
            Target::Block(network, block) => (network, block),
            _ => unreachable!(),
        };
        let original = studio.objects[0].fbd.document.clone();
        let render = |studio: &mut Studio, events| {
            procerion_ui::preview::run(&ctx, 
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::Panel::bottom("fbd-messages-test")
                        .exact_size(190.)
                        .show(ctx, |ui| studio.messages(ui));
                    egui::CentralPanel::default().show(ctx, |ui| studio.document(ui));
                },
            )
        };
        let _ = render(&mut studio, vec![]);
        let output = render(&mut studio, vec![]);
        assert_eq!(
            output
                .shapes
                .iter()
                .map(|shape| count(&shape.shape, &message.issue.message))
                .sum::<usize>(),
            1
        );
        assert!(output
            .shapes
            .iter()
            .any(|shape| position(&shape.shape, "Errors (2)").is_some()));
        let click = output
            .shapes
            .iter()
            .find_map(|shape| position(&shape.shape, &message.issue.source))
            .expect("visible source row");
        assert!(click.y > 510. && click.y < 700.);
        for pressed in [true, false] {
            let _ = render(
                &mut studio,
                vec![
                    egui::Event::PointerMoved(click),
                    egui::Event::PointerButton {
                        pos: click,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ],
            );
        }
        assert_eq!(studio.objects[0].fbd.selected_block(), Some(target));
        assert_eq!(studio.objects[0].fbd.document, original);
    }

    #[test]
    fn diagram_errors_and_other_device_filter_are_reported_without_panics() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        studio.objects[0].fbd.document.networks[0].graph.blocks[0].id = 0;
        let messages = studio.fbd_messages(&ctx);
        assert!(!messages.is_empty());
        assert!(matches!(messages[0].issue.target, Target::Diagram));
        studio.active_device = Some(77);
        assert!(studio.fbd_messages(&ctx).is_empty());
    }
    #[test]
    fn named_missing_mux_ports_are_searchable_and_reveal_the_correct_block() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        let graph = &mut studio.objects[0].fbd.document.networks[0].graph;
        graph.blocks[1].kind = crate::fbd::BlockKind::Mux;
        graph.blocks[1].signal_type = crate::fbd_types::SignalType::Real;
        let original = studio.objects[0].fbd.document.clone();
        let messages = studio.fbd_messages(&ctx);
        for port in ["K (INT)", "IN0 (REAL)", "IN1 (REAL)"] {
            let matching: Vec<_> = messages
                .iter()
                .filter(|message| message.issue.message.contains(port))
                .collect();
            assert_eq!(matching.len(), 1);
            assert!(studio.reveal_fbd_message(matching[0]));
            assert_eq!(studio.objects[0].fbd.selected_block(), Some((1, 2)));
        }
        assert_eq!(studio.objects[0].fbd.document, original);
    }
    #[test]
    fn project_interface_errors_are_clickable_messages_on_the_affected_block() {
        let ctx = egui::Context::default();
        let mut studio = studio();
        studio.objects[0].fbd.document =
            crate::user_fb::tests::pump_diagram(&crate::user_fb::tests::pump_definition());
        let messages = studio.fbd_messages(&ctx);
        let issues: Vec<_> = messages
            .iter()
            .filter(|m| m.issue.message.contains("refresh Project blocks"))
            .collect();
        assert_eq!(issues.len(), 1);
        let original = studio.objects[0].fbd.document.clone();
        assert!(studio.reveal_fbd_message(issues[0]));
        assert_eq!(studio.objects[0].fbd.selected_block(), Some((1, 4)));
        assert_eq!(studio.objects[0].fbd.document, original);
        studio.objects[0].fbd.document.networks[0].enabled = false;
        assert!(!studio
            .fbd_messages(&ctx)
            .iter()
            .any(|m| m.issue.message.contains("refresh Project blocks")));
    }
}
