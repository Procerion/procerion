//! Offline analysis of all supported POUs owned by the selected device.
use super::*;
impl Studio {
    /// One debounced analysis for the selected device; never rebuilds or uploads.
    pub(super) fn next_live_analysis(&mut self, now: std::time::Instant) -> Option<(bool, String)> {
        if !self.auto_check.enabled {
            self.auto_check.reset();
            return None;
        }
        let (device, source) = match self.device_analysis_source() {
            Ok(source) => (true, source),
            Err(_) => {
                self.choose_analysis_entry();
                (false, self.analysis_source())
            }
        };
        if source.trim().is_empty() {
            self.auto_check.reset();
            return None;
        }
        // Include owner and scope: identical source on two devices is not the same request.
        // The first build brings the compiler the check needs: check again then.
        let installed = semantic::compiler_installed();
        let key = format!("{device}:{installed}:{:?}:{source}", self.active_device);
        let checked = if device {
            self.device_semantic_owner == self.active_device
                && self.device_semantic.source == source
        } else {
            self.semantic.source == source
        };
        let busy = self.device_semantic.busy || self.semantic.busy;
        if self.auto_check.ready(
            &key,
            if checked && self.live_analysis_key == key {
                &key
            } else {
                ""
            },
            busy,
            now,
        ) {
            self.live_analysis_key = key;
            Some((device, source))
        } else {
            None
        }
    }
    pub(super) fn update_live_analysis(&mut self, ctx: &egui::Context, now: std::time::Instant) {
        if let Some((device, source)) = self.next_live_analysis(now) {
            if device {
                self.device_semantic_owner = self.active_device;
                self.device_semantic.request(source, ctx);
            } else {
                self.semantic.request(source, ctx);
            }
        }
        if let Some(delay) = self.auto_check.repaint_after(now) {
            ctx.request_repaint_after(delay);
        }
    }
    pub(super) fn live_analysis_controls(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.auto_check.enabled,"Live ST").on_hover_text(crate::i18n::tr("Analyze all programs and ST dependencies on the selected device after 750 ms without edits. No build or upload. Incomplete graphical programs fall back to the active entry program."));
        if self.auto_check.enabled && (self.device_semantic.busy || self.semantic.busy) {
            ui.spinner();
        }
        if let Some((_, text)) = self.live_analysis_state() {
            ui.weak(text);
        }
    }
    /// How far Live ST is with the program as it stands, with a colour for it; None while off.
    pub(super) fn live_analysis_state(&self) -> Option<(egui::Color32, &'static str)> {
        if !self.auto_check.enabled {
            return None;
        }
        if self.device_semantic.busy || self.semantic.busy {
            return Some((crate::theme::warning(), crate::i18n::tr("Checking…")));
        }
        let (current, client) = if let Ok(source) = self.device_analysis_source() {
            (
                self.device_semantic_owner == self.active_device
                    && self.device_semantic.result_source == source,
                &self.device_semantic,
            )
        } else {
            (
                self.semantic.result_source == self.analysis_source(),
                &self.semantic,
            )
        };
        Some(if !current {
            (crate::theme::warning(), crate::i18n::tr("Pending"))
        } else if client.result.as_ref().is_some_and(|result| result.is_err()) {
            (crate::theme::error(), crate::i18n::tr("Unavailable"))
        } else {
            (crate::theme::success(), crate::i18n::tr("Checked"))
        })
    }
    pub(super) fn request_device_analysis(&mut self, ctx: &egui::Context) {
        if self.device_semantic.busy {
            return;
        }
        match self.device_analysis_source() {
            Ok(source) => {
                self.device_semantic_owner = self.active_device;
                self.device_semantic.request(source, ctx);
                self.symbol_search.begin();
            }
            Err(error) => {
                self.project_message = error;
            }
        }
    }
    pub(super) fn device_includes_main(&self) -> bool {
        !self.source.trim().is_empty()
    }
    pub(super) fn device_analysis_source(&self) -> Result<String, String> {
        self.validate_library_sources()?;
        let mut entries = Vec::new();
        if self.device_includes_main() {
            entries.push(("Entry program".into(), None, self.source.clone()));
        }
        for (index, object) in self.objects.iter().enumerate().filter(|(_, object)| {
            object.owner == self.active_device && object.kind == objects::Kind::Program
        }) {
            let source = match object.language {
                objects::Language::St => object.source.clone(),
                objects::Language::Ld => object
                    .ladder
                    .compile(&object.name, &object.declarations)
                    .map_err(|error| format!("{}: {error}", object.name))?,
                objects::Language::Sfc => object.sfc_source()
                    .map_err(|error| format!("{}: {error}", object.name))?,
                objects::Language::Fbd => fbd_compile::with_declarations(
                    &object.fbd.document,
                    &object.name,
                    &object.declarations,
                )
                .map_err(|error| format!("{}: {error}", object.name))?,
                _ => {
                    return Err(format!(
                        "{} uses an unsupported analysis language.",
                        object.name
                    ))
                }
            };
            entries.push((object.name.clone(), Some(index), source));
        }
        if entries.is_empty() {
            return Err("Add a PROGRAM before analyzing device symbols.".into());
        }
        let source = source_bundle::assemble_entries(&entries, self.active_device, &self.objects);
        if source.len() > 1_000_000 {
            return Err("Device analysis source exceeds the 1 MB limit.".into());
        }
        Ok(source)
    }
    pub(super) fn device_analysis_current(&self) -> bool {
        self.device_semantic_owner == self.active_device
            && self
                .device_analysis_source()
                .is_ok_and(|source| source == self.device_semantic.result_source)
    }
    pub(super) fn reveal_device_diagnostic(&mut self, issue: build_diagnostics::Diagnostic) {
        if !self.device_analysis_current() {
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
        } else if self.device_includes_main() {
            if let Some(range) = build_diagnostics::range(&self.source, &issue) {
                self.editor.reveal(range);
                self.open(Tab::Main);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Studio {
        let mut studio = Studio::new();
        studio.source = "PROGRAM LocalMain END_PROGRAM".into();
        let (objects, calls) = task_examples::shared_signals(None);
        studio.objects = objects;
        studio.runtime.task.set_calls(calls);
        let mut extra = objects::Object::new(
            None,
            "Unbound".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        );
        extra.source = "PROGRAM Unbound VAR Hidden:INT; END_VAR END_PROGRAM".into();
        studio.objects.push(extra);
        studio.objects.push(objects::Object::new(
            Some(42),
            "Foreign".into(),
            objects::Kind::Program,
            objects::Language::St,
            "BOOL",
        ));
        studio
    }
    #[test]
    fn device_analysis_includes_unbound_programs_and_excludes_other_devices() {
        let mut studio = fixture();
        let task_source = studio.configured_build_source().unwrap();
        assert!(!task_source.contains("Hidden"));
        let source = studio.device_analysis_source().unwrap();
        assert!(source.contains("PROGRAM Unbound"));
        assert!(source.contains("Hidden:INT"));
        assert!(!source.contains("PROGRAM Foreign"));
        assert!(source.contains(&build_diagnostics::marker("Unbound", Some(4))));
        assert!(source.contains("PROGRAM LocalMain"));
        studio.device_semantic.result_source = source;
        assert!(studio.device_analysis_current());
        studio.objects[4].source.push_str(" // changed");
        assert!(!studio.device_analysis_current());
        assert_eq!(studio.configured_build_source().unwrap(), task_source);
    }
    #[test]
    fn device_definition_can_open_global_from_unbound_program_but_not_stale_analysis() {
        let mut studio = fixture();
        studio.objects[4].source = "PROGRAM Unbound\nShared := TRUE;\nEND_PROGRAM".into();
        studio.objects[0].source = "VAR_GLOBAL\nShared : BOOL;\nEND_VAR".into();
        studio.active = Tab::Object(4);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[], "symbols":[],
            "definitions":[{"name":"SHARED","object":4,"line":2,"column":1,"end_column":7,
                "target":{"source":"Signals","object":0,"line":2,"column":1,"message":"Declaration","code_line":"Shared : BOOL;"}}]
        })).unwrap()));
        let cursor = studio.objects[4].source.find("Shared").unwrap();
        studio.objects[4].editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert_eq!(studio.active, Tab::Object(0));
        studio.active = Tab::Object(4);
        studio.objects[0].source.push_str("\n// changed");
        studio.objects[4].editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert_eq!(studio.active, Tab::Object(4));
    }

    #[test]
    fn device_reference_request_uses_global_identity_across_programs() {
        let mut studio = fixture();
        studio.objects[4].source = "PROGRAM Unbound\nShared := TRUE;\nEND_PROGRAM".into();
        studio.objects[0].source = "VAR_GLOBAL\nShared : BOOL;\nEND_VAR".into();
        studio.active = Tab::Object(4);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        let target = serde_json::json!({"source":"Signals","object":0,"line":2,"column":1,"message":"Declaration","code_line":"Shared : BOOL;"});
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[],
            "symbols":[{"name":"SHARED","kind":"variable","scope":"","datatype":"BOOL","location":target}],
            "definitions":[{"name":"SHARED","access":"write","object":4,"line":2,"column":1,"end_column":7,"target":target}]
        })).unwrap()));
        studio.objects[4].editor.references_request =
            Some(studio.objects[4].source.find("Shared").unwrap());
        studio.semantic_info_requests();
        let info = studio.semantic_info.as_ref().unwrap();
        assert!(info.device);
        assert!(info.current(
            &studio.device_analysis_source().unwrap(),
            studio.active_device
        ));
        assert!(!info.current(&info.source, Some(42)));
        assert!(!info.current("changed source", studio.active_device));
        assert_eq!(info.source, studio.device_analysis_source().unwrap());
        assert_eq!(info.references.len(), 1);
        assert_eq!(info.references[0].object, Some(4));
        assert_eq!(info.references[0].message, semantic::ASSIGNMENT_TARGET);
        studio.objects[0].source.push_str("\n// changed");
        assert_ne!(info.source, studio.device_analysis_source().unwrap());
    }

    #[test]
    fn device_reference_panel_maps_fbd_use_to_its_block() {
        let mut studio = fixture();
        let generated = fbd_compile::with_declarations(
            &studio.objects[2].fbd.document,
            "Diagram",
            &studio.objects[2].declarations,
        )
        .unwrap();
        let (line, code) = generated
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(":= SharedInput;"))
            .unwrap();
        let target = serde_json::json!({"source":"Signals","object":0,"line":2,"column":5,"message":"Declaration","code_line":"    SharedInput : BOOL := FALSE;"});
        studio.active = Tab::Object(0);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[],
            "symbols":[{"name":"SHAREDINPUT","kind":"variable","scope":"","datatype":"BOOL","location":target}],
            "definitions":[{"name":"SHAREDINPUT","object":2,"line":line+1,"column":code.find("SharedInput").unwrap()+1,"end_column":code.len()+1,"target":target}]
        })).unwrap()));
        studio.objects[0].editor.references_request =
            Some(studio.objects[0].source.find("SharedInput").unwrap());
        studio.semantic_info_requests();
        let info = studio.semantic_info.as_ref().unwrap();
        assert_eq!(info.references.len(), 1);
        let reference = info.references[0].clone();
        assert_eq!(reference.object, Some(2));
        studio.reveal_device_diagnostic(reference);
        assert_eq!(studio.active, Tab::Object(2));
    }

    #[test]
    fn references_from_fbd_declarations_use_generated_line_offset() {
        let mut studio = fixture();
        let generated = fbd_compile::with_declarations(
            &studio.objects[2].fbd.document,
            "Diagram",
            &studio.objects[2].declarations,
        )
        .unwrap();
        let (line, code) = generated
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(":= SharedInput;"))
            .unwrap();
        let target = serde_json::json!({"source":"Diagram","object":2,"line":3,"column":5,"message":"Declaration","code_line":"    SharedInput : BOOL;"});
        studio.active = Tab::Object(2);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[],
            "symbols":[{"name":"SHAREDINPUT","kind":"variable","scope":"DIAGRAM","datatype":"BOOL","location":target}],
            "definitions":[{"name":"SHAREDINPUT","object":2,"line":line+1,"column":code.find("SharedInput").unwrap()+1,"end_column":code.len()+1,"target":target}]
        })).unwrap()));
        studio.objects[2].editor.references_request =
            Some(studio.objects[2].declarations.find("SharedInput").unwrap());
        studio.semantic_info_requests();
        let info = studio.semantic_info.as_ref().unwrap();
        assert!(info.device);
        assert_eq!(info.symbol.name, "SHAREDINPUT");
        assert_eq!(info.references.len(), 1);
        let target = info.symbol.location.clone();
        studio.reveal_device_diagnostic(target);
        assert_eq!(studio.active, Tab::Object(2));
    }

    #[test]
    fn fbd_definition_requests_use_declarations_and_reject_stale_device_model() {
        let mut studio = fixture();
        studio.active = Tab::Object(2);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[], "symbols":[],
            "definitions":[{"name":"SHAREDINPUT","object":2,"line":3,"column":5,"end_column":16,
                "target":{"source":"Signals","object":0,"line":2,"column":5,"message":"Declaration","code_line":"    SharedInput : BOOL := FALSE;"}}]
        })).unwrap()));
        let cursor = studio.objects[2].declarations.find("SharedInput").unwrap();
        studio.objects[2].editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert_eq!(studio.active, Tab::Object(0));
        assert!(studio.objects[2].editor.definition_request.is_none());
        studio.active = Tab::Object(2);
        studio.objects[0].source.push_str("\n// dependency changed");
        studio.objects[2].editor.definition_request = Some(cursor);
        studio.semantic_definition_requests();
        assert_eq!(studio.active, Tab::Object(2));
        assert!(studio.objects[2].editor.definition_request.is_none());
    }

    #[test]
    fn device_hover_covers_unbound_program_and_clears_after_source_changes() {
        let mut studio = fixture();
        studio.active = Tab::Object(4);
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic.result_source = studio.device_analysis_source().unwrap();
        studio.device_semantic.result = Some(Ok(serde_json::from_value(serde_json::json!({
            "engine":"test", "total":0, "diagnostics":[],
            "symbols":[{"name":"HIDDEN","kind":"variable","scope":"UNBOUND","datatype":"INT",
                "location":{"source":"Unbound","object":4,"line":1,"column":21,"message":"Declaration","code_line":"PROGRAM Unbound VAR Hidden:INT; END_VAR END_PROGRAM"}}]
        })).unwrap()));
        studio.update_semantic_marks();
        let source = &studio.objects[4].source;
        let cursor = source.find("Hidden").unwrap();
        assert!(studio.objects[4]
            .editor
            .semantic_hover
            .as_ref()
            .unwrap()
            .at(source, cursor)
            .is_some());
        studio.objects[0].source.push_str("\n// dependency changed");
        studio.update_semantic_marks();
        assert!(studio.objects[4].editor.semantic_hover.is_none());
    }

    #[test]
    fn device_analysis_request_rejects_empty_sources_and_does_not_queue_when_busy() {
        let mut studio = fixture();
        studio.device_semantic_owner = Some(42);
        studio.device_semantic.busy = true;
        studio.request_device_analysis(&egui::Context::default());
        assert_eq!(studio.device_semantic_owner, Some(42));
        assert!(!studio.symbol_search.open);
        studio.device_semantic.busy = false;
        studio.objects.clear();
        studio.source.clear();
        studio.request_device_analysis(&egui::Context::default());
        assert!(!studio.device_semantic.busy);
        assert_eq!(studio.device_semantic_owner, Some(42));
        assert!(!studio.project_message.is_empty());
    }

    #[test]
    fn device_analysis_blocks_invalid_fbd_and_caps_source_size() {
        let mut studio = fixture();
        studio.objects[2].fbd.document.networks[0]
            .graph
            .wires
            .clear();
        assert!(studio
            .device_analysis_source()
            .unwrap_err()
            .starts_with("Diagram:"));
        studio.objects.clear();
        studio.source = "A".repeat(1_000_001);
        assert!(studio
            .device_analysis_source()
            .unwrap_err()
            .contains("1 MB"));
    }
    #[test]
    #[ignore = "requires installed semantic service and PROCERION_TEST_ROOT; run in isolation"]
    fn real_device_analysis_indexes_mixed_and_unbound_programs() {
        let mut studio = fixture();
        let source = studio.device_analysis_source().unwrap();
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut client = semantic::Client::default();
        client.request(source, &egui::Context::default());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while client.busy && std::time::Instant::now() < deadline {
            client.poll();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::env::set_current_dir(previous).unwrap();
        assert!(!client.busy);
        let report = client.result.as_ref().unwrap().as_ref().unwrap();
        let errors: Vec<_> = report
            .diagnostics
            .iter()
            .filter(|finding| finding.severity == "error")
            .map(|finding| &finding.location.message)
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        assert!(report.symbols.iter().any(|symbol| symbol.name == "HIDDEN"
            && symbol.scope == "UNBOUND"
            && symbol.location.object == Some(4)));
        assert!(report
            .symbols
            .iter()
            .any(|symbol| symbol.name == "DIAGRAM" && symbol.kind == "program"));
        studio.device_semantic_owner = studio.active_device;
        studio.device_semantic = client;
        studio.active = Tab::Object(2);
        studio.objects[2].editor.references_request =
            Some(studio.objects[2].declarations.find("SharedInput").unwrap());
        studio.semantic_info_requests();
        let info = studio
            .semantic_info
            .as_ref()
            .expect("FBD declaration should resolve through real analysis");
        assert!(info.device);
        assert_eq!(info.symbol.name, "SHAREDINPUT");
        let target = info
            .references
            .iter()
            .find(|reference| {
                reference.object == Some(2)
                    && fbd_compile::diagnostic_target(
                        &studio.objects[2].fbd.document,
                        "Diagram",
                        &studio.objects[2].declarations,
                        reference,
                    )
                    .is_some()
            })
            .expect("Real analysis should map a FBD use to a block")
            .clone();
        studio.active = Tab::Libraries;
        studio.reveal_device_diagnostic(target);
        assert_eq!(studio.active, Tab::Object(2));
    }
    #[test]
    fn live_analysis_debounces_whole_device_and_does_not_repeat_unchanged_requests() {
        use std::time::{Duration, Instant};
        let mut studio = fixture();
        let at = Instant::now();
        assert!(studio.auto_check.enabled);
        assert!(studio.next_live_analysis(at).is_none());
        assert!(studio
            .next_live_analysis(at + Duration::from_millis(749))
            .is_none());
        let (device, source) = studio
            .next_live_analysis(at + Duration::from_millis(750))
            .unwrap();
        assert!(device);
        assert!(source.contains("PROGRAM Unbound"));
        assert!(!source.contains("PROGRAM Foreign"));
        studio.device_semantic.source = source;
        studio.device_semantic_owner = studio.active_device;
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(2))
            .is_none());
        studio.objects[4].source.push_str("\n// edited");
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(3))
            .is_none());
        studio.device_semantic.busy = true;
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(4))
            .is_none());
        studio.device_semantic.busy = false;
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(5))
            .unwrap()
            .1
            .contains("// edited"));
        studio.auto_check.enabled = false;
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(9))
            .is_none());
        studio.auto_check.enabled = true;
        assert!(studio
            .next_live_analysis(at + Duration::from_secs(10))
            .is_none());
    }
    #[test]
    fn live_analysis_falls_back_for_incomplete_graphics_without_mutating_documents() {
        use std::time::{Duration, Instant};
        let mut studio = fixture();
        let at = Instant::now();
        studio
            .objects
            .iter_mut()
            .find(|o| o.language == objects::Language::Fbd)
            .unwrap()
            .fbd
            .document
            .networks[0]
            .graph
            .wires
            .clear();
        let before = studio.project_text();
        assert!(studio.device_analysis_source().is_err());
        assert!(studio.next_live_analysis(at).is_none());
        let (device, source) = studio
            .next_live_analysis(at + Duration::from_secs(1))
            .unwrap();
        assert!(!device);
        assert!(!source.is_empty());
        assert_eq!(studio.project_text(), before);
    }
    #[test]
    #[ignore = "requires installed semantic service and PROCERION_TEST_ROOT; run in isolation"]
    fn real_live_analysis_refreshes_unbound_program_diagnostics() {
        use std::time::{Duration, Instant};
        let previous = std::env::current_dir().unwrap();
        std::env::set_current_dir(std::env::var("PROCERION_TEST_ROOT").unwrap()).unwrap();
        let mut studio = fixture();
        let ctx = egui::Context::default();
        let at = Instant::now();
        studio.update_live_analysis(&ctx, at);
        studio.update_live_analysis(&ctx, at + Duration::from_secs(1));
        let poll = |studio: &mut Studio| {
            let deadline = Instant::now() + Duration::from_secs(15);
            while studio.device_semantic.busy && Instant::now() < deadline {
                studio.device_semantic.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!studio.device_semantic.busy);
        };
        poll(&mut studio);
        assert!(studio.device_analysis_current());
        assert!(studio
            .device_semantic
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .symbols
            .iter()
            .any(|s| s.name == "HIDDEN"));
        studio.objects[4].source =
            "PROGRAM Unbound VAR Hidden:INT; END_VAR Hidden := 'wrong'; END_PROGRAM".into();
        assert!(!studio.device_analysis_current());
        studio.update_live_analysis(&ctx, at + Duration::from_secs(2));
        studio.update_live_analysis(&ctx, at + Duration::from_secs(3));
        poll(&mut studio);
        assert!(studio.device_analysis_current());
        let report = studio
            .device_semantic
            .result
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap();
        assert!(report
            .diagnostics
            .iter()
            .any(|d| d.location.object == Some(4) && d.severity == "error"));
        std::env::set_current_dir(previous).unwrap();
    }
}
