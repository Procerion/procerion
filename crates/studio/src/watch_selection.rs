//! The variables the user watches, and what an open program needs for its online values.
use crate::build::{Artifact, Variable};
use std::collections::BTreeSet;
/// Watch's list: only what the user put in it (0.999.370). It is saved with the project.
#[derive(Default)]
pub struct Selection {
    pub paths: BTreeSet<String>,
    /// How many variables the connected runtime reads at once (its `max_symbols`, at most
    /// 512); 0 until a runtime is connected, which means 512.
    pub limit: usize,
    message: String,
}
/// The most variables a list holds.
pub const MAX: usize = 512;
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
/// What an open program needs for its online values, for one program instance (`prefix` =
/// `"<INSTANCE>."`, upper case): first the instance's own variables, the members the editor
/// shows (`extra`, relative to the instance, such as the output of a function block box in
/// Ladder) and the globals; then the members of global structures and of the FB instances inside it.
pub fn online_reads(variables: &[Variable], prefix: &str, extra: &[String], global: &dyn Fn(&str) -> bool) -> (Vec<String>, Vec<String>) {
    let extra: BTreeSet<String> = extra.iter().map(|path| path.to_ascii_uppercase()).collect();
    let (mut own, mut globals, mut members) = (Vec::new(), Vec::new(), Vec::new());
    for path in variables.iter().map(|v| &v.path) {
        if !path.contains('.') {
            globals.push(path.clone());
            continue;
        }
        let upper = path.to_ascii_uppercase();
        match upper.strip_prefix(prefix) {
            Some(rest) if !rest.contains('.') || extra.contains(rest) => own.push(path.clone()),
            Some(_) => members.push(path.clone()),
            None if global(path) => members.push(path.clone()),
            None => {}
        }
    }
    own.append(&mut globals);
    members.sort_by_key(|path| depth(path));
    (own, members)
}
impl Selection {
    /// The most variables Watch may hold.
    pub fn limit(&self) -> usize {
        if self.limit == 0 { MAX } else { self.limit.min(MAX) }
    }
    /// How many more the list has room for.
    pub fn room(&self) -> usize {
        self.limit().saturating_sub(self.paths.len())
    }
    /// Adds variables; none of them when they do not all fit.
    pub fn add(&mut self, paths: impl IntoIterator<Item = String>) -> Result<(), String> {
        let new: BTreeSet<String> = paths.into_iter().filter(|p| !self.paths.contains(p)).collect();
        if new.len() > self.room() {
            return Err(crate::i18n::format(
                "Watch has room for {} more variables, and these are {}. Remove some first.",
                &[&self.room().to_string(), &new.len().to_string()],
            ));
        }
        self.paths.extend(new);
        Ok(())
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
    /// The list's menu: save and open it as a file, and empty it.
    pub fn menu(&mut self, ui: &mut eframe::egui::Ui) {
        if ui.add_enabled(!self.paths.is_empty(), eframe::egui::Button::new(crate::i18n::tr("Lagre Watch-liste …"))).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter("Watch TOML", &["toml"]).set_file_name("watch.toml").save_file() {
                self.message = match self.encode().and_then(|text| crate::project_backup::write(&path, &text)) {
                    Ok(()) => crate::i18n::tr("Watch-liste lagret.").into(),
                    Err(e) => e,
                };
            }
        }
        if ui.button(crate::i18n::tr("Åpne Watch-liste …")).clicked() {
            procerion_ui::menu::close(ui);
            if let Some(path) = rfd::FileDialog::new().add_filter("Watch TOML", &["toml"]).pick_file() {
                let result = std::fs::File::open(path).map_err(|e| e.to_string()).and_then(|file| {
                    use std::io::Read;
                    let mut text = String::new();
                    file.take(64 * 1024 + 1).read_to_string(&mut text).map_err(|e| e.to_string())?;
                    self.decode(&text)
                });
                self.message = match result {
                    Ok(()) => crate::i18n::tr("Watch-liste åpnet.").into(),
                    Err(e) => e,
                };
            }
        }
        ui.separator();
        if ui.add_enabled(!self.paths.is_empty(), eframe::egui::Button::new(crate::i18n::tr("Tøm utvalg"))).clicked() {
            self.paths.clear();
            procerion_ui::menu::close(ui);
        }
    }
    pub fn message(&self) -> &str {
        &self.message
    }
    pub fn say(&mut self, message: impl Into<String>) {
        self.message = message.into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn variable(path: String) -> Variable {
        Variable { address: None, array: 0, element: 0, path, kind: "BOOL".into(), size: 1 }
    }
    #[test]
    fn the_list_holds_what_was_added_and_no_more_than_the_runtime_reads() {
        let mut selection = Selection::default();
        assert_eq!((selection.paths.len(), selection.limit()), (0, 512), "empty until the user adds something");
        selection.limit = 3;
        selection.add(["A".to_owned(), "B".to_owned()]).unwrap();
        selection.add(["B".to_owned(), "C".to_owned()]).unwrap();
        assert_eq!(selection.room(), 0);
        assert!(selection.add(["C".to_owned(), "D".to_owned()]).is_err());
        assert_eq!(selection.paths.len(), 3, "all or none");
    }
    #[test]
    fn an_open_program_needs_its_own_signals_before_the_members_of_a_large_fb_instance() {
        // A master FB with 600 internal elements declared before the FBD signals.
        let mut variables: Vec<_> = (0..600)
            .map(|i| variable(format!("POU_1.N1_B4_Block_4_Instance.JobReply[{i}]")))
            .collect();
        variables.extend((5..12).map(|i| variable(format!("POU_1.N1_B{i}_Block_{i}"))));
        variables.push(variable("Global".into()));
        // An open program needs its own signals first, then the globals; the members come after,
        // except one the editor shows (a Ladder box's output). Other programs are left out.
        variables.push(variable("POU_1.ProcerionLdState_N1_Block.Lamp".into()));
        variables.push(variable("MAIN.Other".into()));
        let (first, members) = online_reads(&variables, "POU_1.", &["ProcerionLdState_N1_Block.Lamp".into()], &|path| path.starts_with("Power."));
        assert_eq!(first.len(), 9);
        assert!((5..12).all(|i| first.contains(&format!("POU_1.N1_B{i}_Block_{i}"))));
        assert!(first.contains(&"POU_1.ProcerionLdState_N1_Block.Lamp".to_owned()));
        assert_eq!(first.last().unwrap(), "Global");
        assert_eq!(members.len(), 600);
    }
    #[test]
    fn list_roundtrip_preserves_names_and_rejects_invalid_input_without_changes() {
        let mut selection = Selection::default();
        selection.paths.insert("MAIN.Timer.Q".into());
        let text = selection.encode().unwrap();
        let mut restored = Selection::default();
        restored.decode(&text).unwrap();
        assert_eq!(restored.paths, selection.paths);
        assert!(restored.decode("version = 2\nvariables = []").is_err());
        assert!(restored.decode("version = 1\nvariables = [\"\"]").is_err());
        assert!(restored.decode(&"x".repeat(65537)).is_err());
        assert_eq!(restored.paths, selection.paths);
        restored.decode("version = 1\nvariables = []").unwrap();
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
        let mut selection = Selection { limit: 64, ..Default::default() };
        selection.paths.insert("MAIN.V79".into());
        let request = selection.request(&artifact).unwrap();
        assert_eq!(request.variables[0].element, 79);
        assert_eq!(request.md5, "test-id");
        assert_eq!(artifact.variables.len(), 80);
        let mut rebuilt = artifact.clone();
        rebuilt.md5 = "new-build".into();
        rebuilt.variables[79].element = 123;
        let request = selection.request(&rebuilt).unwrap();
        assert_eq!(request.variables.len(), 1);
        assert_eq!(request.variables[0].element, 123);
        assert_eq!(request.md5, "new-build");
        selection.paths = artifact.variables.iter().map(|v| v.path.clone()).collect();
        assert!(selection.request(&artifact).is_none());
        selection.paths.clear();
        assert!(selection.request(&artifact).is_none());
    }
}
