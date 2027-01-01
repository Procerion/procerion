//! Preview-first local rename. Ambiguous or cross-object occurrences are rejected.
use super::*;
pub(super) struct Preview {
    owner: Option<u64>,
    object: Option<usize>,
    context: String,
    source: String,
    symbol: semantic::Symbol,
    name: String,
}
impl Studio {
    fn rename_notice(&mut self, object: Option<usize>, message: &str) {
        if let Some(index) = object {
            self.objects[index].editor.notify(message);
        } else {
            self.editor.notify(message);
        }
    }
    pub(super) fn rename_requests(&mut self) {
        let (object, cursor) = match self.active {
            Tab::Main => (None, self.editor.rename_request.take()),
            Tab::Object(index) => (
                Some(index),
                self.objects[index].editor.rename_request.take(),
            ),
            _ => return,
        };
        let Some(cursor) = cursor else {
            return;
        };
        if object.is_some_and(|index| {
            self.objects[index].owner != self.active_device
                || self.objects[index].kind != objects::Kind::Program
                || self.objects[index].language != objects::Language::St
        }) {
            self.rename_notice(
                object,
                "Rename currently supports local variables in an ST PROGRAM only.",
            );
            return;
        }
        let context = self.analysis_source();
        let report = self
            .semantic
            .result
            .as_ref()
            .and_then(|result| result.as_ref().ok());
        if self.semantic.result_source != context
            || report.is_none_or(|report| {
                report
                    .diagnostics
                    .iter()
                    .any(|finding| finding.severity == "error")
            })
        {
            self.rename_notice(
                object,
                "Run Check ST on this program with no errors before renaming.",
            );
            return;
        }
        let source = object.map_or(self.source.as_str(), |index| {
            self.objects[index].source.as_str()
        });
        let (line, column, _) = st_position::position(source, cursor, cursor);
        let Some(symbol) = report.unwrap().symbol_at(object, line, column) else {
            self.rename_notice(object, "No unambiguous local variable at the cursor.");
            return;
        };
        self.rename = Some(Preview {
            owner: self.active_device,
            object,
            context,
            source: source.into(),
            symbol,
            name: String::new(),
        });
    }
    fn rename_plan(&self, preview: &Preview) -> Result<st_rename::Plan, String> {
        if !self.editor_capabilities(preview.owner).language("st") {
            return Err("The target profile does not permit ST editing.".into());
        }
        if self.active_device != preview.owner
            || self.analysis_source() != preview.context
            || self.semantic.result_source != preview.context
        {
            return Err("Source or device changed. Run Check ST and open Rename again.".into());
        }
        let source = if let Some(index) = preview.object {
            &self
                .objects
                .get(index)
                .ok_or("Program was removed.")?
                .source
        } else {
            &self.source
        };
        if source != &preview.source {
            return Err("Source changed. Open Rename again.".into());
        }
        let report = self
            .semantic
            .result
            .as_ref()
            .and_then(|result| result.as_ref().ok())
            .ok_or("No current semantic model.")?;
        let plan = st_rename::prepare(source, report, &preview.symbol, &preview.name)?;
        if report
            .symbols
            .iter()
            .any(|symbol| symbol.name.eq_ignore_ascii_case(&preview.name))
        {
            return Err("The new name conflicts with an analyzed symbol.".into());
        }
        let conflict = |text: &str| {
            st_rename::identifier_exists(text, &preview.symbol.name)
                || st_rename::identifier_exists(text, &preview.name)
        };
        if preview.object.is_some() && conflict(&self.source) {
            return Err("The old or new identifier also occurs in Main. Cross-object rename is not supported.".into());
        }
        for (index, object) in self
            .objects
            .iter()
            .enumerate()
            .filter(|(_, object)| object.owner == preview.owner)
        {
            if Some(index) == preview.object {
                continue;
            }
            let found = match object.language {
                objects::Language::St => conflict(&object.source),
                objects::Language::Fbd => {
                    conflict(&object.declarations)
                        || object
                            .fbd
                            .document
                            .networks
                            .iter()
                            .flat_map(|network| &network.graph.blocks)
                            .any(|block| conflict(&block.binding))
                }
                _ => true,
            };
            if found {
                return Err(format!("The old/new identifier may occur in '{}'. Cross-object or ambiguous rename is not supported.", object.name));
            }
        }
        Ok(plan)
    }
    pub(super) fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut preview) = self.rename.take() else {
            return;
        };
        let mut open = true;
        let mut apply = None;
        egui::Window::new(crate::i18n::tr("Gi lokal variabel nytt navn")).id(egui::Id::unique("rename-local"))
            .open(&mut open).collapsible(false).default_width(620.).show(ctx, |ui| {
                ui.label(format!("{}: {}", preview.symbol.location.source, preview.symbol.name));
                ui.label(crate::i18n::tr("Nytt variabelnavn"));
                ui.add(crate::theme::field(&mut preview.name));
                crate::theme::note(ui, crate::i18n::tr("Forh\u{00e5}ndsvisning: bare lokale variabler i ett ST-program. Kommentarer og tekststrenger endres ikke."));
                let plan = self.rename_plan(&preview);
                match &plan {
                    Ok(plan) => {
                        egui::ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                            for (line, old, new) in &plan.lines {
                                ui.label(crate::i18n::format("Line {}", &[&line.to_string()]));
                                ui.monospace(format!("- {old}\n+ {new}"));
                            }
                        });
                    }
                    Err(error) => { ui.colored_label(crate::theme::error(), error); }
                }
                if ui.add_enabled(plan.is_ok(), egui::Button::new(crate::i18n::tr("Bruk navneendring"))).clicked() {
                    apply = plan.ok();
                }
            });
        if let Some(plan) = apply {
            let editor = if let Some(index) = preview.object {
                &mut self.objects[index].editor
            } else {
                &mut self.editor
            };
            editor.apply_rename(preview.source, plan.text, plan.selection);
            self.open(preview.object.map_or(Tab::Main, Tab::Object));
            ctx.request_repaint();
        } else if open {
            self.rename = Some(preview);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rename_preview_rejects_unbound_cross_object_occurrences_and_stale_source() {
        let mut studio = Studio::new();
        studio.objects.clear();
        studio.source = "PROGRAM P VAR Flag:BOOL; END_VAR Flag:=NOT Flag; END_PROGRAM".into();
        let offsets: Vec<_> = studio
            .source
            .match_indices("Flag")
            .map(|(index, _)| index)
            .collect();
        let location = serde_json::json!({"source":"Entry program","object":null,"line":1,"column":offsets[0]+1,"message":"Declaration","code_line":studio.source});
        let symbol: semantic::Symbol = serde_json::from_value(serde_json::json!({"name":"FLAG","kind":"variable","scope":"P","datatype":"BOOL","location":location})).unwrap();
        studio.semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({"engine":"test","total":0,"diagnostics":[],
            "definitions":offsets[1..].iter().map(|index| serde_json::json!({"name":"FLAG","object":null,"line":1,"column":index+1,"end_column":index+5,"target":location})).collect::<Vec<_>>()
        })).unwrap()));
        studio.semantic.result_source = studio.analysis_source();
        let preview = Preview {
            owner: None,
            object: None,
            context: studio.analysis_source(),
            source: studio.source.clone(),
            symbol,
            name: "Enabled".into(),
        };
        assert!(studio.rename_plan(&preview).is_ok());
        let mut other = objects::Object::new(
            None,
            "Other".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        other.source = "PROGRAM Other VAR Flag:BOOL; END_VAR END_PROGRAM".into();
        studio.objects.push(other);
        assert_eq!(preview.context, studio.analysis_source());
        assert!(studio
            .rename_plan(&preview)
            .err()
            .unwrap()
            .contains("Cross-object"));
        studio.objects.clear();
        studio.source.push_str(" // changed");
        assert!(studio.rename_plan(&preview).is_err());
    }
}
