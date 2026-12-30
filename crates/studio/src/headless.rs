//! Studio without its window (Studio 0.999.376): one project file, opened, read, changed, checked,
//! built and tested through the same code as the window. The command line (`cli.rs`) stands on
//! it, so what it says about a project is what Studio says.
//!
//! Every answer is JSON. A change is saved at once, and never over a file that something else has
//! written since it was read. Nothing here talks to a PLC.
use crate::build_diagnostics::Diagnostic;
use crate::cross_reference::Place;
use crate::task::{Call, Task};
use crate::{engineering, objects, project_templates, Studio};
use eframe::egui;
use plc_runtime_client::engineering::{Body, Change, Item};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long the language service may take for one analysis.
const ANALYSIS: Duration = Duration::from_secs(90);
/// The most of a build log a failed build's answer carries.
const LOG_CHARS: usize = 6000;

pub struct Session {
    pub(crate) studio: Studio,
    pub(crate) path: PathBuf,
    /// The file as it was read or last saved here.
    seen: Vec<u8>,
    ctx: egui::Context,
    /// The variables of the last build here, with their types.
    pub(crate) built: Option<Vec<(String, String)>>,
    /// The program of the last simulation, used again while it is the same.
    pub(crate) simulated: Option<crate::headless_run::Program>,
}

/// The templates `new` can start from.
pub fn templates() -> Value {
    let (templates, problems) =
        project_templates::discover_all(&crate::user_templates::roots(), |_, _| {});
    let language = crate::i18n::code();
    json!({
        "templates": templates.iter().map(|t| json!({
            "id": t.manifest.id,
            "name": t.manifest.name_in(language),
            "category": t.manifest.category_in(language),
            "description": t.manifest.description_in(language),
            "hardware": t.manifest.hardware.iter().map(|h| json!({
                "id": h.id, "name": t.manifest.hardware_name(h, language), "model": h.model,
                "chosen": h.selected || h.required,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "problems": problems,
    })
}

/// The PLCs and devices `add-device` can add.
pub fn devices() -> Value {
    let language = crate::i18n::code();
    json!({
        "devices": crate::packages::discover().models().iter().map(|m| json!({
            "model": m.model.id,
            "name": m.model.name_in(language),
            "package": m.package.id,
            "programmable": m.package.programmable(),
        })).collect::<Vec<_>>(),
    })
}

/// The libraries `add-library` can add.
pub fn libraries() -> Value {
    let base = crate::start_screen::catalogue_base();
    json!({
        "libraries": crate::library_view::bundled_packages(&base).iter().map(|p| json!({
            "id": p.manifest.id,
            "name": p.manifest.name,
            "version": p.manifest.version,
            "description": p.manifest.description,
            "exports": p.manifest.exports.iter().map(|e| e.name.clone()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

impl Session {
    /// A new project file from a template. An existing file is never written over.
    /// `hardware` names the template's hardware to take; none takes what the template has chosen.
    pub fn create(
        path: &Path,
        template: &str,
        name: Option<&str>,
        hardware: Option<&str>,
    ) -> Result<Self, String> {
        if path.exists() {
            return Err(format!("{} exists already.", path.display()));
        }
        let mut studio = Studio::new();
        let (templates, _) =
            project_templates::discover_all(&crate::user_templates::roots(), |_, _| {});
        let found = templates
            .iter()
            .find(|t| t.manifest.id.eq_ignore_ascii_case(template))
            .ok_or_else(|| {
                format!("There is no template {template}. The command templates lists them.")
            })?;
        let mut choices = project_templates::Choices::defaults(&found.manifest);
        if let Some(hardware) = hardware {
            choices.hardware = hardware.split(',').map(|id| id.trim().to_owned()).collect();
            if found.manifest.project.is_some() {
                return Err(format!(
                    "The template {template} is a whole project; its hardware is not chosen."
                ));
            }
            let unknown = |id: &&String| !found.manifest.hardware.iter().any(|h| &h.id == *id);
            if let Some(unknown) = choices.hardware.iter().find(unknown) {
                return Err(format!(
                    "The template {template} has no hardware {unknown}."
                ));
            }
        }
        let prepared = found.prepare(&choices, &studio.runtimes.models())?;
        let whole = prepared.project.is_some();
        // The project replaces the example Studio starts with.
        studio.source.clear();
        studio.apply_project_template(prepared);
        if whole && studio.project_info.is_none() {
            return Err(studio.project_message);
        }
        let name = name.map(str::to_owned).unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });
        let info = studio
            .project_info
            .get_or_insert_with(|| crate::project_info::Information::new(name.clone()));
        info.name = name;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
        let mut session = Self {
            studio,
            path: path.to_owned(),
            seen: Vec::new(),
            ctx: egui::Context::default(),
            built: None,
            simulated: None,
        };
        session.studio.project_path = Some(path.to_owned());
        session.write_file()?;
        Ok(session)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let seen = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut studio = Studio::new();
        #[cfg(test)]
        {
            let packages = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packages");
            studio.runtimes = plc_catalog::RuntimeCatalog::discover(Path::new(packages));
        }
        if !studio.load_project(path) {
            return Err(studio.project_message);
        }
        Ok(Self {
            studio,
            path: path.to_owned(),
            seen,
            ctx: egui::Context::default(),
            built: None,
            simulated: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn for_test(studio: Studio, path: &Path) -> Self {
        let seen = std::fs::read(path).unwrap_or_default();
        Self {
            studio,
            path: path.to_owned(),
            seen,
            ctx: egui::Context::default(),
            built: None,
            simulated: None,
        }
    }

    /// Whether something else has written the file since it was read or saved here.
    pub fn stale(&self) -> bool {
        std::fs::read(&self.path).unwrap_or_default() != self.seen
    }

    pub fn save(&mut self) -> Result<(), String> {
        if self.stale() {
            return Err(format!(
                "{} was changed by another program after it was read; nothing was saved.",
                self.path.display()
            ));
        }
        self.write_file()
    }

    fn write_file(&mut self) -> Result<(), String> {
        // The rows of alarm lists and recipe lists follow their setups, as in the window.
        self.studio.sync_device_settings();
        if !self.studio.save_project(false) {
            return Err(self.studio.project_message.clone());
        }
        self.seen = std::fs::read(&self.path).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The programmable device by name or number; the only one when none is named.
    pub(crate) fn device(&self, name: Option<&str>) -> Result<u64, String> {
        let all: Vec<_> = self
            .studio
            .instances
            .iter()
            .filter(|d| d.entry.package.programmable())
            .collect();
        let names = || {
            all.iter()
                .map(|d| d.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        };
        match name {
            Some(name) => all
                .iter()
                .find(|d| d.name.eq_ignore_ascii_case(name) || d.id.to_string() == name)
                .map(|d| d.id)
                .ok_or_else(|| {
                    format!("There is no PLC {name} in the project. It has: {}", names())
                }),
            None => match all.as_slice() {
                [one] => Ok(one.id),
                [] => Err("The project has no PLC. Add one with add-device, for example procerion-runtime.".into()),
                _ => Err(format!("The project has several PLCs; choose one with --device: {}", names())),
            },
        }
    }

    /// Makes the device the one the checks and builds are of, with what its diagrams need.
    pub(crate) fn select(&mut self, device: u64) {
        self.studio.select_device(Some(device));
        self.studio.active = crate::Tab::Main;
        self.studio.sync_device_settings();
        let until = Instant::now() + ANALYSIS;
        loop {
            self.studio.update_project_fbs(&self.ctx);
            if !self.studio.project_fbs.client.busy || Instant::now() > until {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The item with this id (`object:1:Pump`) or name (`Main`, `Pump`, `Motor.Run`).
    pub(crate) fn item(&self, name: &str, device: Option<&str>) -> Result<Item, String> {
        let items = self.studio.engineering_items();
        if let Some(found) = items.iter().find(|i| i.id == name) {
            return Ok(found.clone());
        }
        let device = device.map(|d| self.device(Some(d))).transpose()?;
        let mut found: Vec<_> = items
            .into_iter()
            .filter(|i| {
                i.name.eq_ignore_ascii_case(name)
                    && (device.is_none() || i.device == device)
                    && i.kind != "io"
            })
            .collect();
        match found.len() {
            0 => Err(format!(
                "There is no {name} in the project. The command list shows what it has.{}",
                self.waiting_program()
                    .map(|w| format!(" {w}"))
                    .unwrap_or_default()
            )),
            1 => Ok(found.remove(0)),
            _ => Err(format!(
                "{name} is in several places; use the id: {}",
                found
                    .iter()
                    .map(|i| i.id.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        }
    }

    /// A program without a PLC can be neither listed nor built; the first PLC gets it.
    fn waiting_program(&self) -> Option<String> {
        let studio = &self.studio;
        let objects = studio.objects.iter().filter(|o| o.owner.is_none()).count();
        let main = !studio.main_source(None).trim().is_empty();
        let none = !studio
            .instances
            .iter()
            .any(|d| d.entry.package.programmable());
        (none && (main || objects > 0)).then(|| {
            format!(
                "The project has no PLC yet. The program in it ({}{objects} other items) goes to the first PLC: use add_device, and it is listed.",
                if main { "Main and " } else { "" }
            )
        })
    }

    pub fn info(&self) -> Value {
        let mut answer = self.about();
        if let Some(waiting) = self.waiting_program() {
            answer["note"] = json!(waiting);
        }
        answer
    }

    fn about(&self) -> Value {
        let studio = &self.studio;
        json!({
            "name": studio.project_name(),
            "file": self.path.display().to_string(),
            "devices": studio.instances.iter().map(|d| {
                let mut libraries: Vec<_> = studio.objects.iter()
                    .filter(|o| o.owner == Some(d.id))
                    .filter_map(|o| o.library.as_ref())
                    .map(|l| format!("{} {}", l.id, l.version))
                    .collect();
                libraries.sort();
                libraries.dedup();
                json!({
                    "id": d.id,
                    "name": d.name,
                    "package": d.entry.package.id,
                    "model": d.entry.model.id,
                    "programmable": d.entry.package.programmable(),
                    "tasks": task_list(&d.runtime.task),
                    "libraries": libraries,
                })
            }).collect::<Vec<_>>(),
            "visualizations": studio.visualization_list().iter().map(|v| v.name.clone()).collect::<Vec<_>>(),
            "tests": studio.tests().iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
            "items": studio.engineering_items().len(),
        })
    }

    pub fn list(&self) -> Value {
        let mut answer = json!({ "items": self.studio.engineering_items() });
        if let Some(waiting) = self.waiting_program() {
            answer["note"] = json!(waiting);
        }
        answer
    }

    /// The content of an item: ST (what a diagram builds to), I/O channels or settings.
    pub fn read(&self, name: &str, device: Option<&str>) -> Result<Value, String> {
        let item = self.item(name, device)?;
        let content = match self.studio.engineering_body(&item.id) {
            Some(Body::Text(text)) => ("text", json!(text)),
            Some(Body::Io(rows)) => ("io", json!(rows)),
            Some(Body::Settings(settings)) => ("settings", json!(settings)),
            None => return Err(format!("{name} could not be read.")),
        };
        let mut answer = json!({ "item": item });
        answer[content.0] = content.1;
        Ok(answer)
    }

    /// New ST for an item. With `hash` only when the item still is what was read.
    pub fn write(
        &mut self,
        name: &str,
        device: Option<&str>,
        text: &str,
        hash: Option<&str>,
    ) -> Result<Value, String> {
        let item = self.item(name, device)?;
        let text = text.replace("\r\n", "\n");
        let change = Change::SetText {
            hash: hash.unwrap_or(&item.hash).to_owned(),
            item: item.id.clone(),
            text: text.clone(),
        };
        if let Some(problem) = self.studio.change_problem(&change) {
            return Err(problem);
        }
        self.studio.set_engineering_text(&item.id, text);
        self.save()?;
        Ok(json!({ "item": self.item(&item.id, None)? }))
    }

    /// A new object in ST; a method or property under `parent`.
    #[allow(clippy::too_many_arguments)]
    pub fn add(
        &mut self,
        kind: &str,
        name: &str,
        device: Option<&str>,
        parent: Option<&str>,
        returns: Option<&str>,
        text: Option<&str>,
    ) -> Result<Value, String> {
        let device = self.device(device)?;
        let member = match kind {
            "method" => Some(objects::Kind::Method),
            "property" => Some(objects::Kind::Property),
            _ => None,
        };
        let id = if let Some(member) = member {
            let parent = parent.ok_or("A method or property needs --parent.")?;
            let index = self.studio.add_member(
                Some(device),
                parent,
                member,
                name,
                returns.unwrap_or(if kind == "method" { "" } else { "BOOL" }),
            )?;
            engineering::object_id(&self.studio.objects[index]).unwrap_or_default()
        } else {
            let known = engineering::kind_of(kind).ok_or_else(|| {
                format!("{kind} is not a kind of object: program, function_block, function, gvl, dut, interface, class, method or property.")
            })?;
            let text = match text {
                Some(text) => text.replace("\r\n", "\n"),
                None => {
                    objects::Object::new(
                        Some(device),
                        name.into(),
                        known,
                        objects::Language::St,
                        returns.unwrap_or("BOOL"),
                    )
                    .source
                }
            };
            let change = Change::AddObject {
                device,
                kind: kind.into(),
                name: name.into(),
                text: text.clone(),
            };
            if let Some(problem) = self.studio.change_problem(&change) {
                return Err(problem);
            }
            self.studio
                .add_engineering_object(device, known, name, text)
        };
        if let (Some(_), Some(text)) = (member, text) {
            let hash = self.item(&id, None)?.hash;
            let change = Change::SetText {
                item: id.clone(),
                hash,
                text: text.replace("\r\n", "\n"),
            };
            if let Some(problem) = self.studio.change_problem(&change) {
                return Err(problem);
            }
            self.studio
                .set_engineering_text(&id, text.replace("\r\n", "\n"));
        }
        self.save()?;
        Ok(json!({ "item": self.item(&id, None)? }))
    }

    /// The object's place in the project; Main and the rest are not objects.
    pub(crate) fn object(&self, name: &str, device: Option<&str>) -> Result<(Item, usize), String> {
        let item = self.item(name, device)?;
        let index = self
            .studio
            .engineering_object(&item.id)
            .ok_or_else(|| format!("{name} is not an object that can be renamed or removed."))?;
        Ok((item, index))
    }

    pub fn remove(
        &mut self,
        name: &str,
        device: Option<&str>,
        force: bool,
    ) -> Result<Value, String> {
        let (item, index) = self.object(name, device)?;
        if self.studio.objects[index].library.is_some() {
            return Err(format!("{name} belongs to a library."));
        }
        let used = self.studio.object_references(index);
        if !used.is_empty() && !force {
            return Err(format!(
                "{name} is used; change these first, or use --force: {}",
                used.join("; ")
            ));
        }
        self.studio.act_on_object(index, None)?;
        self.save()?;
        Ok(json!({ "removed": item.id, "still_used": used }))
    }

    /// The new name, also where the project uses it, as the window's Rename does.
    pub fn rename(&mut self, name: &str, device: Option<&str>, new: &str) -> Result<Value, String> {
        let (_, index) = self.object(name, device)?;
        self.studio.select_device(self.studio.objects[index].owner);
        self.studio.act_on_object(index, Some(new))?;
        self.save()?;
        let id = engineering::object_id(&self.studio.objects[index]).unwrap_or_default();
        Ok(json!({ "item": self.item(&id, None)? }))
    }

    /// A PLC or other device by its model.
    pub fn add_device(&mut self, model: &str, name: Option<&str>) -> Result<Value, String> {
        let models = self.studio.runtimes.models();
        let entry = models
            .into_iter()
            .find(|m| m.model.id == model || format!("{}/{}", m.package.id, m.model.id) == model)
            .ok_or_else(|| {
                format!("There is no device {model}. The command devices lists them.")
            })?;
        let taken: Vec<_> = self
            .studio
            .instances
            .iter()
            .map(|d| d.name.clone())
            .collect();
        let name = name
            .map(str::to_owned)
            .unwrap_or_else(|| crate::add_device::suggested_name(&entry, &taken));
        self.studio
            .add_instance(crate::add_device::DeviceSelection {
                name: name.clone(),
                entry,
            })?;
        self.save()?;
        let device = self.studio.instances.last().unwrap();
        Ok(json!({ "id": device.id, "name": name, "model": device.entry.model.id }))
    }

    pub fn add_library(
        &mut self,
        id: &str,
        version: Option<&str>,
        device: Option<&str>,
    ) -> Result<Value, String> {
        let device = self.device(device)?;
        let base = crate::start_screen::catalogue_base();
        let package = match version {
            Some(version) => crate::library_view::catalogue_package(&base, id, version)?,
            None => crate::library_view::bundled_packages(&base)
                .into_iter()
                .find(|p| p.manifest.id == id)
                .ok_or_else(|| {
                    format!("There is no library {id}. The command libraries lists them.")
                })?,
        };
        self.select(device);
        let also = if self.studio.library_version_in_target(id).is_some() {
            self.studio
                .upgrade_library_with_requirements(&package, &base)?
                .1
        } else {
            self.studio.add_library_with_requirements(&package, &base)?
        };
        self.save()?;
        Ok(json!({ "library": id, "version": package.manifest.version, "also_added": also }))
    }

    pub fn tasks(&mut self, device: Option<&str>, new: Option<&str>) -> Result<Value, String> {
        let id = self.device(device)?;
        if let Some(text) = new {
            let mut tasks: Vec<Task> =
                serde_json::from_str(text).map_err(|e| format!("The tasks: {e}"))?;
            if tasks.is_empty() {
                return Err("A PLC has at least one task.".into());
            }
            for call in tasks.iter_mut().flat_map(|t| &mut t.calls) {
                if call.program.eq_ignore_ascii_case("main") {
                    call.program = "@main".into();
                }
            }
            self.select(id);
            let missing = tasks
                .iter()
                .flat_map(|t| &t.calls)
                .find_map(|c| self.studio.resolve_task_program(&c.program).err());
            if let Some(problem) = missing {
                return Err(problem);
            }
            let first = tasks.remove(0);
            let settings = crate::task::Settings {
                interval_ms: first.interval_ms,
                name: first.name,
                priority: first.priority,
                kind: first.kind,
                event: first.event,
                calls: first.calls,
                program: None,
                more: tasks,
                ..self.studio.current_runtime().task.clone()
            };
            settings.validate()?;
            self.studio.current_runtime_mut().task = settings;
            self.save()?;
        }
        let device = self.studio.instances.iter().find(|d| d.id == id).unwrap();
        Ok(json!({ "tasks": task_list(&device.runtime.task) }))
    }

    /// Where a finding of the build source is in the project.
    fn problem(&self, kind: &str, severity: &str, at: &Diagnostic) -> Value {
        let item = match at.object {
            Some(index) => self
                .studio
                .objects
                .get(index)
                .and_then(engineering::object_id),
            None if at.source == "Entry program" => {
                self.studio.active_device.map(|id| format!("main:{id}"))
            }
            None => None,
        };
        json!({
            "kind": kind, "severity": severity, "item": item, "source": at.source,
            "line": at.line, "column": at.column, "message": at.message, "code": at.code_line.trim(),
        })
    }

    /// What Check ST and the build's own checks say, without building. `ok` is false with an
    /// error, and when the language service could not answer.
    pub fn check(&mut self, device: Option<&str>) -> Result<Value, String> {
        let device = self.device(device)?;
        self.select(device);
        let mut problems = Vec::new();
        let plain = |kind: &str, severity: &str, message: String| json!({ "kind": kind, "severity": severity, "message": message });
        let mut complete = true;
        let mut engine = None;
        match self.studio.device_analysis_source() {
            Err(error) => problems.push(plain("project", "error", error)),
            Ok(source) => {
                for one in crate::build_diagnostics::local_structure(&source, self.studio.dialect) {
                    problems.push(self.problem("structure", "warning", &one));
                }
                let mut client = crate::semantic::Client::default();
                client.request(source, &self.ctx);
                let until = Instant::now() + ANALYSIS;
                while client.busy && Instant::now() < until {
                    client.poll();
                    std::thread::sleep(Duration::from_millis(20));
                }
                match &client.result {
                    Some(Ok(report)) => {
                        engine = Some(report.engine.clone());
                        for one in &report.diagnostics {
                            problems.push(self.problem("st", &one.severity, &one.location));
                        }
                    }
                    other => {
                        complete = false;
                        let why = match other {
                            Some(Err(error)) => error.clone(),
                            _ => "The language service did not answer in time.".into(),
                        };
                        problems.push(plain("language_service", "error", why));
                    }
                }
            }
        }
        if let Err(error) = self.studio.configured_build_source() {
            if !problems.iter().any(|p| p["message"] == error.as_str()) {
                problems.push(plain("project", "error", error));
            }
        }
        let errors = problems.iter().filter(|p| p["severity"] == "error").count();
        Ok(json!({
            "ok": errors == 0, "complete": complete, "engine": engine,
            "errors": errors, "problems": problems,
        }))
    }

    /// The static analysis of the whole project (rules for tasks, outputs, unused names, …).
    pub fn analyze(&mut self) -> Result<Value, String> {
        self.studio.sync_device_settings();
        let findings: Vec<_> = self
            .studio
            .run_static_analysis()
            .iter()
            .map(|f| {
                let (item, line) = self.place(&f.place);
                json!({
                    "rule": f.rule.id(),
                    "severity": if f.severity == crate::static_analysis::Severity::Warning { "warning" } else { "note" },
                    "item": item, "line": line, "location": f.location, "message": f.message,
                })
            })
            .collect();
        Ok(json!({ "findings": findings }))
    }

    fn place(&self, place: &Place) -> (Option<String>, Option<usize>) {
        let line =
            |text: &str, at: usize| Some(text.chars().take(at).filter(|c| *c == '\n').count() + 1);
        let object = |index: usize| self.studio.objects.get(index);
        match place {
            Place::Main { owner, range } => (
                owner.map(|id| format!("main:{id}")),
                line(self.studio.main_source(*owner), range.start),
            ),
            Place::Object {
                index,
                declarations,
                range,
            } => {
                let found = object(*index);
                (
                    found.and_then(engineering::object_id),
                    found.and_then(|o| {
                        let text = if *declarations {
                            &o.declarations
                        } else {
                            &o.source
                        };
                        line(text, range.start)
                    }),
                )
            }
            Place::Execute { index, .. }
            | Place::Fbd { index, .. }
            | Place::Ld { index, .. }
            | Place::Sfc { index } => (object(*index).and_then(engineering::object_id), None),
            _ => (None, None),
        }
    }

    /// Builds the program package for `target` (`linux-arm`, `pc`), by default the PLC's own.
    pub fn build(
        &mut self,
        device: Option<&str>,
        target: Option<&str>,
        out: Option<&Path>,
    ) -> Result<Value, String> {
        let device = self.device(device)?;
        self.select(device);
        if let Some(target) = target {
            self.studio.current_runtime_mut().device_target =
                (target != "pc").then(|| target.to_owned());
        }
        let source = match self.studio.configured_build_source() {
            Ok(source) => source,
            Err(error) => {
                return Ok(
                    json!({ "ok": false, "problems": [{ "kind": "project", "severity": "error", "message": error }] }),
                )
            }
        };
        let job = match self.studio.current_runtime().trial_build(source) {
            Ok(job) => job,
            Err(error) => {
                return Ok(
                    json!({ "ok": false, "problems": [{ "kind": "project", "severity": "error", "message": error }] }),
                )
            }
        };
        let started = Instant::now();
        match job() {
            Ok(artifact) => {
                let size = std::fs::metadata(&artifact.zip).map(|m| m.len()).ok();
                let copied = out
                    .map(|out| {
                        std::fs::copy(&artifact.zip, out)
                            .map_err(|e| format!("{}: {e}", out.display()))
                            .map(|_| out.display().to_string())
                    })
                    .transpose();
                let warnings: Vec<_> = artifact
                    .log
                    .lines()
                    .filter(|l| l.to_ascii_lowercase().contains("warning"))
                    .map(str::trim)
                    .take(50)
                    .collect();
                let built: Vec<_> = artifact
                    .variables
                    .iter()
                    .map(|v| (v.path.clone(), v.kind.clone()))
                    .collect();
                let unknown = self.unknown_variables(device, &built);
                self.built = Some(built);
                let answer = json!({
                    "problems": unknown,
                    "ok": true, "target": artifact.target.as_deref().unwrap_or("pc"), "file": copied?, "size": size,
                    "sha256": artifact.sha256, "program": artifact.md5,
                    "variables": artifact.variables.len(), "warnings": warnings,
                    "seconds": started.elapsed().as_secs_f32(),
                });
                Ok(answer)
            }
            Err(log) => Ok(self.build_failed(&log)),
        }
    }

    /// A failed build: its mistakes where they are, and the end of the log.
    pub(crate) fn build_failed(&self, log: &str) -> Value {
        let problems: Vec<_> = crate::build_output::rows(log, "")
            .into_iter()
            .filter_map(|row| match row {
                crate::build_output::Row::Diagnostic(at) => {
                    Some(self.problem("build", "error", &at))
                }
                crate::build_output::Row::Text(_) => None,
            })
            .collect();
        let text: Vec<&str> = log
            .lines()
            .filter(|l| !l.starts_with("PROCERION_DIAGNOSTIC "))
            .collect();
        let text = text.join("\n");
        let skip = text.chars().count().saturating_sub(LOG_CHARS);
        json!({
            "ok": false, "problems": problems,
            "log": text.chars().skip(skip).collect::<String>(),
        })
    }

    /// The project's test cases, after taking in `new` (a JSON array of them).
    pub fn tests(&mut self, new: Option<&str>) -> Result<Value, String> {
        if let Some(text) = new {
            let cases: Vec<crate::test_manager::TestCase> =
                serde_json::from_str(text).map_err(|e| format!("The tests: {e}"))?;
            let name = self.studio.project_name();
            self.studio
                .project_info
                .get_or_insert_with(|| crate::project_info::Information::new(name));
            *self.studio.tests_mut() = cases;
            self.save()?;
        }
        Ok(json!({ "tests": self.studio.tests() }))
    }

    /// Runs the tests on this computer's runtime, all or the one named.
    pub fn test(&mut self, name: Option<&str>) -> Result<Value, String> {
        let wanted: Vec<_> = self
            .studio
            .tests()
            .iter()
            .enumerate()
            .filter(|(_, t)| name.is_none_or(|n| t.name.eq_ignore_ascii_case(n)))
            .map(|(i, t)| (i, t.clone()))
            .collect();
        if wanted.is_empty() {
            return Err(match name {
                Some(name) => format!("There is no test {name} in the project."),
                None => "The project has no tests. The command tests takes them.".into(),
            });
        }
        let mut results = Vec::new();
        let mut passed = 0;
        for (index, case) in &wanted {
            let owner = self.studio.test_interface(&case.pou).and_then(|(_, o)| o);
            if let Some(owner) = owner {
                self.select(owner);
            }
            results.push(match self.studio.run_test_now(*index) {
                Ok(outcome) => {
                    passed += usize::from(outcome.passed());
                    let failed: Vec<_> = outcome
                        .checks
                        .iter()
                        .filter(|c| !c.ok)
                        .map(|c| {
                            let row = case.rows.get(c.row);
                            json!({
                                "at_ms": row.map(|r| r.at_ms), "pin": c.pin,
                                "expected": row.and_then(|r| r.values.get(&c.pin)), "actual": c.actual,
                            })
                        })
                        .collect();
                    json!({
                        "name": case.name, "pou": case.pou, "passed": outcome.passed(),
                        "checks": outcome.checks.len(), "failed": failed,
                        "fault": outcome.fault, "seconds": outcome.seconds,
                    })
                }
                Err(error) => {
                    json!({ "name": case.name, "pou": case.pou, "passed": false, "error": error })
                }
            });
        }
        Ok(json!({
            "ok": passed == wanted.len(), "passed": passed, "of": wanted.len(), "tests": results,
        }))
    }

    /// The text of a report or of the program: `html`, `html-source`, `json`, `json-source`,
    /// `md`, `io-csv`, `mapping-csv`, `st`, `plcopen`.
    pub fn export(
        &mut self,
        format: &str,
        device: Option<&str>,
        item: Option<&str>,
    ) -> Result<String, String> {
        match format {
            "st" | "plcopen" => {
                let device = self.device(device)?;
                match item {
                    Some(name) => {
                        let (_, index) = self.object(name, Some(&device.to_string()))?;
                        self.select(device);
                        self.studio.active = crate::Tab::Object(index);
                    }
                    None => self.select(device),
                }
                if format == "st" {
                    self.studio.configured_build_source()
                } else {
                    self.studio.plcopen_text()
                }
            }
            _ => {
                self.studio.sync_device_settings();
                crate::project_report::text(&self.studio, format)
            }
        }
    }

    /// Switches the diagram export for the electrical design on, and writes the pages.
    pub fn diagrams(&mut self, paper: Option<&str>) -> Result<Value, String> {
        use crate::diagram_pages::Paper;
        let paper = paper
            .map(|name| {
                let plain = |s: &str| s.replace([' ', '-', '_'], "").to_ascii_lowercase();
                Paper::ALL
                    .into_iter()
                    .find(|p| plain(p.name()) == plain(name))
                    .ok_or_else(|| format!("{name} is not A3, A4 or ANSI-B."))
            })
            .transpose()?;
        let name = self.studio.project_name();
        let info = self
            .studio
            .project_info
            .get_or_insert_with(|| crate::project_info::Information::new(name));
        let settings = info.diagrams.get_or_insert_with(Default::default);
        if let Some(paper) = paper {
            settings.paper = paper;
        }
        self.save()?;
        // Saving wrote them; a second time tells the result, and writes nothing.
        let done = self
            .studio
            .export_diagrams(&self.path)
            .ok_or("The diagrams are switched off.")??;
        Ok(json!({
            "diagrams": done.diagrams,
            "folder": self.path.with_file_name(crate::diagram_export::FOLDER).display().to_string(),
        }))
    }
}

fn task_list(settings: &crate::task::Settings) -> Vec<Task> {
    let mut tasks = settings.tasks();
    if let Some(first) = tasks.first_mut() {
        // An older project names its one program outside the list.
        if first.calls.is_empty() {
            first.calls = settings
                .primary_calls()
                .into_iter()
                .map(|c| Call {
                    program: c.program,
                    instance: c.instance,
                })
                .collect();
        }
    }
    tasks
}
