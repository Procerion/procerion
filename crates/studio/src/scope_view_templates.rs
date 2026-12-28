//! Views of the scope as files (Studio 0.999.361): a view an engineer has put together, with its
//! panels, analyses and settings, is saved as a template (`.pscopeview`, JSON) in the user's own
//! folder, where the menu for a new view finds it, and can be given to others. It holds the names
//! of the variables it was made with; used elsewhere, each is found again by its path, or by its
//! name when only one variable has it, and the rest are chosen by hand.
use crate::i18n::tr;
use crate::scope_views::{own_panel, split, Use};
use plc_runtime_client::analysis::{Field, Layout};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const EXTENSION: &str = "pscopeview";
const FORMAT: u32 = 1;
const MAX_BYTES: u64 = 256 * 1024;
/// The most templates read from the folder.
const MAX_FILES: usize = 200;
pub const MAX_NAME: usize = 40;
pub const MAX_FIELD: usize = 40;
pub const MAX_HINT: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Template {
    pub format: u32,
    pub name: String,
    /// The group in the menu; without an id only its name says which.
    #[serde(default)]
    pub field: Field,
    /// One of `analysis::ICONS`.
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    pub layout: Layout,
    #[serde(default)]
    pub analyses: Vec<Use>,
}

impl Template {
    pub fn new(name: &str, field: Field, icon: &str, hint: &str) -> Self {
        Self { format: FORMAT, name: name.trim().into(), field, icon: icon.into(), hint: hint.trim().into(), ..Default::default() }
    }

    /// Whether it can be shown and saved.
    pub fn check(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(tr("The view template is made by a newer Studio.").into());
        }
        let text = |text: &str, most: usize| text.chars().count() <= most && !text.chars().any(char::is_control);
        if self.name.trim().is_empty() || !text(&self.name, MAX_NAME) || !text(&self.field.name, MAX_FIELD) || !text(&self.hint, MAX_HINT) {
            return Err(tr("The template has a name of 1 to 40 characters, a field of at most 40 and a description of at most 200, each on one line.").into());
        }
        let known = |panel: &str| match split(panel) {
            Some((tool, _)) => self.analyses.iter().any(|u| u.tool == tool),
            None => own_panel(panel),
        };
        let sound = self.layout.check().is_ok()
            && !self.layout.all().is_empty()
            && self.layout.all().into_iter().all(known)
            && self.analyses.len() <= 16
            && self.seconds.is_none_or(|s| s.is_finite() && s > 0.);
        sound.then_some(()).ok_or_else(|| tr("The view template is not whole, or has panels this Studio does not know.").into())
    }

    /// The file's name: the template's, without what a file name cannot have.
    pub fn file_name(&self) -> String {
        let plain: String = self.name.trim().chars().map(|c| if c.is_control() || r#"\/:*?"<>|."#.contains(c) { '-' } else { c }).collect();
        format!("{plain}.{EXTENSION}")
    }
}

/// The user's folder of view templates: `PROCERION_SCOPE_VIEWS`, else Documents/Procerion/Scope
/// views in the home folder. Tests have one only when the variable says so.
pub fn folder() -> Option<PathBuf> {
    if let Some(folder) = std::env::var_os("PROCERION_SCOPE_VIEWS").filter(|f| !f.is_empty()) {
        return Some(folder.into());
    }
    if cfg!(test) {
        return None;
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Documents").join("Procerion").join("Scope views"))
}

pub fn read(path: &Path) -> Result<Template, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > MAX_BYTES {
        return Err(tr("The file is too large for a view template.").into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let template: Template = serde_json::from_str(&text).map_err(|e| crate::i18n::format("This is not a view template: {}", &[&e.to_string()]))?;
    template.check()?;
    Ok(template)
}

/// The templates in `folder` by name; a file that cannot be read is left out.
pub fn list(folder: &Path) -> Vec<Template> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path());
    let mut found: Vec<Template> =
        files.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))).take(MAX_FILES).filter_map(|p| read(&p).ok()).collect();
    found.sort_by_key(|t| t.name.to_lowercase());
    found
}

/// Writes `template` to its file in `folder`, over the one that has its name.
pub fn save(folder: &Path, template: &Template) -> Result<PathBuf, String> {
    template.check()?;
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(template.file_name());
    let part = path.with_extension("part");
    let text = serde_json::to_string_pretty(template).map_err(|e| e.to_string())?;
    std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, &path)).map_err(|e| e.to_string())?;
    Ok(path)
}

/// The variable that stands for `wanted` among `known`: the one with its path, or the only one
/// with the last part of its name.
pub fn counterpart<'a>(wanted: &str, known: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    if let Some(same) = known.clone().find(|p| p.eq_ignore_ascii_case(wanted)) {
        return Some(same);
    }
    let last = |path: &str| path.rsplit('.').next().unwrap_or(path).to_ascii_lowercase();
    let name = last(wanted);
    let mut alike = known.filter(|p| last(p) == name);
    let first = alike.next()?;
    alike.all(|p| p == first).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template() -> Template {
        let inputs = [("pv".to_owned(), "MAIN.Ahu1.T_SA".to_owned())].into();
        Template {
            seconds: Some(300.),
            layout: Layout::stacked(0.6, Layout::tabs(["org.example.x/loop:response"]), Layout::tabs(["scope.time"])),
            analyses: vec![Use { tool: "org.example.x/loop".into(), inputs, settings: [("tolerance".to_owned(), "0.2".to_owned())].into() }],
            ..Template::new("Supply air: loop", Field { id: String::new(), name: "Ventilation".into() }, "fan", "")
        }
    }

    #[test]
    fn a_template_goes_through_its_file_and_replaces_its_own() {
        let folder = std::env::temp_dir().join(format!("procerion-scope-views-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(list(&folder).is_empty(), "no folder yet");
        let mut one = template();
        let path = save(&folder, &one).unwrap();
        assert_eq!(path.file_name().unwrap(), "Supply air- loop.pscopeview");
        assert_eq!(read(&path).unwrap(), one);
        one.hint = "The supply air".into();
        save(&folder, &one).unwrap();
        std::fs::write(folder.join("broken.pscopeview"), "{").unwrap();
        assert_eq!(list(&folder), [one]);
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_template_studio_cannot_show_is_refused() {
        let with = |change: fn(&mut Template)| {
            let mut t = template();
            change(&mut t);
            t.check()
        };
        with(|_| {}).unwrap();
        assert!(with(|t| t.format = 2).is_err());
        assert!(with(|t| t.name = " ".into()).is_err());
        assert!(with(|t| t.hint = "two\nlines".into()).is_err());
        assert!(with(|t| t.analyses.clear()).is_err(), "a panel without its analysis");
        assert!(with(|t| t.layout = Layout::tabs(["scope.hologram"])).is_err());
        assert!(with(|t| t.layout = Layout::default()).is_err());
    }

    #[test]
    fn a_variable_is_found_by_its_path_or_its_only_name() {
        let known = ["Main_1.T_SA", "Main_1.T_EA", "Pid1.Out", "Pid2.Out"];
        let find = |wanted: &str| counterpart(wanted, known.iter().copied());
        assert_eq!(find("MAIN.Ahu1.T_SA"), Some("Main_1.T_SA"));
        assert_eq!(find("PID2.OUT"), Some("Pid2.Out"));
        assert_eq!(find("Pid7.Out"), None, "two have the name");
        assert_eq!(find("T_OA"), None);
    }
}
