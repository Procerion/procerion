use crate::build::{Artifact, Variable};
use std::collections::BTreeSet;
#[derive(Default)]
pub struct Selection {
    pub paths: BTreeSet<String>,
    /// How many variables the connected runtime reads at once (its `max_symbols`, at most
    /// 512); 0 until a runtime is connected, which means 64.
    pub limit: usize,
    pub search: String,
    /// The user has chosen the variables; until then Studio keeps the list full (0.999.368).
    chosen: bool,
    initialized: bool,
    message: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WatchList {
    version: u32,
    variables: BTreeSet<String>,
}
/// How deep a path sits: 0 for a global, 1 for a program variable, 2 and more for members of
/// FB instances.
fn depth(path: &str) -> usize {
    path.matches('.').count()
}
impl Selection {
    /// The most variables Watch may hold.
    pub fn limit(&self) -> usize {
        if self.limit == 0 {
            64
        } else {
            self.limit.min(512)
        }
    }
    pub fn rebuild(&mut self, variables: &[Variable]) {
        if !self.initialized {
            self.reset(variables);
        } else if !self.chosen {
            // The build's variables, new ones too; those that are gone go.
            let there: BTreeSet<&str> = variables.iter().map(|v| v.path.as_str()).collect();
            self.paths.retain(|path| there.contains(path.as_str()));
            self.fill(variables);
        }
        // Keep names the user requested across builds; resolve addresses from the current map.
    }
    /// The connected runtime tells how many it reads at once. The list was filled before that was
    /// known, so without this the rest came only as programs were opened.
    pub fn set_limit(&mut self, limit: usize, variables: &[Variable]) {
        if limit == 0 || limit == self.limit {
            return;
        }
        self.limit = limit;
        if self.initialized && !self.chosen {
            self.fill(variables);
        }
    }
    /// Adds variables, the outermost first, until the list holds what the runtime reads.
    fn fill(&mut self, variables: &[Variable]) {
        let mut ordered: Vec<&Variable> = variables.iter().filter(|v| !self.paths.contains(&v.path)).collect();
        ordered.sort_by_key(|v| depth(&v.path));
        let room = self.limit().saturating_sub(self.paths.len());
        self.paths.extend(ordered.into_iter().take(room).map(|v| v.path.clone()));
    }
    pub fn reset(&mut self, variables: &[Variable]) {
        // Globals and program variables before the members of FB instances inside them, so a
        // large FB (arrays of job slots) does not push the program's own signals out.
        let mut ordered: Vec<&Variable> = variables.iter().collect();
        ordered.sort_by_key(|v| depth(&v.path));
        self.paths = ordered.into_iter().take(self.limit()).map(|v| v.path.clone()).collect();
        self.initialized = true;
        self.chosen = false;
    }
    /// Make room for the variables the editor shows online for one program instance
    /// (`prefix` = `"<INSTANCE>."`, upper case): globals and the instance's own variables, not
    /// the members of FB instances inside it, except `extra` (relative to the instance, such as
    /// the output of a function block box in Ladder). When the list is full, other members of
    /// FB instances give way first; the user's other choices are kept otherwise.
    pub fn include_online(&mut self, variables: &[Variable], prefix: &str, extra: &[String]) {
        let extra: Vec<String> = extra.iter().map(|path| format!("{prefix}{}", path.to_ascii_uppercase())).collect();
        let wanted: Vec<&String> = variables
            .iter()
            .map(|v| &v.path)
            .filter(|path| {
                let upper = path.to_ascii_uppercase();
                !path.contains('.') || upper.strip_prefix(prefix).is_some_and(|rest| !rest.contains('.')) || extra.contains(&upper)
            })
            .collect();
        let keep: std::collections::BTreeSet<&String> = wanted.iter().copied().collect();
        for path in wanted.iter().copied() {
            if self.paths.contains(path) {
                continue;
            }
            if self.paths.len() >= self.limit() {
                let Some(victim) = self.paths.iter().filter(|p| depth(p) >= 2 && !keep.contains(p)).max_by_key(|p| depth(p)).cloned() else {
                    break;
                };
                self.paths.remove(&victim);
            }
            self.paths.insert(path.clone());
        }
    }
    fn encode(&self) -> Result<String, String> {
        toml::to_string(&WatchList {
            version: 1,
            variables: self.paths.clone(),
        })
        .map_err(|e| e.to_string())
    }
    fn decode(&mut self, text: &str) -> Result<(), String> {
        if text.len() > 64 * 1024 {
            return Err("Watch list exceeds 64 KiB".into());
        }
        let list: WatchList = toml::from_str(text).map_err(|e| e.to_string())?;
        if list.version != 1
            || list.variables.len() > 512
            || list
                .variables
                .iter()
                .any(|p| p.is_empty() || p.len() > 512 || p.chars().any(char::is_control))
        {
            return Err("Invalid Watch list version or variable names (maximum 512)".into());
        }
        self.paths = list.variables;
        self.initialized = true;
        self.chosen = true;
        Ok(())
    }
    pub fn request(&self, artifact: &Artifact) -> Option<Artifact> {
        let mut request = artifact.clone();
        request.variables.retain(|v| self.paths.contains(&v.path));
        if request.variables.is_empty() || request.variables.len() > self.limit() {
            None
        } else {
            Some(request)
        }
    }
    pub fn show(&mut self, ui: &mut eframe::egui::Ui, variables: &[Variable], program: &str, target: u64) {
        eframe::egui::CollapsingHeader::new(crate::i18n::tr("Velg Watch-variabler"))
            .default_open(true)
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.button(crate::i18n::tr("Lagre Watch-liste …")).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Watch TOML", &["toml"])
                            .set_file_name("watch.toml")
                            .save_file()
                        {
                            self.message = match self
                                .encode()
                                .and_then(|text| crate::project_backup::write(&path, &text))
                            {
                                Ok(()) => crate::i18n::tr("Watch-liste lagret.").into(),
                                Err(e) => e,
                            };
                        }
                    }
                    if ui.button(crate::i18n::tr("Åpne Watch-liste …")).clicked() {
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("Watch TOML", &["toml"])
                            .pick_file()
                        {
                            let result = std::fs::File::open(path)
                                .map_err(|e| e.to_string())
                                .and_then(|file| {
                                    use std::io::Read;
                                    let mut text = String::new();
                                    file.take(64 * 1024 + 1)
                                        .read_to_string(&mut text)
                                        .map_err(|e| e.to_string())?;
                                    self.decode(&text)
                                });
                            self.message = match result {
                                Ok(()) => crate::i18n::tr("Watch-liste åpnet.").into(),
                                Err(e) => e,
                            };
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        crate::theme::field(&mut self.search)
                            .hint_text(crate::theme::hint(crate::i18n::tr("Søk etter variabel eller type …"))),
                    );
                    if ui.button(crate::i18n::tr("Tøm utvalg")).clicked() {
                        self.paths.clear();
                        self.chosen = true;
                    }
                    if ui.button(format!("{} {}", crate::i18n::tr("Velg de første"), self.limit())).clicked() {
                        self.reset(variables);
                    }
                    ui.label(format!("{} / {}", self.paths.len(), self.limit()));
                });
                if !self.chosen && variables.len() > self.paths.len() {
                    crate::theme::note(ui, crate::i18n::format(
                        "The program has {} variables, and the runtime reads {} at a time. Search for the others and tick them.",
                        &[&variables.len().to_string(), &self.limit().to_string()],
                    ));
                }
                let missing: Vec<_> = self
                    .paths
                    .iter()
                    .filter(|path| !variables.iter().any(|v| &v.path == *path))
                    .cloned()
                    .collect();
                for path in missing {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(
                            crate::theme::warning(),
                            format!("{path} — {}", crate::i18n::tr("Finnes ikke i dette bygget")),
                        );
                        if ui.small_button(crate::i18n::tr("Fjern")).clicked() {
                            self.paths.remove(&path);
                            self.chosen = true;
                        }
                    });
                }
                if !self.message.is_empty() {
                    crate::theme::note(ui, &self.message);
                }
                let search = self.search.to_lowercase();
                eframe::egui::ScrollArea::vertical()
                    .id_salt("watch-selection")
                    .max_height(160.)
                    .show(ui, |ui| {
                        for variable in variables.iter().filter(|v| {
                            search.is_empty()
                                || v.path.to_lowercase().contains(&search)
                                || v.kind.to_lowercase().contains(&search)
                        }) {
                            let mut selected = self.paths.contains(&variable.path);
                            let response = ui
                                .add_enabled(
                                    selected || self.paths.len() < self.limit(),
                                    eframe::egui::Checkbox::new(
                                        &mut selected,
                                        format!("{} : {}", variable.path, variable.kind),
                                    ),
                                );
                            let changed=response.changed();
                            let mut response=response.interact(eframe::egui::Sense::click_and_drag());
                            if changed {response.mark_changed();}
                            response.dnd_set_drag_payload(crate::watch_trend::Signal{path:variable.path.clone(),kind:variable.kind.clone(),program:program.into(),target});
                            if response.changed() {
                                self.chosen = true;
                                if selected {
                                    self.paths.insert(variable.path.clone());
                                } else {
                                    self.paths.remove(&variable.path);
                                }
                            }
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn variable(path: String) -> Variable {
        Variable { address: None, array: 0, element: 0, path, kind: "BOOL".into(), size: 1 }
    }
    /// The user's report of 28 December: Watch lacked variables until programs were opened.
    #[test]
    fn the_list_fills_up_when_the_runtime_tells_what_it_reads() {
        let mut variables: Vec<_> = (0..428).map(|i| variable(format!("MAIN.V{i:03}"))).collect();
        let mut selection = Selection::default();
        selection.rebuild(&variables);
        assert_eq!(selection.paths.len(), 64, "not connected yet");
        selection.set_limit(512, &variables);
        assert_eq!(selection.paths.len(), 428);
        // A new build: what came is there, what went is not.
        variables.remove(0);
        variables.push(variable("MAIN.New".into()));
        selection.rebuild(&variables);
        assert_eq!(selection.paths.len(), 428);
        assert!(selection.paths.contains("MAIN.New") && !selection.paths.contains("MAIN.V000"));
        // The user's own choice stays as it is.
        selection.paths = ["MAIN.V001".to_owned(), "MAIN.Gone".to_owned()].into();
        selection.chosen = true;
        selection.set_limit(256, &variables);
        selection.rebuild(&variables);
        assert_eq!(selection.paths.len(), 2);
    }
    #[test]
    fn program_signals_come_before_the_members_of_a_large_fb_instance() {
        // A master FB with 600 internal elements declared before the FBD signals.
        let mut variables: Vec<_> = (0..600)
            .map(|i| variable(format!("POU_1.N1_B4_Block_4_Instance.JobReply[{i}]")))
            .collect();
        variables.extend((5..12).map(|i| variable(format!("POU_1.N1_B{i}_Block_{i}"))));
        variables.push(variable("Global".into()));
        let mut selection = Selection { limit: 512, ..Selection::default() };
        selection.reset(&variables);
        assert_eq!(selection.paths.len(), 512);
        assert!(selection.paths.contains("POU_1.N1_B11_Block_11") && selection.paths.contains("Global"));

        // A list that is already full of members still makes room for the online signals.
        selection.paths = variables.iter().take(512).map(|v| v.path.clone()).collect();
        selection.paths.pop_last();
        selection.paths.insert("MAIN.Chosen".into());
        selection.include_online(&variables, "POU_1.", &[]);
        assert_eq!(selection.paths.len(), 512);
        assert!((5..12).all(|i| selection.paths.contains(&format!("POU_1.N1_B{i}_Block_{i}"))));
        assert!(selection.paths.contains("Global") && selection.paths.contains("MAIN.Chosen"));
        // A member the editor shows (a Ladder box's output) is read, and does not give way.
        variables.push(variable("POU_1.ProcerionLdState_N1_Block.Lamp".into()));
        selection.include_online(&variables, "POU_1.", &["ProcerionLdState_N1_Block.Lamp".into()]);
        assert!(selection.paths.contains("POU_1.ProcerionLdState_N1_Block.Lamp"));
        selection.include_online(&variables, "POU_1.", &["ProcerionLdState_N1_Block.Lamp".into()]);
        assert!(selection.paths.contains("POU_1.ProcerionLdState_N1_Block.Lamp"));
        assert_eq!(selection.paths.len(), 512);
    }
    #[test]
    fn list_roundtrip_preserves_names_and_rejects_invalid_input_without_changes() {
        let mut selection = Selection::default();
        selection.paths.insert("MAIN.Timer.Q".into());
        let text = selection.encode().unwrap();
        let mut restored = Selection::default();
        restored.decode(&text).unwrap();
        restored.rebuild(&[]);
        assert_eq!(restored.paths, selection.paths);
        assert!(restored.decode("version = 2\nvariables = []").is_err());
        assert!(restored.decode("version = 1\nvariables = [\"\"]").is_err());
        assert!(restored.decode(&"x".repeat(65537)).is_err());
        assert_eq!(restored.paths, selection.paths);
        restored.decode("version = 1\nvariables = []").unwrap();
        restored.rebuild(&[]);
        assert!(restored.paths.is_empty());
    }
    #[test]
    fn selection_can_read_beyond_first_batch_without_changing_addresses() {
        let variables: Vec<_> = (0..80)
            .map(|i| Variable {
                address: None,
                array: 0,
                element: i,
                path: format!("MAIN.V{i}"),
                kind: "BOOL".into(),
                size: 1,
            })
            .collect();
        let artifact = Artifact {
            runtime_io: None,
            task: crate::task::Settings::default(),
            source: String::new(),
            zip: String::new(),
            sha256: String::new(),
            md5: "test-id".into(),
            variables,
            log: String::new(),
            target: None,
            retained: None,
            services: Vec::new(),
        };
        let mut selection = Selection::default();
        selection.reset(&artifact.variables);
        assert_eq!(selection.request(&artifact).unwrap().variables.len(), 64);
        selection.paths.clear();
        selection.paths.insert("MAIN.V79".into());
        selection.chosen = true;
        let request = selection.request(&artifact).unwrap();
        assert_eq!(request.variables[0].element, 79);
        assert_eq!(request.md5, "test-id");
        assert_eq!(artifact.variables.len(), 80);
        let mut rebuilt = artifact.clone();
        rebuilt.md5 = "new-build".into();
        rebuilt.variables[79].element = 123;
        selection.rebuild(&rebuilt.variables);
        let request = selection.request(&rebuilt).unwrap();
        assert_eq!(request.variables.len(), 1);
        assert_eq!(request.variables[0].element, 123);
        assert_eq!(request.md5, "new-build");
        selection.paths = artifact.variables.iter().map(|v| v.path.clone()).collect();
        assert!(selection.request(&artifact).is_none());
        selection.paths.clear();
        assert!(selection.request(&artifact).is_none());
    }
    #[test]
    fn draggable_watch_checkbox_still_updates_selection_on_click() {
        use eframe::egui;
        let ctx=egui::Context::default();let mut selection=Selection::default();
        let variables=vec![Variable{address:None,path:"OnlySignal".into(),kind:"BOOL".into(),array:0,element:0,size:1}];
        let mut frame=|events:Vec<egui::Event>|ctx.run(egui::RawInput{screen_rect:Some(egui::Rect::from_min_size(egui::Pos2::ZERO,egui::vec2(900.,600.))),events,..Default::default()},|ctx|{egui::CentralPanel::default().show(ctx,|ui|selection.show(ui,&variables,"build",1));});
        let output=frame(Vec::new());
        let target=output.shapes.iter().find_map(|shape|match &shape.shape{egui::Shape::Text(text) if text.galley.job.text.contains("OnlySignal")=>Some(text.pos+text.galley.size()*0.5),_=>None}).expect("variable checkbox is visible");
        let _=frame(vec![egui::Event::PointerMoved(target),egui::Event::PointerButton{pos:target,button:egui::PointerButton::Primary,pressed:true,modifiers:egui::Modifiers::NONE}]);
        let _=frame(vec![egui::Event::PointerMoved(target),egui::Event::PointerButton{pos:target,button:egui::PointerButton::Primary,pressed:false,modifiers:egui::Modifiers::NONE}]);
        assert!(selection.paths.contains("OnlySignal"));
    }

}
