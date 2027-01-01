//! What a program needs besides its ST, without the window (Studio 0.999.377): the diagrams
//! (`diagram_json`) and the setups that the project keeps for a PLC or for all of it, as JSON.
//! A setup goes through the project file's own form, so it is checked as an opened project is.
use crate::diagram_json;
use crate::headless::Session;
use crate::{engineering, objects};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

/// How an answer to a change of a part is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edit {
    /// Puts the value in the place of what is there; `-` as the last index adds it to a list.
    Set,
    /// Puts it before the element of a list.
    Insert,
    Remove,
}

impl Edit {
    pub fn named(name: &str) -> Result<Self, String> {
        Ok(match name {
            "" | "set" => Self::Set,
            "insert" => Self::Insert,
            "remove" => Self::Remove,
            _ => return Err(format!("{name} is not set, insert or remove.")),
        })
    }
}

/// The part of `value` at a JSON pointer (`/networks/0/blocks`); an empty one is all of it.
fn part<'a>(value: &'a Value, path: &str) -> Result<&'a Value, String> {
    if !path.is_empty() && !path.starts_with('/') {
        return Err(format!(
            "The path {path} is a JSON pointer and starts with /."
        ));
    }
    value
        .pointer(path)
        .ok_or_else(|| format!("There is nothing at {path}."))
}

fn edit(value: &mut Value, path: &str, edit: Edit, new: Value) -> Result<(), String> {
    let Some((parent, last)) = path.rsplit_once('/') else {
        if !path.is_empty() {
            return Err(format!(
                "The path {path} is a JSON pointer and starts with /."
            ));
        }
        *value = if edit == Edit::Remove {
            Value::Null
        } else {
            new
        };
        return Ok(());
    };
    let key = last.replace("~1", "/").replace("~0", "~");
    let parent = value
        .pointer_mut(parent)
        .ok_or_else(|| format!("There is nothing at {parent}."))?;
    match parent {
        Value::Object(object) => match edit {
            Edit::Remove => {
                object
                    .remove(&key)
                    .ok_or_else(|| format!("There is nothing at {path}."))?;
            }
            _ => {
                object.insert(key, new);
            }
        },
        Value::Array(list) => {
            let at = if key == "-" {
                list.len()
            } else {
                key.parse()
                    .map_err(|_| format!("{key} in {path} is not a place in a list."))?
            };
            let there = at < list.len();
            match edit {
                Edit::Set if there => list[at] = new,
                Edit::Set | Edit::Insert if at <= list.len() => list.insert(at, new),
                Edit::Remove if there => drop(list.remove(at)),
                _ => return Err(format!("The list in {path} has {} elements.", list.len())),
            }
        }
        _ => return Err(format!("{path} is inside a single value.")),
    }
    Ok(())
}

/// The setups: the name, and where the project file has it (a PLC's table, or the project's).
const SETUPS: [(&str, &str); 12] = [
    ("alarms", "alarms"),
    ("recipes", "recipes"),
    ("data_sources", "data_sources"),
    ("symbols", "symbols"),
    ("traces", "traces"),
    ("scope_views", "scope_views"),
    ("plc_hmi", "plc_hmi"),
    ("plc_opcua", "plc_opcua"),
    ("plc_services", "plc_services"),
    ("black_box", "blackbox"),
    ("visualizations", ""),
    ("project", ""),
];
const PROJECT: [&str; 9] = [
    "name",
    "customer",
    "site",
    "responsible",
    "contact",
    "revision",
    "status",
    "description",
    "notes",
];

pub fn setup_names() -> Vec<&'static str> {
    SETUPS.iter().map(|(name, _)| *name).collect()
}

/// The descriptions an agent writes from.
const FORMATS: [(&str, &str); 13] = [
    ("fbd", include_str!("agent/fbd.md")),
    ("ladder", include_str!("agent/ladder.md")),
    ("sfc", include_str!("agent/sfc.md")),
    ("alarms", include_str!("agent/alarms.md")),
    ("recipes", include_str!("agent/recipes.md")),
    ("data_sources", include_str!("agent/data_sources.md")),
    ("symbols", include_str!("agent/symbols.md")),
    ("plc_services", include_str!("agent/plc_services.md")),
    ("project", include_str!("agent/project.md")),
    ("traces", include_str!("agent/traces.md")),
    ("scope_views", include_str!("agent/scope_views.md")),
    ("visualizations", include_str!("agent/visualizations.md")),
    ("simulation", include_str!("agent/simulation.md")),
];

pub fn format_names() -> Vec<&'static str> {
    FORMATS.iter().map(|(name, _)| *name).collect()
}

/// How a diagram or a setup is written, with an example.
pub fn format_text(topic: &str) -> Result<String, String> {
    let topic = match topic {
        "plc_hmi" | "plc_opcua" => "plc_services",
        "black_box" => "traces",
        topic => topic,
    };
    let (name, text) = FORMATS
        .iter()
        .find(|(name, _)| *name == topic)
        .ok_or_else(|| {
            format!(
                "There is no format {topic}. There are: {}",
                format_names().join(", ")
            )
        })?;
    let mut text = text.replace("\r\n", "\n");
    match *name {
        "fbd" => text += &diagram_json::fbd_blocks(),
        "visualizations" => {
            let kinds: Vec<_> = plc_studio::visu_design::Kind::ALL
                .iter()
                .map(|k| {
                    let (w, h) = k.minimum_size();
                    format!(
                        "{} (at least {w} × {h})",
                        json!(k).as_str().unwrap_or_default()
                    )
                })
                .collect();
            text = text.trim_end().to_owned() + " " + &kinds.join(", ") + ".\n";
        }
        _ => {}
    }
    Ok(text)
}

/// The scope's installed analyses with their inputs, settings and ready views.
pub fn scope_views() -> Value {
    let ctx = eframe::egui::Context::default();
    let until = Instant::now() + Duration::from_secs(20);
    let mut running: Vec<_> = crate::scope_analysis::installed()
        .into_iter()
        .map(|tool| {
            let started = crate::scope_analysis::Analyser::start(&tool, &ctx);
            (tool, started)
        })
        .collect();
    let tools: Vec<_> = running
        .iter_mut()
        .map(|(tool, started)| {
            let about = json!({ "tool": tool.key, "name": tool.name, "description": tool.description });
            let analyser = match started {
                Ok(analyser) => analyser,
                Err(error) => return merge(about, json!({ "error": error })),
            };
            while analyser.description.is_none() && analyser.ended.is_none() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
                analyser.tick(&ctx);
            }
            let Some(one) = &analyser.description else {
                let why = analyser.ended.clone().unwrap_or_else(|| "It did not answer in time.".into());
                return merge(about, json!({ "error": why }));
            };
            let own = |panel: &str| {
                if panel.starts_with("scope.") { panel.to_owned() } else { format!("{}:{panel}", tool.key) }
            };
            merge(about, json!({
                "inputs": one.inputs.iter().map(|i| json!({ "id": i.id, "name": i.name, "hint": i.hint, "required": i.required })).collect::<Vec<_>>(),
                "settings": one.settings,
                "panels": one.panels.iter().map(|p| json!({ "panel": own(&p.id), "name": p.name })).collect::<Vec<_>>(),
                "views": one.views.iter().map(|v| json!({
                    "name": v.name, "seconds": v.seconds, "layout": v.layout.renamed(&own),
                    "analyses": [{ "tool": tool.key, "inputs": {} }], "hint": v.hint,
                })).collect::<Vec<_>>(),
            }))
        })
        .collect();
    json!({ "analyses": tools })
}

fn merge(mut a: Value, b: Value) -> Value {
    if let (Value::Object(a), Value::Object(b)) = (&mut a, b) {
        a.extend(b);
    }
    a
}

/// JSON without the nulls, as TOML has none.
fn to_toml(value: &Value) -> Result<toml::Value, String> {
    Ok(match value {
        Value::Null => return Err("null stands where a value is needed.".into()),
        Value::Bool(b) => toml::Value::Boolean(*b),
        Value::Number(n) => match n.as_i64() {
            Some(i) => toml::Value::Integer(i),
            None => toml::Value::Float(n.as_f64().ok_or_else(|| format!("{n} is too large."))?),
        },
        Value::String(s) => toml::Value::String(s.clone()),
        Value::Array(list) => {
            toml::Value::Array(list.iter().map(to_toml).collect::<Result<_, _>>()?)
        }
        Value::Object(object) => toml::Value::Table(
            object
                .iter()
                .filter(|(_, v)| !v.is_null())
                .map(|(k, v)| Ok((k.clone(), to_toml(v)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

/// The setup in its own type, for a mistake told where it is.
fn checked(name: &str, value: &Value) -> Result<(), String> {
    fn as_type<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, String> {
        diagram_json::typed(value)
    }
    match name {
        "alarms" => as_type::<crate::alarm_config::Settings>(value).map(drop),
        "recipes" => as_type::<Vec<crate::recipes::Definition>>(value).map(drop),
        "data_sources" => as_type::<crate::data_sources::Settings>(value).map(drop),
        "symbols" => as_type::<crate::symbol_config::Settings>(value).map(drop),
        "traces" => {
            let traces: Vec<crate::scope_trace::Trace> = as_type(value)?;
            if traces.len() > crate::scope_trace::MAX_TRACES {
                return Err(format!(
                    "At most {} traces.",
                    crate::scope_trace::MAX_TRACES
                ));
            }
            for (at, trace) in traces.iter().enumerate() {
                crate::scope_trace::check_name(&trace.name, &traces, Some(at))
                    .map_err(|e| format!("{}: {e}", trace.name))?;
            }
            Ok(())
        }
        "scope_views" => {
            let views: Vec<crate::scope_views::View> = as_type(value)?;
            let mut names = BTreeSet::new();
            for view in &views {
                view.layout
                    .check()
                    .map_err(|e| format!("{}: {e}", view.name))?;
                if view.name.trim().is_empty() || !names.insert(view.name.to_lowercase()) {
                    return Err(format!(
                        "The view name «{}» is empty or used twice.",
                        view.name
                    ));
                }
                for panel in view.layout.all() {
                    let known = match panel.rsplit_once(':') {
                        Some((tool, _)) => view.analyses.iter().any(|a| a.tool == tool),
                        None => crate::scope_views::own_panel(panel),
                    };
                    if !known {
                        return Err(format!(
                            "{}: there is no panel {panel}, or its tool is not in analyses.",
                            view.name
                        ));
                    }
                }
            }
            Ok(())
        }
        "plc_hmi" => as_type::<crate::plc_hmi::Settings>(value).map(drop),
        "plc_opcua" => as_type::<crate::plc_opcua::Settings>(value).map(drop),
        "plc_services" => {
            let settings: crate::plc_services::Settings = as_type(value)?;
            settings
                .problems()
                .first()
                .map_or(Ok(()), |p| Err(p.clone()))
        }
        "black_box" => as_type::<plc_runtime_client::blackbox::BlackBoxConfig>(value)?.check(),
        "visualizations" => {
            let all: Vec<crate::visualizations::Visualization> = as_type(value)?;
            all.iter()
                .find_map(|v| v.design.problem().map(|p| Err(format!("{}: {p}", v.name))))
                .unwrap_or(Ok(()))
        }
        _ => {
            for (key, value) in value
                .as_object()
                .ok_or("The project information is an object.")?
            {
                if !PROJECT.contains(&key.as_str()) || !value.is_string() {
                    return Err(format!(
                        "{key} is not one of the texts {}.",
                        PROJECT.join(", ")
                    ));
                }
            }
            Ok(())
        }
    }
}

/// What was given but is not in what the project now holds: a name it does not know, or its
/// standard value.
fn lost(given: &Value, kept: &Value, at: &str, found: &mut Vec<String>) {
    match (given, kept) {
        (Value::Object(given), Value::Object(kept)) => {
            for (key, value) in given {
                let path = format!("{at}/{key}");
                match kept.get(key) {
                    Some(there) => lost(value, there, &path, found),
                    None => {
                        let plain = match value {
                            Value::Null => true,
                            Value::Bool(b) => !*b,
                            Value::Number(n) => n.as_f64() == Some(0.),
                            Value::String(s) => s.is_empty(),
                            Value::Array(a) => a.is_empty(),
                            Value::Object(o) => o.is_empty(),
                        };
                        if !plain {
                            found.push(path);
                        }
                    }
                }
            }
        }
        (Value::Array(given), Value::Array(kept)) => {
            for (n, (a, b)) in given.iter().zip(kept).enumerate() {
                lost(a, b, &format!("{at}/{n}"), found);
            }
        }
        _ => {}
    }
}

impl Session {
    /// The diagram of an FBD, Ladder or SFC object with its declarations.
    pub fn diagram(&self, name: &str, device: Option<&str>, path: &str) -> Result<Value, String> {
        let (item, index) = self.object(name, device)?;
        let object = &self.studio.objects[index];
        let (language, diagram) = match object.language {
            objects::Language::Fbd => ("fbd", diagram_json::fbd(&object.fbd.document)),
            objects::Language::Ld => ("ladder", diagram_json::ladder(&object.ladder)),
            objects::Language::Sfc => ("sfc", diagram_json::sfc(&object.sfc)),
            _ => return Err(format!("{name} is not a diagram; read gives its ST.")),
        };
        Ok(json!({
            "item": item, "language": language, "declarations": object.declarations,
            "diagram": part(&diagram, path)?,
        }))
    }

    /// New content for a diagram, its declarations, or both; with `path` only that part of the
    /// diagram. What keeps it from building is told in `problems`, and it is saved all the same,
    /// as in the editor.
    #[allow(clippy::too_many_arguments)]
    pub fn set_diagram(
        &mut self,
        name: &str,
        device: Option<&str>,
        declarations: Option<&str>,
        new: Option<Value>,
        path: &str,
        how: Edit,
        hash: Option<&str>,
    ) -> Result<Value, String> {
        let (item, index) = self.object(name, device)?;
        if hash.is_some_and(|h| h != item.hash) {
            return Err(format!("{name} has changed since it was read."));
        }
        if self.studio.objects[index].library.is_some() {
            return Err(format!("{name} belongs to a library."));
        }
        let mut whole = self.diagram(&item.id, None, "")?["diagram"].take();
        // The project's function blocks, as FBD and Ladder call them.
        if let Some(owner) = self.studio.objects[index].owner {
            self.studio.objects[index].fbd.refresh_project_blocks = true;
            self.select(owner);
        }
        if let Some(declarations) = declarations {
            self.studio.objects[index].declarations = declarations.replace("\r\n", "\n");
        }
        if new.is_some() || how == Edit::Remove {
            edit(&mut whole, path, how, new.unwrap_or_default())?;
            let (definitions, message) = self.studio.project_fb_definitions();
            let object = &mut self.studio.objects[index];
            match object.language {
                objects::Language::Fbd => {
                    object.fbd.document =
                        diagram_json::fbd_from(&whole, &object.fbd.document, &definitions)
                            .map_err(|e| {
                                if e.contains("function block «") && !message.is_empty() {
                                    format!("{e} {message}")
                                } else {
                                    e
                                }
                            })?;
                }
                objects::Language::Ld => {
                    object.ladder = diagram_json::ladder_from(&whole, &object.ladder)?
                }
                _ => object.sfc = diagram_json::sfc_from(&whole, &object.sfc)?,
            }
        }
        let problems = self.diagram_problems(index);
        self.save()?;
        Ok(json!({ "item": self.item(&item.id, None)?, "problems": problems }))
    }

    fn diagram_problems(&self, index: usize) -> Vec<String> {
        let object = &self.studio.objects[index];
        let built = match object.language {
            objects::Language::Fbd => crate::fbd_compile::with_declarations(
                &object.fbd.document,
                &object.name,
                &object.declarations,
            ),
            objects::Language::Ld => object.ladder.compile(&object.name, &object.declarations),
            objects::Language::Sfc => return object.sfc.problems(&object.declarations),
            _ => return Vec::new(),
        };
        built.err().into_iter().collect()
    }

    /// A new program (or SFC function block) in a graphical language, empty or with content.
    pub fn add_diagram(
        &mut self,
        kind: &str,
        name: &str,
        device: Option<&str>,
        language: &str,
        declarations: Option<&str>,
        diagram: Option<Value>,
    ) -> Result<Value, String> {
        let device = self.device(device)?;
        let language = match language {
            "fbd" => objects::Language::Fbd,
            "ladder" | "ld" => objects::Language::Ld,
            "sfc" => objects::Language::Sfc,
            _ => return Err(format!("{language} is not st, fbd, ladder or sfc.")),
        };
        let kind =
            engineering::kind_of(kind).ok_or_else(|| format!("{kind} is not a kind of object."))?;
        let target = self
            .studio
            .instances
            .iter()
            .find(|d| d.id == device)
            .unwrap();
        if !objects::permitted(&target.entry.model.editor, kind, language) {
            return Err("FBD and Ladder are for programs, SFC for programs and function blocks. A function block in FBD or Ladder is written in ST.".into());
        }
        crate::add_device::valid_name(name, &self.studio.object_names(Some(device)))?;
        let mut object =
            objects::Object::new(Some(device), name.trim().into(), kind, language, "BOOL");
        object.declarations = "VAR\nEND_VAR\n".into();
        let id = engineering::object_id(&object).unwrap_or_default();
        self.studio.objects.push(object);
        self.set_diagram(
            &id,
            None,
            Some(declarations.unwrap_or("VAR\nEND_VAR\n")),
            diagram,
            "",
            Edit::Set,
            None,
        )
    }

    /// The project as its file has it, and the place of the setup in it.
    fn project_value(&self) -> Result<toml::Value, String> {
        toml::from_str(&self.studio.project_text()?).map_err(|e| e.to_string())
    }

    fn setup_value(&self, name: &str, device: Option<&str>) -> Result<Value, String> {
        let (_, key) = SETUPS.iter().find(|(n, _)| *n == name).ok_or_else(|| {
            format!(
                "There is no setup {name}. There are: {}",
                setup_names().join(", ")
            )
        })?;
        let project = self.project_value()?;
        let found = if key.is_empty() {
            let information = project.get("information");
            if name == "project" {
                let texts: BTreeMap<_, _> = PROJECT
                    .iter()
                    .map(|k| {
                        (
                            *k,
                            information
                                .and_then(|i| i.get(*k))
                                .cloned()
                                .unwrap_or_else(|| "".into()),
                        )
                    })
                    .collect();
                return Ok(json!(texts));
            }
            information.and_then(|i| i.get(name)).cloned()
        } else {
            let id = self.device(device)?;
            device_table(&project, id)
                .and_then(|d| d.get(*key))
                .cloned()
        };
        Ok(found.map(|v| json!(v)).unwrap_or(match name {
            "recipes" | "traces" | "scope_views" | "visualizations" => json!([]),
            _ => Value::Null,
        }))
    }

    /// A setup of the PLC or the project, or the part of it at `path`.
    pub fn setup(&self, name: &str, device: Option<&str>, path: &str) -> Result<Value, String> {
        let whole = self.setup_value(name, device)?;
        Ok(json!({ "setup": name, "path": path, "value": part(&whole, path)? }))
    }

    /// Changes a setup, or the part of it at `path`.
    pub fn set_setup(
        &mut self,
        name: &str,
        device: Option<&str>,
        path: &str,
        how: Edit,
        new: Value,
    ) -> Result<Value, String> {
        let mut whole = self.setup_value(name, device)?;
        if name == "project" && path.is_empty() && how == Edit::Set {
            whole = merge(whole, new);
        } else {
            edit(&mut whole, path, how, new)?;
        }
        if name == "visualizations" {
            self.name_visualizations(&mut whole);
        }
        if !whole.is_null() {
            checked(name, &whole)?;
        }
        let key = SETUPS
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, k)| *k)
            .unwrap_or_default();
        let mut project = self.project_value()?;
        project["schema_version"] =
            toml::Value::Integer(plc_studio::visu_project::PROJECT_SCHEMA.into());
        let table = if key.is_empty() {
            if project.get("information").is_none() {
                let fresh = crate::project_info::Information::new(self.studio.project_name());
                let fresh = toml::Value::try_from(fresh).map_err(|e| e.to_string())?;
                project
                    .as_table_mut()
                    .ok_or("The project is not a table.")?
                    .insert("information".into(), fresh);
            }
            project.get_mut("information")
        } else {
            let id = self.device(device)?;
            project
                .get_mut("devices")
                .and_then(toml::Value::as_array_mut)
                .into_iter()
                .flatten()
                .find(|d| d.get("id").and_then(toml::Value::as_integer) == Some(id as i64))
        }
        .and_then(toml::Value::as_table_mut)
        .ok_or("The PLC is not in the project file.")?;
        if name == "project" {
            for (key, value) in whole.as_object().into_iter().flatten() {
                table.insert(key.clone(), to_toml(value)?);
            }
        } else {
            let key = if key.is_empty() { name } else { key };
            if whole.is_null() {
                table.remove(key);
            } else {
                table.insert(key.into(), to_toml(&whole)?);
            }
        }
        self.take_project(&project)?;
        self.save()?;
        let now = self.setup_value(name, device)?;
        let mut missing = Vec::new();
        lost(&whole, &now, "", &mut missing);
        let mut answer = json!({ "setup": name });
        if !missing.is_empty() {
            answer["not_kept"] = json!(missing);
            answer["note"] =
                json!("not_kept: names the setup does not have, or values that are its standard.");
        }
        let problems = self.setup_problems(name, device);
        if !problems.is_empty() {
            answer["problems"] = json!(problems);
        }
        Ok(answer)
    }

    /// The project changed in its file's form, opened as a file is.
    fn take_project(&mut self, project: &toml::Value) -> Result<(), String> {
        let text = toml::to_string(project).map_err(|e| e.to_string())?;
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("procerion-setup-{}-{next}", std::process::id()));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let file = folder.join("project.procerion");
        let opened = std::fs::write(&file, text)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                self.studio
                    .load_project(&file)
                    .then_some(())
                    .ok_or_else(|| self.studio.project_message.clone())
            });
        let _ = std::fs::remove_dir_all(&folder);
        opened?;
        self.studio.project_path = Some(self.path.clone());
        Ok(())
    }

    /// Ids for the visualizations that have none, made from their names.
    fn name_visualizations(&self, all: &mut Value) {
        let mut known: Vec<crate::visualizations::Visualization> = Vec::new();
        let id = |v: &Value| {
            v["id"]
                .as_str()
                .filter(|i| !i.is_empty())
                .map(str::to_owned)
        };
        let taken: Vec<_> = all
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(id)
            .collect();
        let blank = |id: String| crate::visualizations::Visualization {
            id,
            name: String::new(),
            instances: Vec::new(),
            design: Default::default(),
        };
        known.extend(taken.into_iter().map(blank));
        for one in all.as_array_mut().into_iter().flatten() {
            if id(one).is_none() {
                let new = plc_studio::visu_project::unique_id(
                    &known,
                    one["name"].as_str().unwrap_or("visu"),
                );
                if let Some(one) = one.as_object_mut() {
                    one.insert("id".into(), json!(new));
                }
                known.push(blank(new));
            }
        }
    }

    /// What a setup still lacks, as its page in Studio tells it.
    fn setup_problems(&self, name: &str, device: Option<&str>) -> Vec<String> {
        let Ok(id) = self.device(device) else {
            return Vec::new();
        };
        let Some(runtime) = self
            .studio
            .instances
            .iter()
            .find(|d| d.id == id)
            .map(|d| &d.runtime)
        else {
            return Vec::new();
        };
        match name {
            "alarms" => runtime
                .alarms
                .iter()
                .flat_map(|a| a.problems())
                .map(|(_, p)| p)
                .collect(),
            "data_sources" => runtime
                .data_sources
                .iter()
                .flat_map(|d| d.problems())
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The variables of the last build here, those that contain `filter`.
    pub fn variables(&self, filter: &str) -> Result<Value, String> {
        const MOST: usize = 400;
        let all = self
            .built
            .as_ref()
            .ok_or("The variables are known after a build. Build first.")?;
        let filter = filter.trim().to_uppercase();
        let found: Vec<_> = all
            .iter()
            .filter(|(path, _)| path.to_uppercase().contains(&filter))
            .collect();
        Ok(json!({
            "count": found.len(),
            "shown": found.len().min(MOST),
            "variables": found.iter().take(MOST).map(|(path, kind)| json!({ "path": path, "type": kind })).collect::<Vec<_>>(),
        }))
    }

    /// What the HMIs, traces, views and recipes name that the built program does not have.
    pub(crate) fn unknown_variables(&self, device: u64, built: &[(String, String)]) -> Vec<Value> {
        let known: BTreeSet<String> = built.iter().map(|(path, _)| path.to_uppercase()).collect();
        let mut problems = Vec::new();
        let mut check = |place: String, path: &str| {
            // A template's {parameter} is filled in per instance.
            if !path.trim().is_empty()
                && !path.contains('{')
                && !known.contains(&path.trim().to_uppercase())
            {
                problems.push(
                    json!({ "kind": "variable", "severity": "warning", "source": place,
                    "message": format!("{path} is not in the built program.") }),
                );
            }
        };
        let plcs = self
            .studio
            .instances
            .iter()
            .filter(|d| d.entry.package.programmable())
            .count();
        let Some(one) = self.studio.instances.iter().find(|d| d.id == device) else {
            return problems;
        };
        if plcs == 1 || one.runtime.plc_hmi.is_some() {
            let hmis = plc_studio::visu_project::hmis(self.studio.visualization_list());
            for hmi in hmis.map(|(hmis, _)| hmis).unwrap_or_default() {
                let mut paths = plc_studio::hmi_gateway::bound_paths(&hmi.design);
                paths.extend(hmi.design.inputs().map(|(path, _)| path.to_owned()));
                for path in paths {
                    check(format!("visualizations: {}", hmi.name), &path);
                }
            }
        }
        for trace in &one.runtime.scope.traces {
            for channel in trace
                .channels
                .iter()
                .filter(|c| c.math.is_none() && c.instrument.is_none())
            {
                check(format!("traces: {}", trace.name), &channel.path);
            }
        }
        for recipes in &one.runtime.recipes {
            for variable in &recipes.variables {
                check(format!("recipes: {}", recipes.name), &variable.path);
            }
        }
        let traced = one
            .runtime
            .scope
            .traces
            .iter()
            .flat_map(|t| t.channels.iter().map(move |c| (t, c)));
        for (trace, channel) in traced.filter(|(_, c)| c.math.is_none() && c.instrument.is_none()) {
            let same = built
                .iter()
                .find(|(path, _)| path.eq_ignore_ascii_case(&channel.path));
            if let Some((path, kind)) =
                same.filter(|(path, kind)| *path != channel.path || *kind != channel.kind)
            {
                problems.push(json!({ "kind": "variable", "severity": "warning", "source": format!("traces: {}", trace.name),
                    "message": format!("{} ({}) is {path} ({kind}) in the built program; a trace needs just that.", channel.path, channel.kind) }));
            }
        }
        problems
    }
}

fn device_table(project: &toml::Value, id: u64) -> Option<&toml::Value> {
    project
        .get("devices")?
        .as_array()?
        .iter()
        .find(|d| d.get("id").and_then(toml::Value::as_integer) == Some(id as i64))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn session(name: &str) -> (Folder, Session) {
        let folder = Folder(
            std::env::temp_dir().join(format!("procerion-design-{name}-{}", std::process::id())),
        );
        let _ = std::fs::remove_dir_all(&folder.0);
        std::fs::create_dir_all(&folder.0).unwrap();
        let mut session = opened(&folder.0.join("A.procerion"));
        session.studio.source = "PROGRAM Main\nVAR\nEND_VAR\nEND_PROGRAM\n".into();
        session.studio.project_info = Some(crate::project_info::Information::new("A".into()));
        session
            .add_device("procerion-runtime", Some("PLC"))
            .unwrap();
        (folder, session)
    }
    /// The project at `path`, or an empty one, with the repository's packages.
    fn opened(path: &std::path::Path) -> Session {
        let mut studio = crate::Studio::new();
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        if path.exists() {
            assert!(studio.load_project(path), "{}", studio.project_message);
        }
        studio.project_path = Some(path.to_owned());
        Session::for_test(studio, path)
    }

    /// Whether `kept` has all of `given`, besides its own standard values.
    fn within(given: &Value, kept: &Value) -> bool {
        match (given, kept) {
            (Value::Object(a), Value::Object(b)) => a.iter().all(|(k, v)| {
                b.get(k)
                    .map_or(v == "" || v == false, |there| within(v, there))
            }),
            (Value::Array(a), Value::Array(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| within(a, b))
            }
            (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
            _ => given == kept,
        }
    }
    /// The examples of the formats: (what it is, the JSON).
    fn examples() -> Vec<(String, Value)> {
        let mut found = Vec::new();
        for name in format_names() {
            let text = format_text(name).unwrap();
            for block in text.split("```json ").skip(1) {
                let (kind, rest) = block.split_once('\n').unwrap();
                let json = rest.split("```").next().unwrap();
                found.push((
                    kind.trim().to_owned(),
                    serde_json::from_str(json).unwrap_or_else(|e| panic!("{name}: {e}")),
                ));
            }
        }
        found
    }

    #[test]
    fn the_examples_of_the_formats_can_be_written_as_they_stand() {
        let (_folder, mut session) = session("examples");
        let variables =
            |bools: &str, more: &str| format!("VAR\n    {bools} : BOOL;\n{more}END_VAR\n");
        let mut seen = 0;
        for (kind, example) in examples() {
            match kind.as_str() {
                "fbd" | "ladder" | "sfc" => {
                    let declarations = match kind.as_str() {
                        "fbd" => variables(
                            "Start, Stop, Pump, Full",
                            "    Waited : TIME;\n    Level : REAL;\n",
                        ),
                        "ladder" => variables(
                            "Start, Stop, Motor, Fan, Pump, Service, ResetService, Alarm, Rinse",
                            "    FanTime : TIME;\n    Starts, Temperature : INT;\n",
                        ),
                        _ => variables(
                            "Start, Valve, Heater, Mixer",
                            "    Batches : INT;\n    Level, Temperature : REAL;\n",
                        ),
                    };
                    let made = session
                        .add_diagram(
                            "program",
                            &format!("P_{kind}"),
                            None,
                            &kind,
                            Some(&declarations),
                            Some(example),
                        )
                        .unwrap_or_else(|e| panic!("{kind}: {e}"));
                    assert_eq!(made["problems"], json!([]), "{kind}");
                }
                "simulation" => crate::headless_run::understood(&example).unwrap(),
                _ => {
                    let made = session
                        .set_setup(&kind, None, "", Edit::Set, example.clone())
                        .unwrap_or_else(|e| panic!("{kind}: {e}"));
                    assert!(made.get("not_kept").is_none(), "{kind}: {made}");
                    let now = session.setup(&kind, None, "").unwrap();
                    if kind != "visualizations" {
                        assert!(within(&example, &now["value"]), "{kind}: {now:#}");
                    }
                }
            }
            seen += 1;
        }
        assert!(seen >= 14, "{seen}");
        // All of it is still there when the file is opened again.
        let again = opened(&session.path);
        assert_eq!(
            again.setup("alarms", None, "/alarms/0/name").unwrap()["value"],
            "TankHigh"
        );
        assert_eq!(
            again.setup("visualizations", None, "/0/id").unwrap()["value"],
            "plant"
        );
        assert_eq!(
            again.diagram("P_sfc", None, "/steps/0/name").unwrap()["diagram"],
            "Idle"
        );
    }

    #[test]
    fn a_part_is_changed_and_a_mistake_changes_nothing() {
        let (_folder, mut session) = session("parts");
        let widget = |x: u32| json!({ "x": x, "y": 20, "width": 200, "height": 100, "preset": { "kind": "numeric", "title": "A" } });
        let design = json!([{ "name": "Hall 1", "design": { "widgets": [widget(20)] } }]);
        session
            .set_setup("visualizations", None, "", Edit::Set, design)
            .unwrap();
        session
            .set_setup(
                "visualizations",
                None,
                "/0/design/widgets/-",
                Edit::Set,
                widget(240),
            )
            .unwrap();
        session
            .set_setup(
                "visualizations",
                None,
                "/0/design/widgets/0",
                Edit::Insert,
                widget(460),
            )
            .unwrap();
        let xs = |s: &Session| {
            s.setup("visualizations", None, "/0/design/widgets")
                .unwrap()["value"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| w["x"].as_u64().unwrap())
                .collect::<Vec<_>>()
        };
        assert_eq!(xs(&session), [460, 20, 240]);
        let wrong = session
            .set_setup(
                "visualizations",
                None,
                "/0/design/widgets/1/x",
                Edit::Set,
                json!(900),
            )
            .unwrap_err();
        assert!(
            wrong.contains("widget 1") && wrong.contains("outside"),
            "{wrong}"
        );
        let wrong = session
            .set_setup(
                "visualizations",
                None,
                "/0/design/widgets/1/preset/bindung",
                Edit::Set,
                json!("x"),
            )
            .unwrap_err();
        assert!(wrong.contains("unknown field `bindung`"), "{wrong}");
        session
            .set_setup(
                "visualizations",
                None,
                "/0/design/widgets/0",
                Edit::Remove,
                Value::Null,
            )
            .unwrap();
        assert_eq!(xs(&session), [20, 240]);
        assert!(session
            .set_setup("visualizations", None, "/7/name", Edit::Set, json!("x"))
            .is_err());

        let alarm = json!({ "alarms": [{ "name": "A", "condition": "on", "variable": "X", "colour": "red" }] });
        assert_eq!(
            session
                .set_setup("alarms", None, "", Edit::Set, alarm)
                .unwrap()["not_kept"],
            json!(["/alarms/0/colour"])
        );
        session
            .set_setup("alarms", None, "", Edit::Set, Value::Null)
            .unwrap();
        assert_eq!(
            session.setup("alarms", None, "").unwrap()["value"],
            Value::Null
        );
        assert!(session
            .set_setup("connection", None, "", Edit::Set, json!({}))
            .unwrap_err()
            .contains("There are: alarms"));
        assert!(session
            .set_setup("project", None, "", Edit::Set, json!({ "documents": [] }))
            .is_err());
    }

    #[test]
    fn what_the_built_program_does_not_have_is_told() {
        let (_folder, mut session) = session("unknown");
        let hmi = json!([{ "name": "H", "design": { "widgets": [{ "x": 0, "y": 0, "width": 200, "height": 100, "preset": { "kind": "numeric", "binding": "MainInstance.Levle" } }] } }]);
        session
            .set_setup("visualizations", None, "", Edit::Set, hmi)
            .unwrap();
        session.set_setup("traces", None, "", Edit::Set, json!([{ "name": "T", "channels": [{ "path": "MainInstance.Level", "type": "REAL" }] }])).unwrap();
        let device = session.device(None).unwrap();
        let told: Vec<_> = session
            .unknown_variables(device, &[("MAININSTANCE.LEVEL".into(), "REAL".into())])
            .iter()
            .map(|p| p["message"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told[0].contains("Levle") && told[1].contains("MAININSTANCE.LEVEL (REAL)"));
    }
}
