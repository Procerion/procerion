//! Data-only project recipes. Asset paths stay inside each template directory.
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, Path, PathBuf},
};

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default = "default_order")]
    pub order: i32,
    #[serde(default)]
    pub cover_image: Option<String>,
    /// Shown in the slideshow of the start window, in this order (Studio 0.999.264).
    #[serde(default)]
    pub featured: Option<u32>,
    #[serde(default)]
    pub main: Option<String>,
    /// A whole project (a `.procerion` file) the template opens as a new, unsaved project,
    /// with everything a project holds: devices, programs, tasks, visualizations, alarms,
    /// recipes and traces (Studio 0.999.207). Not together with main, hardware, libraries
    /// or steps.
    #[serde(default)]
    pub project: Option<String>,
    /// What the template holds, as short lines for its card (at most 12).
    #[serde(default)]
    pub highlights: Vec<String>,
    #[serde(default)]
    pub hardware: Vec<Hardware>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// Libraries of Studio's library catalogue the template uses, added to each controller as
    /// library references with their lock when the project is made (Studio 0.999.311).
    #[serde(default)]
    pub catalog: Vec<CatalogLibrary>,
    /// Project tools the new project starts with, as `<package>/<tool>` (Studio 0.999.321):
    /// they show in the project tree and set themselves up the first time they open.
    #[serde(default)]
    pub tools: Vec<String>,
    /// The template's texts per language, from `translations.toml` beside template.toml (Studio
    /// 0.999.277). A file of its own, because an older Studio refuses unknown fields in
    /// template.toml; what a language leaves out stays as written above.
    #[serde(skip)]
    pub i18n: BTreeMap<String, TemplateText>,
}
/// A library of the library catalogue, by its id and exact version.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct CatalogLibrary {
    pub id: String,
    pub version: String,
}
/// At most this many catalogue libraries in one template.
pub const MAX_CATALOG_LIBRARIES: usize = 16;
/// A template's texts in one language. Steps go by their order, hardware and libraries by id.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateText {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    /// All the highlights, in place of the plain ones.
    #[serde(default)]
    pub highlights: Vec<String>,
    #[serde(default)]
    pub steps: Vec<StepText>,
    #[serde(default)]
    pub hardware: BTreeMap<String, HardwareText>,
    #[serde(default)]
    pub libraries: BTreeMap<String, LibraryText>,
}
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepText {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HardwareText {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub approach: Option<String>,
    #[serde(default)]
    pub limitations: Option<String>,
}
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LibraryText {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
}
/// The file beside template.toml with the template's texts per language: `[nb]`, `[[nb.steps]]`,
/// `[nb.hardware.<id>]`, `[nb.libraries.<id>]`.
pub const TEXTS_FILE: &str = "translations.toml";
pub fn parse_texts(text: &str) -> Result<BTreeMap<String, TemplateText>, String> {
    toml::from_str(text).map_err(|e| e.to_string())
}
/// A text of `language`, when it is there and not empty.
fn local(text: Option<&String>) -> Option<&str> {
    text.map(String::as_str).filter(|s| !s.trim().is_empty())
}
impl Manifest {
    fn texts(&self, language: &str) -> Option<&TemplateText> {
        self.i18n.get(language)
    }
    pub fn name_in(&self, language: &str) -> &str {
        self.texts(language).and_then(|t| local(t.name.as_ref())).unwrap_or(&self.name)
    }
    pub fn description_in(&self, language: &str) -> &str {
        self.texts(language).and_then(|t| local(t.description.as_ref())).unwrap_or(&self.description)
    }
    /// The category in `language`: the template's own text, else Studio's translation of the
    /// plain category (the built-in categories have rows in the catalog).
    pub fn category_in(&self, language: &str) -> &str {
        self.texts(language)
            .and_then(|t| local(t.category.as_ref()))
            .unwrap_or_else(|| crate::i18n::tr(self.category.trim()))
    }
    pub fn highlights_in(&self, language: &str) -> &[String] {
        match self.texts(language) {
            Some(texts) if !texts.highlights.is_empty() => &texts.highlights,
            _ => &self.highlights,
        }
    }
    /// The title and description of step `index`.
    pub fn step_in(&self, index: usize, language: &str) -> (&str, &str) {
        let step = &self.steps[index];
        let local_step = self.texts(language).and_then(|t| t.steps.get(index));
        (
            local_step.and_then(|s| local(s.title.as_ref())).unwrap_or(&step.title),
            local_step.and_then(|s| local(s.description.as_ref())).unwrap_or(&step.description),
        )
    }
    fn hardware_text(&self, hardware: &Hardware, language: &str) -> Option<&HardwareText> {
        self.texts(language).and_then(|t| t.hardware.get(&hardware.id))
    }
    pub fn hardware_name<'a>(&'a self, hardware: &'a Hardware, language: &str) -> &'a str {
        self.hardware_text(hardware, language).and_then(|t| local(t.name.as_ref())).unwrap_or(&hardware.name)
    }
    pub fn hardware_approach<'a>(&'a self, hardware: &'a Hardware, language: &str) -> &'a str {
        self.hardware_text(hardware, language).and_then(|t| local(t.approach.as_ref())).unwrap_or(&hardware.approach)
    }
    pub fn hardware_limitations<'a>(&'a self, hardware: &'a Hardware, language: &str) -> &'a str {
        self.hardware_text(hardware, language).and_then(|t| local(t.limitations.as_ref())).unwrap_or(&hardware.limitations)
    }
    fn library_text(&self, library: &Library, language: &str) -> Option<&LibraryText> {
        self.texts(language).and_then(|t| t.libraries.get(&library.id))
    }
    pub fn library_name<'a>(&'a self, library: &'a Library, language: &str) -> &'a str {
        self.library_text(library, language).and_then(|t| local(t.name.as_ref())).unwrap_or(&library.name)
    }
    pub fn library_description<'a>(&'a self, library: &'a Library, language: &str) -> &'a str {
        self.library_text(library, language).and_then(|t| local(t.description.as_ref())).unwrap_or(&library.description)
    }
    /// Whether `search` (lower case) is in a text of the template, plain or in `language`.
    pub fn matches(&self, search: &str, language: &str) -> bool {
        let found = |text: &str| text.to_lowercase().contains(search);
        [&self.name, &self.description, &self.category].iter().any(|t| found(t))
            || [self.name_in(language), self.description_in(language), self.category_in(language)].into_iter().any(found)
            || self.highlights.iter().chain(self.highlights_in(language)).any(|t| found(t))
    }
    /// The texts per language are within bounds and name only steps, hardware and libraries
    /// the template has.
    fn check_texts(&self) -> Result<(), String> {
        if self.i18n.len() > 16 {
            return Err("At most 16 languages in a template".into());
        }
        for (code, texts) in &self.i18n {
            let fail = |what: &str| Err(format!("Template texts for {code}: {what}"));
            if !(2..=5).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_lowercase() || b == b'-') {
                return fail("the language code must be like nb or pt-br");
            }
            let long = |text: &Option<String>| text.as_ref().is_some_and(|t| t.chars().count() > 2000);
            if long(&texts.name) || long(&texts.description) || long(&texts.category) {
                return fail("a text is longer than 2000 characters");
            }
            if texts.highlights.len() > 12 || texts.highlights.iter().any(|line| line.chars().count() > 160) {
                return fail("at most 12 highlights of at most 160 characters each");
            }
            if texts.steps.len() > self.steps.len() {
                return fail("more steps than the template has");
            }
            if texts.steps.iter().any(|s| long(&s.title) || long(&s.description))
                || texts.hardware.values().any(|h| long(&h.name) || long(&h.approach) || long(&h.limitations))
                || texts.libraries.values().any(|l| long(&l.name) || long(&l.description))
            {
                return fail("a text is longer than 2000 characters");
            }
            if let Some(id) = texts.hardware.keys().find(|id| !self.hardware.iter().any(|h| &&h.id == id)) {
                return fail(&format!("no hardware {id}"));
            }
            if let Some(id) = texts.libraries.keys().find(|id| !self.libraries.iter().any(|l| &&l.id == id)) {
                return fail(&format!("no library {id}"));
            }
        }
        Ok(())
    }
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hardware {
    pub id: String,
    pub name: String,
    pub package: String,
    pub model: String,
    #[serde(default)]
    pub modbus_config: Option<String>,
    #[serde(default)]
    pub main: Option<String>,
    #[serde(default)]
    pub approach: String,
    #[serde(default)]
    pub limitations: String,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub required: bool,
}
fn default_order() -> i32 {
    1000
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(default)]
    pub selected: bool,
    #[serde(default)]
    pub required: bool,
    pub sources: Vec<Source>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub name: String,
    pub kind: crate::objects::Kind,
    pub file: String,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub title: String,
    pub description: String,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub hardware: Vec<String>,
    #[serde(default)]
    pub libraries: Vec<String>,
}
/// Where a template comes from (Studio 0.999.208): delivered with Studio, or from the
/// user's own template folder (saved there, or installed from a template package).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    #[default]
    BuiltIn,
    User,
}
#[derive(Clone)]
pub struct Template {
    pub root: PathBuf,
    pub manifest: Manifest,
    pub origin: Origin,
}
#[derive(Clone)]
pub struct Choices {
    pub hardware: BTreeSet<String>,
    pub libraries: BTreeSet<String>,
}
impl Choices {
    pub fn defaults(manifest: &Manifest) -> Self {
        Self {
            hardware: manifest
                .hardware
                .iter()
                .filter(|h| h.selected || h.required)
                .map(|h| h.id.clone())
                .collect(),
            libraries: manifest
                .libraries
                .iter()
                .filter(|l| l.selected || l.required)
                .map(|l| l.id.clone())
                .collect(),
        }
    }
}
pub struct Prepared {
    /// The template's project file, opened instead of the parts below.
    pub project: Option<PathBuf>,
    /// Project tools to start with (`<package>/<tool>`), without data.
    pub tools: Vec<String>,
    pub runtime_io: std::collections::BTreeMap<String, crate::runtime_io::Config>,
    pub name: String,
    pub main: String,
    pub device_main: std::collections::BTreeMap<String, String>,
    pub hardware: Vec<crate::add_device::DeviceSelection>,
    pub objects: Vec<crate::objects::Object>,
    /// Catalogue libraries to add to each controller of the new project.
    pub catalog: Vec<CatalogLibrary>,
}
fn bounded_text(path: &Path) -> Result<String, String> {
    if std::fs::metadata(path).map_err(|e| e.to_string())?.len() > 1024 * 1024 {
        return Err("Template resource exceeds 1 MiB".into());
    }
    std::fs::read_to_string(path).map_err(|e| e.to_string())
}
impl Template {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut manifest: Manifest = toml::from_str(&bounded_text(path)?).map_err(|e| e.to_string())?;
        let texts = path.with_file_name(TEXTS_FILE);
        if texts.is_file() {
            manifest.i18n = parse_texts(&bounded_text(&texts)?).map_err(|e| format!("{TEXTS_FILE}: {e}"))?;
        }
        let template = Self {
            root: path
                .parent()
                .ok_or("Missing template directory")?
                .canonicalize()
                .map_err(|e| e.to_string())?,
            manifest,
            origin: Origin::BuiltIn,
        };
        template.validate()?;
        Ok(template)
    }
    pub fn asset(&self, relative: &str) -> Result<PathBuf, String> {
        let path = Path::new(relative);
        if relative.is_empty()
            || relative.contains(['\\', ':'])
            || path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(format!(
                "Template asset must be a relative path: {relative}"
            ));
        }
        let resolved = self
            .root
            .join(path)
            .canonicalize()
            .map_err(|e| format!("{relative}: {e}"))?;
        if !resolved.starts_with(&self.root) || !resolved.is_file() {
            return Err(format!("Asset escapes template directory: {relative}"));
        }
        Ok(resolved)
    }
    pub fn modbus_recipe(
        &self,
        hardware: &Hardware,
    ) -> Result<Option<crate::runtime_io::Config>, String> {
        let Some(path) = &hardware.modbus_config else {
            return Ok(None);
        };
        crate::runtime_io::Config::import(bounded_text(&self.asset(path)?)?).map(Some)
    }
    fn validate(&self) -> Result<(), String> {
        let m = &self.manifest;
        if m.schema_version != 1
            || m.id.is_empty()
            || m.name.trim().is_empty()
            || m.hardware.len() > 16
            || m.libraries.len() > 32
            || m.steps.len() > 16
            || m.highlights.len() > 12
            || m.highlights.iter().any(|line| line.chars().count() > 160)
        {
            return Err("Unsupported or oversized template".into());
        }
        m.check_texts()?;
        let mut ids = BTreeSet::new();
        for id in m
            .hardware
            .iter()
            .map(|h| &h.id)
            .chain(m.libraries.iter().map(|l| &l.id))
        {
            if id.is_empty() || !ids.insert(id) {
                return Err("Template resource IDs must be unique".into());
            }
        }
        if let Some(project) = &m.project {
            if m.main.is_some() || !m.hardware.is_empty() || !m.libraries.is_empty() || !m.steps.is_empty() || !m.tools.is_empty() || !m.catalog.is_empty() {
                return Err("A template with a project has no main, hardware, libraries, catalog, steps or tools".into());
            }
            let path = self.asset(project)?;
            if !project.ends_with(".procerion") {
                return Err(format!("Template project must be a .procerion file: {project}"));
            }
            if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > plc_studio::visu_project::MAX_PROJECT_BYTES {
                return Err("Template project is too large".into());
            }
        }
        if let Some(main) = &m.main {
            self.asset(main)?;
        }
        for hardware in &m.hardware {
            self.modbus_recipe(hardware)?;
            if let Some(main) = &hardware.main {
                self.asset(main)?;
            }
        }
        let mut names = Vec::new();
        for library in &m.libraries {
            if library.sources.is_empty()
                || library.sources.len() > 64
                || library.version.is_empty()
            {
                return Err("Library needs a version and 1–64 ST sources".into());
            }
            for source in &library.sources {
                crate::add_device::valid_name(&source.name, &names).map_err(str::to_owned)?;
                if source.name.eq_ignore_ascii_case("Main") {
                    return Err("Main is reserved for the entry program".into());
                }
                names.push(source.name.clone());
                self.asset(&source.file)?;
            }
        }
        if m.catalog.len() > MAX_CATALOG_LIBRARIES {
            return Err(format!("A template uses at most {MAX_CATALOG_LIBRARIES} catalogue libraries"));
        }
        for (index, library) in m.catalog.iter().enumerate() {
            let id_ok = !library.id.is_empty() && library.id.len() <= 128
                && library.id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
            let version_ok = !library.version.is_empty() && library.version.len() <= 32
                && library.version.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
            if !id_ok || !version_ok {
                return Err(format!("Catalogue library needs an id and a version such as 1.2.0: {}", library.id));
            }
            if m.catalog[..index].iter().any(|other| other.id == library.id) {
                return Err(format!("Catalogue library listed twice: {}", library.id));
            }
        }
        let mut tools = BTreeMap::new();
        for key in &m.tools {
            tools.insert(key.clone(), toml::Value::Table(Default::default()));
        }
        if tools.len() != m.tools.len() {
            return Err("A project tool is listed twice".into());
        }
        crate::project_tools::validate(&tools)?;
        for step in &m.steps {
            if step.title.trim().is_empty()
                || step
                    .hardware
                    .iter()
                    .any(|id| !m.hardware.iter().any(|h| &h.id == id))
                || step
                    .libraries
                    .iter()
                    .any(|id| !m.libraries.iter().any(|l| &l.id == id))
            {
                return Err("Wizard step references an unknown resource".into());
            }
        }
        // Pictures are optional decoration; missing pictures must not block a valid recipe.
        Ok(())
    }
    pub fn target_error(
        &self,
        choices: &Choices,
        name: &str,
        model: &plc_catalog::DeviceModel,
    ) -> Option<String> {
        if !model.editor.language("st") {
            return Some(format!("{name}: this profile does not declare ST support."));
        }
        self.manifest.libraries.iter()
            .filter(|library| choices.libraries.contains(&library.id))
            .flat_map(|library| &library.sources)
            .find(|source| !model.editor.object(source.kind.capability()))
            .map(|source| format!("{name}: this profile does not support the object type for {}.", source.name))
    }

    pub fn prepare(
        &self,
        choices: &Choices,
        models: &[plc_catalog::AvailableModel],
    ) -> Result<Prepared, String> {
        self.validate()?;
        let m = &self.manifest;
        if let Some(project) = &m.project {
            return Ok(Prepared {
                project: Some(self.asset(project)?),
                tools: Vec::new(),
                runtime_io: Default::default(),
                name: m.name.clone(),
                main: String::new(),
                device_main: Default::default(),
                hardware: Vec::new(),
                objects: Vec::new(),
                catalog: Vec::new(),
            });
        }
        if choices
            .hardware
            .iter()
            .any(|id| !m.hardware.iter().any(|h| &h.id == id))
            || choices
                .libraries
                .iter()
                .any(|id| !m.libraries.iter().any(|l| &l.id == id))
        {
            return Err("Unknown template selection".into());
        }
        if m.hardware
            .iter()
            .any(|h| h.required && !choices.hardware.contains(&h.id))
            || m.libraries
                .iter()
                .any(|l| l.required && !choices.libraries.contains(&l.id))
        {
            return Err("Required template resources cannot be removed".into());
        }
        let main = m
            .main
            .as_ref()
            .map(|p| self.asset(p).and_then(|p| bounded_text(&p)))
            .transpose()?
            .unwrap_or_default();
        let mut hardware = Vec::new();
        let mut device_main = std::collections::BTreeMap::new();
        let mut runtime_io = std::collections::BTreeMap::new();
        let mut names = Vec::new();
        for h in m
            .hardware
            .iter()
            .filter(|h| choices.hardware.contains(&h.id))
        {
            crate::add_device::valid_name(&h.name, &names).map_err(str::to_owned)?;
            names.push(h.name.clone());
            let entry = models
                .iter()
                .find(|entry| entry.package.id == h.package && entry.model.id == h.model)
                .ok_or_else(|| {
                    format!(
                        "Install hardware package {} with model {} first",
                        h.package, h.model
                    )
                })?
                .clone();
            if let Some(path) = &h.main {
                device_main.insert(h.name.clone(), bounded_text(&self.asset(path)?)?);
            }
            if let Some(config) = self.modbus_recipe(h)? {
                if !entry.package.runtime_io("modbus") {
                    return Err(format!(
                        "Template Modbus configuration needs a package that declares runtime Modbus; {} does not.",
                        h.package
                    ));
                }
                runtime_io.insert(h.name.clone(), config);
            }
            hardware.push(crate::add_device::DeviceSelection {
                name: h.name.clone(),
                entry,
            });
        }
        let mut objects = Vec::new();
        let mut total_bytes = if hardware.is_empty() {
            main.len()
        } else {
            hardware.iter().map(|device| device_main.get(&device.name).unwrap_or(&main).len()).sum()
        };
        if total_bytes > 8 * 1024 * 1024 {
            return Err("Template project exceeds the source or object limit".into());
        }
        for library in m
            .libraries
            .iter()
            .filter(|l| choices.libraries.contains(&l.id))
        {
            for source in &library.sources {
                let text = bounded_text(&self.asset(&source.file)?)?;
                // Copy source snapshots to each controller; offline recipes use local POUs.
                for owner in if hardware.is_empty() {
                    vec![None]
                } else {
                    (1..=hardware.len() as u64).map(Some).collect()
                } {
                    total_bytes += text.len();
                    if total_bytes > 8 * 1024 * 1024 || objects.len() >= 2048 {
                        return Err("Template project exceeds the source or object limit".into());
                    }
                    let mut object = crate::objects::Object::new(
                        owner,
                        source.name.clone(),
                        source.kind,
                        crate::objects::Language::St,
                        "BOOL",
                    );
                    object.source = text.clone();
                    objects.push(object);
                }
            }
        }
        for selection in &hardware {
            if let Some(error) = self.target_error(choices, &selection.name, &selection.entry.model) {
                return Err(error);
            }
        }
        Ok(Prepared {
            project: None,
            tools: m.tools.clone(),
            runtime_io,
            name: m.name.clone(),
            main,
            device_main,
            hardware,
            objects,
            catalog: m.catalog.clone(),
        })
    }
}
pub fn discover(root: &Path) -> (Vec<Template>, Vec<String>) { discover_progress(root,|_,_|{}) }
/// The templates of several folders, the built-in ones first: a template whose id is
/// already found is left out with an error, and a user folder that does not exist yet is
/// simply empty.
pub fn discover_all(roots: &[(PathBuf, Origin)], mut progress: impl FnMut(usize, usize)) -> (Vec<Template>, Vec<String>) {
    let mut templates: Vec<Template> = Vec::new();
    let mut errors = Vec::new();
    for (root, origin) in roots {
        if *origin == Origin::User && !root.is_dir() {
            continue;
        }
        let (found, mut more) = discover_progress(root, &mut progress);
        errors.append(&mut more);
        for mut template in found {
            template.origin = *origin;
            if templates.iter().any(|t| t.manifest.id == template.manifest.id) {
                errors.push(format!("Duplicate template: {}", template.root.display()));
            } else {
                templates.push(template);
            }
        }
    }
    templates.sort_by_key(|template| template.manifest.order);
    (templates, errors)
}
pub fn discover_progress(root: &Path, mut progress:impl FnMut(usize,usize)) -> (Vec<Template>, Vec<String>) {
    let mut templates = Vec::new();
    let mut errors = Vec::new();
    match std::fs::read_dir(root) {
        Ok(entries) => {
            let mut paths: Vec<_> = entries
                .filter_map(Result::ok)
                .map(|e| e.path().join("template.toml"))
                .filter(|p| p.is_file())
                .collect();
            paths.sort();
            let total=paths.len().min(128);progress(0,total);
            for (index,path) in paths.into_iter().take(128).enumerate() {
                match Template::load(&path) {
                    Ok(template)
                        if !templates
                            .iter()
                            .any(|t: &Template| t.manifest.id == template.manifest.id) =>
                    {
                        templates.push(template)
                    }
                    Ok(_) => errors.push(format!("Duplicate template: {}", path.display())),
                    Err(error) => errors.push(format!("{}: {error}", path.display())),
                }
                progress(index+1,total);
            }
        }
        Err(error) => errors.push(format!("{}: {error}", root.display())),
    }
    templates.sort_by_key(|template| template.manifest.order);
    (templates, errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixtures() -> Vec<Template> {
        let (templates, errors) =
            discover(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"));
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(templates.len(), 14);
        templates
    }
    fn fixture(id: &str) -> Template {
        fixtures()
            .into_iter()
            .find(|t| t.manifest.id == id)
            .unwrap()
    }
    /// Test template with a Modbus recipe; the shipped templates have none.
    fn modbus_fixture() -> Template {
        Template::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/fixtures/modbus-source/template.toml"),
        )
        .unwrap()
    }
    #[test]
    fn a_template_adds_its_catalogue_libraries_with_their_locks() {
        let template = Template::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/14-energy-metering/template.toml"),
        )
        .unwrap();
        let prepared = template.prepare(&Choices::defaults(&template.manifest), &models()).unwrap();
        assert_eq!(prepared.catalog.len(), 6);
        assert!(prepared.objects.is_empty());
        let mut studio = crate::Studio::new();
        studio.apply_project_template(prepared);
        assert_eq!(studio.instances.len(), 1);
        let owner = Some(studio.instances[0].id);
        let used: std::collections::BTreeSet<_> = studio
            .objects
            .iter()
            .filter(|o| o.owner == owner)
            .filter_map(|o| o.library.as_ref().map(|l| (l.id.clone(), l.version.clone())))
            .collect();
        for library in &template.manifest.catalog {
            assert!(used.contains(&(library.id.clone(), library.version.clone())), "{}", library.id);
        }
        for name in ["FB_SERIAL_PORT", "FB_HAN_DECODE", "FB_MBUS_METERS", "FB_MODBUS_POLL", "MB_TO_REAL", "FB_EV_POWER_ALLOCATION", "FB_VESTEL_EVC04"] {
            assert!(studio.objects.iter().any(|o| o.owner == owner && o.name == name), "{name}");
        }
        assert!(studio.source.contains("FB_MODBUS_POLL") || studio.instances[0].main.contains("FB_MODBUS_POLL"));
        assert!(!studio.project_message.contains("not in the library catalogue"), "{}", studio.project_message);

        let mut broken = template.clone();
        broken.manifest.catalog[0].version = "9.9.9".into();
        let mut studio = crate::Studio::new();
        studio.apply_project_template(broken.prepare(&Choices::defaults(&broken.manifest), &models()).unwrap());
        assert!(studio.project_message.contains("9.9.9"), "{}", studio.project_message);
        assert_eq!(studio.instances.len(), 1);

        broken.manifest.catalog[1].id = broken.manifest.catalog[0].id.clone();
        assert!(broken.validate().unwrap_err().contains("twice"));
        broken.manifest.catalog[1].version = "1.x".into();
        assert!(broken.validate().is_err());
    }
    fn models() -> Vec<plc_catalog::AvailableModel> {
        plc_catalog::RuntimeCatalog::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        )
        .models()
    }
    #[test]
    fn the_cnc_template_starts_the_project_with_the_cnc_tool() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let template = Template::load(&root.join("templates/05-cnc/template.toml")).unwrap();
        let mut choices = Choices::defaults(&template.manifest);
        let offline = template.prepare(&choices, &[]).unwrap();
        assert!(offline.device_main.is_empty());
        assert!(!offline.main.contains("CncServiceReady"));
        assert_eq!(offline.tools, ["org.procerion.cnc/cnc"]);

        choices.hardware.insert("controller".into());
        let mut models = plc_catalog::RuntimeCatalog::discover(&root.join("packages")).models();
        let target = template.prepare(&choices, &models).unwrap();
        assert!(target.device_main["OpenPLC"].contains("CncServiceReady : BOOL := FALSE"));
        let mut studio = crate::Studio::new();
        studio.apply_project_template(target);
        assert!(studio.source.contains("CycleStartRequested"));
        assert!(studio.project_info.as_ref().unwrap().tools.contains_key("org.procerion.cnc/cnc"));

        let profile = models.iter_mut().find(|entry| entry.model.id == "openplc-v4").unwrap();
        profile.model.editor.objects.clear();
        assert!(template.prepare(&choices, &models).err().unwrap().contains("FB_OperationRequest"));
    }

    #[test]
    fn illustrated_application_recipes_work_offline_and_with_an_installed_target() {
        let templates = fixtures();
        let applications: Vec<_> = templates
            .iter()
            .filter(|t| t.manifest.cover_image.is_some() && t.manifest.project.is_none())
            .collect();
        assert_eq!(applications.len(), 6);
        let models = models();
        for template in applications {
            let choices = Choices::defaults(&template.manifest);
            let offline = template.prepare(&choices, &[]).unwrap();
            assert!(offline.hardware.is_empty());
            assert_eq!(offline.objects.len(), 1);
            assert_eq!(offline.objects[0].owner, None);
            assert!(offline
                .main
                .contains(&format!("Demo : {}", offline.objects[0].name)));
            assert!(offline.main.contains("Demo("));
            let mut online_choices = choices;
            online_choices.hardware.insert("controller".into());
            online_choices.libraries.insert("core".into());
            let with_target = template.prepare(&online_choices, &models).unwrap();
            assert_eq!(with_target.hardware.len(), 1);
            assert_eq!(with_target.objects.len(), 2);
            assert!(with_target
                .objects
                .iter()
                .all(|object| object.owner == Some(1)));
            let image = image::ImageReader::open(
                template
                    .asset(template.manifest.cover_image.as_deref().unwrap())
                    .unwrap(),
            )
            .unwrap();
            let (width, height) = image.into_dimensions().unwrap();
            assert!(width > 0 && height > 0 && width <= 4096 && height <= 4096);
        }
    }
    #[test]
    fn empty_recipe_has_no_wizard_and_no_hidden_program_or_libraries() {
        let template = fixture("org.procerion.empty");
        assert!(template.manifest.steps.is_empty());
        let prepared = template
            .prepare(&Choices::defaults(&template.manifest), &[])
            .unwrap();
        assert!(
            prepared.main.is_empty() && prepared.objects.is_empty() && prepared.hardware.is_empty()
        );
    }
    #[test]
    fn the_procerion_runtime_starter_targets_our_own_runtime_and_applications_offer_it() {
        let template = fixture("org.procerion.runtime-starter");
        let prepared = template.prepare(&Choices::defaults(&template.manifest), &models()).unwrap();
        assert_eq!(prepared.hardware.len(), 1);
        assert_eq!(prepared.hardware[0].entry.model.id, "procerion-runtime");
        assert!(prepared.objects.iter().all(|object| object.owner == Some(1)));
        // Procerion Runtime is listed before OpenPLC in the catalog.
        let order = |id: &str| fixture(id).manifest.order;
        assert!(order("org.procerion.runtime-starter") < order("org.procerion.openplc-starter"));
        for id in ["org.procerion.hvac-starter", "org.procerion.building-starter", "org.procerion.cnc-starter"] {
            let template = fixture(id);
            let mut choices = Choices::defaults(&template.manifest);
            choices.hardware.insert("procerion".into());
            let prepared = template.prepare(&choices, &models()).unwrap();
            assert_eq!(prepared.hardware.len(), 1, "{id}");
            assert_eq!(prepared.hardware[0].entry.model.id, "procerion-runtime", "{id}");
        }
    }
    #[test]
    fn installed_openplc_recipe_copies_selected_sources_to_the_controller() {
        let template = fixture("org.procerion.openplc-starter");
        let mut choices = Choices::defaults(&template.manifest);
        choices.libraries.remove("counter");
        let prepared = template.prepare(&choices, &models()).unwrap();
        assert_eq!(prepared.hardware.len(), 1);
        assert_eq!(prepared.objects.len(), 1);
        assert_eq!(prepared.objects[0].owner, Some(1));
        assert!(prepared.objects[0]
            .source
            .contains("FUNCTION_BLOCK FB_Permit"));
        assert!(prepared.main.contains("PROGRAM Main"));
        assert_eq!(prepared.hardware[0].entry.model.id, "openplc-v4");
    }
    #[test]
    fn missing_hardware_and_required_library_are_actionable_errors() {
        let template = fixture("org.procerion.openplc-starter");
        let choices = Choices::defaults(&template.manifest);
        assert!(template
            .prepare(&choices, &[])
            .err()
            .unwrap()
            .contains("Install hardware package"));
        let template = fixture("org.procerion.hvac-starter");
        let mut choices = Choices::defaults(&template.manifest);
        choices.libraries.remove("application");
        assert!(template
            .prepare(&choices, &[])
            .err()
            .unwrap()
            .contains("Required"));
    }
    #[test]
    fn asset_paths_cannot_leave_the_template_folder() {
        let template = fixture("org.procerion.st-starter");
        for path in [
            "../Main.st",
            "/Main.st",
            "C:/Main.st",
            "..\\Main.st",
            "./Main.st",
            "",
        ] {
            assert!(template.asset(path).is_err(), "{path}");
        }
        assert!(template
            .asset("Main.st")
            .unwrap()
            .starts_with(&template.root));
    }
    #[test]
    fn invalid_steps_ids_and_object_names_are_rejected() {
        let mut template = fixture("org.procerion.st-starter");
        template.manifest.steps.push(Step {
            title: "Bad".into(),
            description: String::new(),
            image: None,
            hardware: vec!["missing".into()],
            libraries: Vec::new(),
        });
        assert!(template.validate().is_err());
        template.manifest.steps.clear();
        template.manifest.libraries[0].sources[0].name = "Main".into();
        assert!(template.validate().is_err());
        template.manifest.libraries[0].sources[0].name = "Valid".into();
        template.manifest.schema_version = 99;
        assert!(template.validate().is_err());
    }
    #[test]
    fn modbus_template_creates_a_disabled_source_bound_to_the_correct_device() {
        let template = modbus_fixture();
        let prepared = template
            .prepare(&Choices::defaults(&template.manifest), &models())
            .unwrap();
        assert_eq!(prepared.objects.len(), 1);
        assert_eq!(
            prepared.main,
            include_str!("../tests/fixtures/modbus-source/Main.st")
        );
        assert_eq!(
            prepared.objects[0].source,
            include_str!("../tests/fixtures/modbus-source/FB_LINK_WATCH.st")
        );
        let config = prepared.runtime_io.get("SourcePLC").unwrap().clone();
        assert!(!config.enabled);
        assert_eq!(config.first_dint_range(), Some((100, 11)));
        let mut checked = config.clone();
        checked.enabled = true;
        checked
            .validate_source(&format!(
                "{}\n{}",
                prepared.objects[0].source, prepared.main
            ))
            .unwrap();
        let mut studio = crate::Studio::new();
        studio.apply_project_template(prepared);
        assert_eq!(studio.active_device, Some(1));
        assert_eq!(
            studio.instances[0].runtime.runtime_io.as_ref(),
            Some(&config)
        );
        assert_eq!(studio.instances[0].runtime.task.interval_ms, 100);
        let snapshot = studio.project_text().unwrap();
        assert!(snapshot.contains("%ID100"));
        assert!(snapshot.contains("enabled = false"));
    }
    #[test]
    fn previewed_modbus_recipe_matches_created_draft_and_optional_absence() {
        let template = modbus_fixture();
        let config = template
            .modbus_recipe(&template.manifest.hardware[0])
            .unwrap()
            .unwrap();
        let prepared = template
            .prepare(&Choices::defaults(&template.manifest), &models())
            .unwrap();
        assert_eq!(prepared.runtime_io.get("SourcePLC"), Some(&config));
        assert!(!config.enabled);
        let mut hardware = template.manifest.hardware[0].clone();
        hardware.modbus_config = None;
        assert!(template.modbus_recipe(&hardware).unwrap().is_none());
        hardware.modbus_config = Some("Main.st".into());
        assert!(template.modbus_recipe(&hardware).is_err());
    }
    #[test]
    fn template_modbus_assets_reject_traversal_and_other_target_families() {
        let mut template = modbus_fixture();
        template.manifest.hardware[0].modbus_config = Some("../modbus_master.json".into());
        assert!(template.validate().is_err());
        template.manifest.hardware[0].modbus_config = Some("modbus_master.json".into());
        template.validate().unwrap();
        let mut models = models();
        for model in &mut models {
            model.package.build = None;
        }
        let Err(error) = template.prepare(&Choices::defaults(&template.manifest), &models) else {
            panic!("Modbus recipe accepted without runtime Modbus support");
        };
        assert!(error.contains("runtime Modbus"), "{error}");
    }
    #[test]
    fn creation_resets_old_state_and_preserves_sources_in_project_snapshot() {
        let template = fixture("org.procerion.openplc-starter");
        let prepared = template
            .prepare(&Choices::defaults(&template.manifest), &models())
            .unwrap();
        let mut studio = crate::Studio::new();
        studio.source = "PROGRAM Old END_PROGRAM".into();
        studio.pending_template = Some(prepared);
        studio.pending_new = true;
        assert!(studio.has_unsaved_changes());
        // Queueing does not replace old edits before the existing save/discard guard.
        assert!(studio.source.contains("Old"));
        studio.finish_project_change();
        assert!(!studio.start.visible);
        assert!(studio.source.contains("Lamp := Enable"));
        assert_eq!(studio.active_device, Some(1));
        assert_eq!(studio.objects.len(), 2);
        assert!(studio.has_unsaved_changes());
        let snapshot = studio.project_text().unwrap();
        let parsed: toml::Value = toml::from_str(&snapshot).unwrap();
        assert_eq!(
            parsed["devices"][0]["package"].as_str(),
            Some("org.procerion.openplc")
        );
        assert!(parsed["objects"][1]["source"]
            .as_str()
            .unwrap()
            .contains("Previous := Pulse"));
        assert!(studio.pending_template.is_none());
    }

    fn manifest_with(texts: &str) -> Manifest {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/04-hvac/template.toml");
        let mut manifest: Manifest = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        manifest.i18n = parse_texts(texts).unwrap();
        manifest
    }

    #[test]
    fn a_template_gives_its_texts_in_the_language_and_falls_back_to_the_plain_ones() {
        let m = manifest_with(
            r#"
[nb]
name = "VVS"

[[nb.steps]]
title = "Mål"

[nb.libraries.core]
name = "Grunnlag"
"#,
        );
        assert!(m.check_texts().is_ok());
        assert_eq!(m.name_in("nb"), "VVS");
        assert_eq!(m.name_in("de"), "HVAC");
        assert_eq!(m.description_in("nb"), m.description);
        assert_eq!(m.step_in(0, "nb").0, "Mål");
        assert_eq!(m.step_in(0, "nb").1, m.steps[0].description);
        assert_eq!(m.step_in(1, "nb").0, "Application libraries");
        let core = m.libraries.iter().find(|l| l.id == "core").unwrap();
        assert_eq!(m.library_name(core, "nb"), "Grunnlag");
        assert_eq!(m.library_description(core, "nb"), core.description);
        assert!(m.matches("vvs", "nb"));
        assert!(m.matches("hvac", "nb"));
        assert!(!m.matches("vvs", "de"));
    }

    #[test]
    fn texts_for_steps_hardware_or_libraries_the_template_lacks_are_refused() {
        for texts in [
            "[nb.hardware.pump]\nname = \"Pumpe\"\n",
            "[nb.libraries.none]\nname = \"X\"\n",
            "[[nb.steps]]\n[[nb.steps]]\n[[nb.steps]]\n",
            "[NB]\nname = \"X\"\n",
            "[norwegian]\nname = \"X\"\n",
        ] {
            assert!(manifest_with(texts).check_texts().is_err(), "{texts}");
        }
        assert!(parse_texts("[nb]\ntitle = \"X\"\n").is_err());
    }

    /// An older Studio refuses unknown fields in template.toml, so the texts must stay in a
    /// file of their own that it does not read.
    #[test]
    fn the_texts_stay_out_of_the_template_file_so_older_studios_still_read_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates");
        for entry in std::fs::read_dir(root).unwrap() {
            let file = entry.unwrap().path().join("template.toml");
            if file.is_file() {
                let text = std::fs::read_to_string(&file).unwrap();
                assert!(!text.contains("i18n"), "{}", file.display());
            }
        }
    }

    #[test]
    fn every_shipped_template_has_its_texts_in_norwegian_german_and_french() {
        for template in fixtures() {
            let m = &template.manifest;
            for language in ["nb", "de", "fr"] {
                let texts = m.i18n.get(language).unwrap_or_else(|| panic!("{} {language}", m.id));
                assert!(texts.name.is_some() && texts.description.is_some(), "{} {language}", m.id);
                assert_eq!(texts.steps.len(), m.steps.len(), "{} {language}", m.id);
                assert_eq!(texts.highlights.len(), m.highlights.len(), "{} {language}", m.id);
                assert_eq!(texts.hardware.len(), m.hardware.len(), "{} {language}", m.id);
                assert_eq!(texts.libraries.len(), m.libraries.len(), "{} {language}", m.id);
            }
        }
    }
}
