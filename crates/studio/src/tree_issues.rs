//! Source-current tree badges; no compiler requests or runtime operations.
use crate::ladder::LadderEditor;
use crate::{objects, theme, Studio};
use eframe::egui;
type Key = (Option<u64>, Option<usize>);
type Findings = Vec<(bool, String)>;
#[derive(Clone, Default)]
pub struct Issues {
    pub items: std::collections::BTreeMap<Key, Findings>,
}
impl Issues {
    fn add(&mut self, owner: Option<u64>, object: Option<usize>, warning: bool, text: String) {
        let items = self.items.entry((owner, object)).or_default();
        if !items.iter().any(|item| item.0 == warning && item.1 == text) {
            items.push((warning, text));
        }
    }
    pub fn row(
        &self,
        ui: &mut egui::Ui,
        owner: Option<u64>,
        object: Option<usize>,
        kind: crate::icons::Icon,
        label: &str,
        selected: bool,
    ) -> egui::Response {
        let items = self.items.get(&(owner, object));
        ui.horizontal(|ui| {
            crate::icons::icon(ui, kind);
            let errors = items.map_or(0, |items| {
                items.iter().filter(|(warning, _)| !*warning).count()
            });
            let warnings = items.map_or(0, |items| {
                items.iter().filter(|(warning, _)| *warning).count()
            });
            let text = egui::RichText::new(if errors > 0 {
                format!("{label}  ! {errors}")
            } else if warnings > 0 {
                format!("{label}  âš  {warnings}")
            } else {
                label.into()
            });
            let response = ui.selectable_label(
                selected,
                if errors > 0 {
                    text.color(theme::error())
                } else if warnings > 0 {
                    text.color(theme::warning())
                } else {
                    text
                },
            );
            if let Some(items) = items {
                response.on_hover_text(
                    items
                        .iter()
                        .take(12)
                        .map(|(_, text)| text.as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            } else {
                response
            }
        })
        .inner
    }
    pub fn errors(&self, owner: Option<u64>) -> usize {
        self.items
            .iter()
            .filter(|((id, _), _)| *id == owner)
            .flat_map(|(_, items)| items)
            .filter(|(warning, _)| !*warning)
            .count()
    }
}
#[derive(Clone)]
struct Cached {
    source: String,
    dialect: st_language::Dialect,
    issues: Vec<crate::build_diagnostics::Diagnostic>,
}
fn local(
    ctx: &egui::Context,
    owner: Option<u64>,
    object: Option<usize>,
    source: &str,
    dialect: st_language::Dialect,
) -> Vec<crate::build_diagnostics::Diagnostic> {
    let id = egui::Id::new(("tree-source-issues", owner, object));
    ctx.data_mut(|data| {
        if let Some(cached) = data
            .get_temp::<Cached>(id)
            .filter(|cached| cached.source == source && cached.dialect == dialect)
        {
            return cached.issues;
        }
        let issues = crate::build_diagnostics::local_structure(source, dialect);
        data.insert_temp(
            id,
            Cached {
                source: source.into(),
                dialect,
                issues: issues.clone(),
            },
        );
        issues
    })
}
impl Studio {
    pub(super) fn tree_issues(&self, ctx: &egui::Context) -> Issues {
        let mut result = Issues::default();
        for owner in
            std::iter::once(None).chain(self.instances.iter().map(|device| Some(device.id)))
        {
            for issue in local(ctx, owner, None, self.main_source(owner), self.dialect) {
                result.add(owner, None, false, issue.message);
            }
        }
        for (index, object) in self.objects.iter().enumerate() {
            match object.language {
                objects::Language::St => {
                    for issue in local(ctx, object.owner, Some(index), &object.source, self.dialect)
                    {
                        result.add(object.owner, Some(index), false, issue.message);
                    }
                }
                objects::Language::Sfc => {
                    for problem in object.sfc.problems(&object.declarations) {
                        result.add(object.owner, Some(index), false, problem);
                    }
                }
                objects::Language::Fbd => {
                    for issue in crate::fbd_messages::for_object(ctx, index, object) {
                        result.add(object.owner, Some(index), false, issue.tree_text());
                    }
                }
                objects::Language::Ld => {
                    for issue in object.ladder.local_issues(
                        ctx,
                        object.ladder_editor_id(),
                        &object.declarations,
                    ) {
                        result.add(object.owner, Some(index), false, issue.message);
                    }
                }
                _ => {}
            }
        }
        for message in self.fbd_messages(ctx) {
            result.add(
                self.active_device,
                Some(message.tree_object()),
                false,
                message.tree_text(),
            );
        }
        for message in self.st_messages(ctx) {
            let (object, warning, text) = message.tree_issue();
            result.add(self.active_device, object, warning, text);
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_structural_errors_are_scoped_and_disappear_after_correction() {
        let mut studio = Studio::new();
        let ctx = egui::Context::default();
        let mut object = objects::Object::new(
            Some(42),
            "Bad".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        object.source = "PROGRAM Bad VAR Value : BOOL;".into();
        studio.objects.push(object);
        let issues = studio.tree_issues(&ctx);
        assert!(issues.items.contains_key(&(Some(42), Some(0))));
        assert!(!issues.items.contains_key(&(None, Some(0))));
        studio.objects[0].source = "PROGRAM Bad VAR Value : BOOL; END_VAR END_PROGRAM".into();
        assert!(!studio
            .tree_issues(&ctx)
            .items
            .contains_key(&(Some(42), Some(0))));
        assert_eq!(studio.active, crate::Tab::Main);
    }
}
