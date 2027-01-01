//! File → Import from template … (Studio 0.999.341): parts of a template brought into the open
//! project, onto the selected controller. The user ticks what to take: the main program (as a
//! program of its own), programs, function blocks, functions, variable lists and types, the
//! libraries, data sources, extension setups, alarms, recipes, traces and HMI visualizations.
//! A name the project has already gets a new one the user can change; a part that is in the
//! project as it is, is left out. The main program becomes a program with its own instance, and
//! the paths of the imported parts (HMI bindings, traces, recipes, data sources) follow it.
use crate::alarm_config;
use crate::data_sources;
use crate::extension_setup::Use;
use crate::objects::{Kind, Language, Object};
use crate::project_templates::{self, CatalogLibrary, Template};
use crate::recipes::Definition;
use crate::scope_trace::Trace;
use crate::task::{Call, Settings as Tasks, Task, MAX_TASKS};
use crate::visualizations::Visualization;
use crate::{theme, Studio};
use eframe::egui;
use std::collections::BTreeMap;

/// What one controller of a template offers.
pub(crate) struct Source {
    /// The template's name, with the controller's when the template has several.
    pub label: String,
    /// The controller's main program (`PROGRAM Main … END_PROGRAM`).
    pub main: Option<String>,
    pub objects: Vec<Object>,
    pub tasks: Tasks,
    pub alarms: alarm_config::Settings,
    pub data: data_sources::Settings,
    pub recipes: Vec<Definition>,
    pub traces: Vec<Trace>,
    pub scope_views: Vec<crate::scope_views::View>,
    pub extensions: Vec<Use>,
    pub visualizations: Vec<Visualization>,
    /// Libraries of the library catalogue a template without a project file names.
    pub catalog: Vec<CatalogLibrary>,
}

/// An object of the project's controller, as the import compares it.
pub(crate) struct Existing {
    pub name: String,
    pub kind: Kind,
    pub text: String,
}

/// What the selected controller of the open project has.
pub(crate) struct Target {
    pub objects: Vec<Existing>,
    /// Library id → version.
    pub libraries: BTreeMap<String, String>,
    pub tasks: Tasks,
    pub alarms: alarm_config::Settings,
    pub data: data_sources::Settings,
    pub recipes: Vec<Definition>,
    pub traces: Vec<Trace>,
    pub scope_views: Vec<crate::scope_views::View>,
    pub extensions: Vec<Use>,
    pub visualizations: Vec<Visualization>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Group {
    Programs,
    Libraries,
    DataSources,
    Extensions,
    Alarms,
    Recipes,
    Traces,
    Visualizations,
}
impl Group {
    pub const ALL: [Group; 8] = [
        Group::Programs,
        Group::Libraries,
        Group::DataSources,
        Group::Extensions,
        Group::Alarms,
        Group::Recipes,
        Group::Traces,
        Group::Visualizations,
    ];
    pub fn title(self) -> &'static str {
        crate::i18n::tr(match self {
            Group::Programs => "Programs and blocks",
            Group::Libraries => "Libraries",
            Group::DataSources => "Data Sources",
            Group::Extensions => "Extensions on the PLC",
            Group::Alarms => "Alarms",
            Group::Recipes => "Recipes",
            Group::Traces => "Traces",
            Group::Visualizations => "Visualizations",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Main,
    Object(usize),
    /// Locked library objects of the template, by the library's id.
    Library(String),
    Catalog(usize),
    Alarms,
    DataSource(usize),
    Broker(usize),
    Extension(usize),
    Recipe(usize),
    Trace(usize),
    Visualization(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    New,
    /// The name is taken in the project: the part comes in under a name of its own.
    Renamed,
    /// In the project already, the same: left out.
    Present,
    /// Cannot come in, for the reason given.
    Blocked(String),
}

#[derive(Clone, Debug)]
pub(crate) struct Item {
    pub part: Part,
    pub group: Group,
    /// The name in the template.
    pub original: String,
    /// The name in the project (the user may change it).
    pub name: String,
    /// What the part is, in a few words.
    pub detail: String,
    pub chosen: bool,
    pub state: State,
}
impl Item {
    fn new(
        part: Part,
        group: Group,
        original: &str,
        name: String,
        detail: String,
        state: State,
    ) -> Self {
        let chosen = matches!(state, State::New | State::Renamed);
        Self {
            part,
            group,
            original: original.to_owned(),
            name,
            detail,
            chosen,
            state,
        }
    }
    /// Whether it comes in when the user imports.
    pub fn imported(&self) -> bool {
        self.chosen && matches!(self.state, State::New | State::Renamed)
    }
    /// Whether the user can change its name.
    pub fn renamable(&self) -> bool {
        matches!(self.state, State::New | State::Renamed)
            && !matches!(
                self.part,
                Part::Library(_) | Part::Catalog(_) | Part::Alarms | Part::Extension(_)
            )
    }
}

/// `base`, else `base2`, `base3` … that is not among `taken` (case does not count).
pub(crate) fn free_name(base: &str, taken: &[String]) -> String {
    let is_taken = |name: &str| taken.iter().any(|t| t.eq_ignore_ascii_case(name));
    if !is_taken(base) {
        return base.to_owned();
    }
    (2..)
        .map(|n| format!("{base}{n}"))
        .find(|name| !is_taken(name))
        .unwrap()
}

/// The name of the program a template's main program becomes: its name as an identifier.
pub(crate) fn program_name(label: &str) -> String {
    let mut name: String = procerion_codegen::injected::identifier(label)
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        })
        .collect::<String>()
        .chars()
        .take(40)
        .collect();
    if name.is_empty()
        || name.starts_with(|c: char| c.is_ascii_digit())
        || name.eq_ignore_ascii_case("Main")
    {
        name = format!("Imported{name}");
    }
    name
}

/// The text an object is compared by.
fn object_text(object: &Object) -> String {
    format!("{}\n{}", object.source.trim(), object.declarations.trim())
}
fn same_text(a: &str, b: &str) -> bool {
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    words(a) == words(b)
}

/// What can be imported from `source` into `target`, with names that are free there.
pub(crate) fn plan(source: &Source, target: &Target) -> Vec<Item> {
    let tr = crate::i18n::tr;
    let mut items = Vec::new();
    let mut taken: Vec<String> = target.objects.iter().map(|o| o.name.clone()).collect();
    taken.push("Main".into());
    if source.main.is_some() {
        let name = free_name(&program_name(&source.label), &taken);
        taken.push(name.clone());
        items.push(Item::new(
            Part::Main,
            Group::Programs,
            "Main",
            name,
            tr("The main program, as a program of its own").into(),
            State::New,
        ));
    }
    for (index, object) in source.objects.iter().enumerate() {
        if object.kind.is_member() {
            continue;
        }
        if let Some(lock) = &object.library {
            if items
                .iter()
                .any(|item: &Item| item.part == Part::Library(lock.id.clone()))
            {
                continue;
            }
            let label = format!("{} {}", lock.id, lock.version);
            let state = library_state(&lock.id, &lock.version, target);
            items.push(Item::new(
                Part::Library(lock.id.clone()),
                Group::Libraries,
                &label,
                label.clone(),
                tr("Library").into(),
                state,
            ));
            continue;
        }
        let detail = format!("{} · {}", object.kind.short(), object.language.label());
        let (name, state) = match target
            .objects
            .iter()
            .find(|o| o.name.eq_ignore_ascii_case(&object.name))
        {
            Some(existing)
                if existing.kind == object.kind
                    && same_text(&existing.text, &object_text(object)) =>
            {
                (object.name.clone(), State::Present)
            }
            Some(_) => (free_name(&object.name, &taken), State::Renamed),
            None => (object.name.clone(), State::New),
        };
        taken.push(name.clone());
        items.push(Item::new(
            Part::Object(index),
            Group::Programs,
            &object.name,
            name,
            detail,
            state,
        ));
    }
    for (index, library) in source.catalog.iter().enumerate() {
        if items
            .iter()
            .any(|item| item.part == Part::Library(library.id.clone()))
        {
            continue;
        }
        let label = format!("{} {}", library.id, library.version);
        items.push(Item::new(
            Part::Catalog(index),
            Group::Libraries,
            &label,
            label.clone(),
            tr("Library of the library catalogue").into(),
            library_state(&library.id, &library.version, target),
        ));
    }
    let mut data_names: Vec<String> = target
        .data
        .sources
        .iter()
        .map(|s| s.name.clone())
        .chain(target.data.brokers.iter().map(|b| b.name.clone()))
        .collect();
    for (index, data) in source.data.sources.iter().enumerate() {
        let (name, state) = named(&data.name, &mut data_names);
        items.push(Item::new(
            Part::DataSource(index),
            Group::DataSources,
            &data.name,
            name,
            tr("Web source").into(),
            state,
        ));
    }
    for (index, broker) in source.data.brokers.iter().enumerate() {
        let (name, state) = named(&broker.name, &mut data_names);
        items.push(Item::new(
            Part::Broker(index),
            Group::DataSources,
            &broker.name,
            name,
            tr("MQTT broker").into(),
            state,
        ));
    }
    for (index, setup) in source.extensions.iter().enumerate() {
        let state = if target.extensions.iter().any(|used| used.id == setup.id) {
            State::Blocked(tr("The controller has this extension set up already.").into())
        } else {
            State::New
        };
        let detail = if setup.summary.is_empty() {
            tr("Extension setup").to_owned()
        } else {
            setup.summary.clone()
        };
        items.push(Item::new(
            Part::Extension(index),
            Group::Extensions,
            &setup.id,
            setup.id.clone(),
            detail,
            state,
        ));
    }
    if !source.alarms.alarms.is_empty() {
        let label = crate::i18n::format("{} alarms", &[&source.alarms.alarms.len().to_string()]);
        items.push(Item::new(
            Part::Alarms,
            Group::Alarms,
            &label,
            label.clone(),
            tr("The alarm configuration").into(),
            State::New,
        ));
    }
    let mut recipe_names: Vec<String> = target.recipes.iter().map(|r| r.name.clone()).collect();
    for (index, recipe) in source.recipes.iter().enumerate() {
        let (name, state) = named(&recipe.name, &mut recipe_names);
        let detail = crate::i18n::format("{} recipes", &[&recipe.recipes.len().to_string()]);
        items.push(Item::new(
            Part::Recipe(index),
            Group::Recipes,
            &recipe.name,
            name,
            detail,
            state,
        ));
    }
    let mut trace_names: Vec<String> = target.traces.iter().map(|t| t.name.clone()).collect();
    for (index, trace) in source.traces.iter().enumerate() {
        let (name, state) = named(&trace.name, &mut trace_names);
        let detail = crate::i18n::format("{} channels", &[&trace.channels.len().to_string()]);
        items.push(Item::new(
            Part::Trace(index),
            Group::Traces,
            &trace.name,
            name,
            detail,
            state,
        ));
    }
    let mut visu_names: Vec<String> = target
        .visualizations
        .iter()
        .map(|v| v.name.clone())
        .collect();
    for (index, visualization) in source.visualizations.iter().enumerate() {
        let (name, state) = named(&visualization.name, &mut visu_names);
        let detail = crate::i18n::format(
            "{} elements",
            &[&visualization.design.widgets.len().to_string()],
        );
        items.push(Item::new(
            Part::Visualization(index),
            Group::Visualizations,
            &visualization.name,
            name,
            detail,
            state,
        ));
    }
    items
}
fn named(name: &str, taken: &mut Vec<String>) -> (String, State) {
    let new = free_name(name, taken);
    taken.push(new.clone());
    let state = if new == name {
        State::New
    } else {
        State::Renamed
    };
    (new, state)
}
fn library_state(id: &str, version: &str, target: &Target) -> State {
    match target.libraries.get(id) {
        Some(have) if have == version => State::Present,
        Some(have) => State::Blocked(crate::i18n::format(
            "The controller has version {} of this library. Change it in the library catalogue first.",
            &[have],
        )),
        None => State::New,
    }
}

/// The name the program `program` of the template has in the project after the import, or why
/// it has none. Empty: the first program the template's tasks call.
fn mapped(program: &str, source: &Source, items: &[Item]) -> Result<String, String> {
    let program = if program.trim().is_empty() {
        source
            .tasks
            .entries()
            .first()
            .map(|call| call.program.clone())
            .unwrap_or_else(|| "@main".into())
    } else {
        program.trim().to_owned()
    };
    if program == "@main" || (source.main.is_some() && program.eq_ignore_ascii_case("Main")) {
        return items
            .iter()
            .find(|item| item.part == Part::Main && item.imported())
            .map(|item| item.name.trim().to_owned())
            .ok_or_else(|| {
                crate::i18n::tr("It runs in the main program, which is not ticked.").to_owned()
            });
    }
    let item = items.iter().find(|item| {
        matches!(item.part, Part::Object(index) if source.objects[index].name.eq_ignore_ascii_case(&program))
    });
    match item {
        Some(item) if item.imported() => Ok(item.name.trim().to_owned()),
        Some(item) if item.state == State::Present => Ok(item.name.clone()),
        Some(_) => Err(crate::i18n::format(
            "It runs in the program {}, which is not ticked.",
            &[&program],
        )),
        None => Ok(program),
    }
}
/// The program a setting of the project's controller runs in; empty: the first task call.
fn target_program(program: &str, target: &Target) -> String {
    let program = if program.trim().is_empty() {
        target
            .tasks
            .entries()
            .first()
            .map(|call| call.program.clone())
            .unwrap_or_default()
    } else {
        program.trim().to_owned()
    };
    if program == "@main" {
        "Main".into()
    } else {
        program
    }
}

/// Why each ticked item cannot come in as it is (`None`: it can).
pub(crate) fn problems(items: &[Item], source: &Source, target: &Target) -> Vec<Option<String>> {
    let tr = crate::i18n::tr;
    let mut result = vec![None; items.len()];
    // Names: the programs and blocks share one name space, the data sources and brokers one.
    let space = |part: &Part| match part {
        Part::Main | Part::Object(_) => 0,
        Part::DataSource(_) | Part::Broker(_) => 1,
        Part::Recipe(_) => 2,
        Part::Trace(_) => 3,
        Part::Visualization(_) => 4,
        _ => 9,
    };
    for (index, item) in items.iter().enumerate() {
        if !item.imported() {
            continue;
        }
        let name = item.name.trim();
        let kind = space(&item.part);
        if kind == 9 {
            continue;
        }
        let mut taken: Vec<String> = match kind {
            0 => target
                .objects
                .iter()
                .map(|o| o.name.clone())
                .chain(["Main".to_owned()])
                .collect(),
            1 => target
                .data
                .sources
                .iter()
                .map(|s| s.name.clone())
                .chain(target.data.brokers.iter().map(|b| b.name.clone()))
                .collect(),
            2 => target.recipes.iter().map(|r| r.name.clone()).collect(),
            3 => target.traces.iter().map(|t| t.name.clone()).collect(),
            _ => target
                .visualizations
                .iter()
                .map(|v| v.name.clone())
                .collect(),
        };
        // Present objects keep their name in the project; that is the same object.
        taken.extend(
            items
                .iter()
                .enumerate()
                .filter(|(other, o)| *other != index && o.imported() && space(&o.part) == kind)
                .map(|(_, o)| o.name.trim().to_owned()),
        );
        let problem = match kind {
            0 => crate::add_device::valid_name(name, &taken)
                .err()
                .map(str::to_owned),
            _ if name.is_empty() => Some(tr("Enter a name.").to_owned()),
            _ if name.chars().count() > 64 => {
                Some(tr("A name has at most 64 characters and no control characters.").to_owned())
            }
            _ if taken.iter().any(|t| t.trim().eq_ignore_ascii_case(name)) => {
                Some(tr("The name is taken.").to_owned())
            }
            _ => None,
        };
        if problem.is_some() {
            result[index] = problem;
        }
    }
    let visualizations = items
        .iter()
        .filter(|i| i.imported() && matches!(i.part, Part::Visualization(_)))
        .count();
    if target.visualizations.len() + visualizations > plc_studio::visu_project::MAX_VISUALIZATIONS {
        for (index, item) in items.iter().enumerate() {
            if item.imported()
                && matches!(item.part, Part::Visualization(_))
                && result[index].is_none()
            {
                result[index] = Some(crate::i18n::format(
                    "A project has at most {} visualizations.",
                    &[&plc_studio::visu_project::MAX_VISUALIZATIONS.to_string()],
                ));
            }
        }
    }
    // Parts that run in a program need it, and the alarms and data sources of one controller
    // run in one program.
    let data_present = !target.data.sources.is_empty() || !target.data.brokers.is_empty();
    for (index, item) in items.iter().enumerate() {
        if !item.imported() || result[index].is_some() {
            continue;
        }
        let one_program = |program: &str, has: bool, what: &str| -> Option<String> {
            match mapped(program, source, items) {
                Err(error) => Some(error),
                Ok(new) if has => {
                    let theirs = target_program(program_of_target(what, target), target);
                    (!theirs.eq_ignore_ascii_case(&new)).then(|| {
                        crate::i18n::format(
                            "The controller's {} run in {}; these run in {}. One program holds them all.",
                            &[tr(what), &theirs, &new],
                        )
                    })
                }
                Ok(_) => None,
            }
        };
        result[index] = match &item.part {
            Part::Alarms => one_program(
                &source.alarms.program,
                !target.alarms.alarms.is_empty(),
                "alarms",
            ),
            Part::DataSource(_) | Part::Broker(_) => {
                one_program(&source.data.program, data_present, "data sources")
            }
            Part::Extension(i) => mapped(&source.extensions[*i].program, source, items).err(),
            Part::Recipe(i) if source.recipes[*i].on_plc => {
                mapped(&source.recipes[*i].program, source, items).err()
            }
            _ => None,
        };
    }
    result
}
fn program_of_target<'a>(what: &str, target: &'a Target) -> &'a str {
    if what == "alarms" {
        &target.alarms.program
    } else {
        &target.data.program
    }
}

/// A library the import adds: from the library catalogue when it is there, else as the
/// template's copies of its objects.
pub(crate) struct Library {
    pub id: String,
    pub version: String,
    pub objects: Vec<Object>,
}

/// The project's controller after the import.
pub(crate) struct Applied {
    pub objects: Vec<Object>,
    pub libraries: Vec<Library>,
    pub tasks: Tasks,
    pub alarms: alarm_config::Settings,
    pub data: data_sources::Settings,
    pub recipes: Vec<Definition>,
    pub traces: Vec<Trace>,
    pub scope_views: Vec<crate::scope_views::View>,
    pub extensions: Vec<Use>,
    pub visualizations: Vec<Visualization>,
    /// The main program's new name, when it came in.
    pub main: Option<String>,
    pub count: usize,
    pub notes: Vec<String>,
}

/// Words of `text` that are keys of `map` (upper case) become its values; a word after a dot
/// (a member) stays. For instance names in paths: `MainInstance.Mode` → `EvChargingInstance.Mode`.
pub(crate) fn swap_words(text: &str, map: &BTreeMap<String, String>) -> String {
    if map.is_empty() {
        return text.to_owned();
    }
    let word = |c: char| c == '_' || c.is_ascii_alphanumeric();
    let mut out = String::with_capacity(text.len());
    let mut start: Option<usize> = None;
    let mut previous: Option<char> = None;
    let mut before_word: Option<char> = None;
    for (index, c) in text
        .char_indices()
        .chain(std::iter::once((text.len(), ' ')))
    {
        let inside = index < text.len() && word(c);
        match (start, inside) {
            (None, true) => {
                start = Some(index);
                before_word = previous;
            }
            (Some(from), false) => {
                let found = &text[from..index];
                match map.get(&found.to_ascii_uppercase()) {
                    Some(new) if before_word != Some('.') => out.push_str(new),
                    _ => out.push_str(found),
                }
                start = None;
                if index < text.len() {
                    out.push(c);
                }
            }
            (None, false) => {
                if index < text.len() {
                    out.push(c);
                }
            }
            (Some(_), true) => {}
        }
        previous = Some(c);
    }
    out
}

/// Identifiers of ST `text` that are keys of `map` (upper case) become its values; comments,
/// strings and members after a dot stay.
pub(crate) fn rename_st(text: &str, map: &BTreeMap<String, String>) -> String {
    if map.is_empty() {
        return text.to_owned();
    }
    use procerion_codegen::lex::{lex, Dialect, Kind as Token};
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for token in lex(text, Dialect::Codesys) {
        if token.kind != Token::Identifier {
            continue;
        }
        let range = token.bytes.clone();
        if text[..range.start].trim_end().ends_with('.') {
            continue;
        }
        if let Some(new) = map.get(&text[range.clone()].to_ascii_uppercase()) {
            out.push_str(&text[last..range.start]);
            out.push_str(new);
            last = range.end;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// `value` with its strings changed by `change(key, text)` (`None`: unchanged), through its
/// TOML form; unchanged when that cannot be made.
fn rewrite<T>(value: &T, change: &dyn Fn(&str, &str) -> Option<String>) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + Clone,
{
    fn walk(value: &mut toml::Value, key: &str, change: &dyn Fn(&str, &str) -> Option<String>) {
        match value {
            toml::Value::String(text) => {
                if let Some(new) = change(key, text) {
                    *text = new;
                }
            }
            toml::Value::Array(values) => values.iter_mut().for_each(|v| walk(v, key, change)),
            toml::Value::Table(table) => table.iter_mut().for_each(|(k, v)| walk(v, k, change)),
            _ => {}
        }
    }
    let Ok(mut tree) = toml::Value::try_from(value) else {
        return value.clone();
    };
    walk(&mut tree, "", change);
    tree.try_into().unwrap_or_else(|_| value.clone())
}
fn changed(old: &str, new: String) -> Option<String> {
    (new != old).then_some(new)
}

/// A copy of `object` for `owner` named `name`, with the names in `map` changed in its code and
/// diagrams. A library object is copied as it is (its lock holds its text).
pub(crate) fn copy_object(
    object: &Object,
    owner: Option<u64>,
    name: &str,
    map: &BTreeMap<String, String>,
) -> Object {
    let mut copy = Object::new(owner, name.to_owned(), object.kind, object.language, "BOOL");
    copy.library = object.library.clone();
    let map = if object.library.is_some() {
        &BTreeMap::new()
    } else {
        map
    };
    copy.source = rename_st(&object.source, map);
    copy.declarations = rename_st(&object.declarations, map);
    copy.parent = object.parent.as_ref().map(|parent| {
        map.get(&parent.to_ascii_uppercase())
            .cloned()
            .unwrap_or_else(|| parent.clone())
    });
    let words = |_: &str, text: &str| changed(text, swap_words(text, map));
    copy.fbd.document = rewrite(&object.fbd.document, &words);
    copy.ladder = rewrite(&object.ladder, &words);
    copy.sfc = rewrite(&object.sfc, &words);
    copy
}

/// The project's controller with the ticked items of `source` in it, for the controller `owner`.
pub(crate) fn apply(
    source: &Source,
    items: &[Item],
    target: &Target,
    owner: u64,
) -> Result<Applied, String> {
    if let Some(problem) = problems(items, source, target).into_iter().flatten().next() {
        return Err(problem);
    }
    let tr = crate::i18n::tr;
    let mut notes = Vec::new();
    let imported = |part: &Part| {
        items
            .iter()
            .find(|item| &item.part == part && item.imported())
    };
    // New names of programs and blocks, for the code that uses them.
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for item in items {
        if let Part::Object(index) = item.part {
            let object = &source.objects[index];
            if (item.imported() || item.state == State::Present) && item.name.trim() != object.name
            {
                names.insert(
                    object.name.to_ascii_uppercase(),
                    item.name.trim().to_owned(),
                );
            }
        }
    }
    let main = imported(&Part::Main).map(|item| item.name.trim().to_owned());
    // The programs that come in get the calls the template's tasks had, with instance names
    // that are free in the project; paths follow a renamed instance.
    let mut programs: Vec<(String, String)> = Vec::new();
    if let Some(name) = &main {
        programs.push(("@main".into(), name.clone()));
    }
    for item in items.iter().filter(|item| item.imported()) {
        if let Part::Object(index) = item.part {
            if source.objects[index].kind == Kind::Program {
                programs.push((
                    source.objects[index].name.clone(),
                    item.name.trim().to_owned(),
                ));
            }
        }
    }
    let mut tasks = target.tasks.clone();
    let mut used: Vec<String> = tasks
        .entries()
        .iter()
        .map(|call| call.instance.to_ascii_uppercase())
        .collect();
    let mut instances: BTreeMap<String, String> = BTreeMap::new();
    let mut added_tasks: Vec<usize> = Vec::new();
    for (old, new) in &programs {
        let mut calls: Vec<(Option<Task>, Call)> = Vec::new();
        for (index, task) in source.tasks.tasks().into_iter().enumerate() {
            for call in source.tasks.calls_of(index) {
                let same = if old == "@main" {
                    call.program == "@main"
                } else {
                    call.program.eq_ignore_ascii_case(old)
                };
                if same {
                    calls.push((Some(task.clone()), call));
                }
            }
        }
        if calls.is_empty() {
            if old != "@main" {
                notes.push(crate::i18n::format(
                    "{}: no task calls it in the template; add a call in the task configuration.",
                    &[new],
                ));
                continue;
            }
            calls.push((
                None,
                Call {
                    program: "@main".into(),
                    instance: "MainInstance".into(),
                },
            ));
        }
        for (task, call) in calls {
            let instance = if used.contains(&call.instance.to_ascii_uppercase()) {
                let base = format!("{new}Instance");
                free_name(&base, &used)
            } else {
                call.instance.clone()
            };
            used.push(instance.to_ascii_uppercase());
            if instance != call.instance {
                instances.insert(call.instance.to_ascii_uppercase(), instance.clone());
            }
            let place = match &task {
                Some(task) => match tasks
                    .tasks()
                    .iter()
                    .position(|t| t.name.eq_ignore_ascii_case(&task.name))
                {
                    Some(place) => place,
                    None if tasks.task_count() < MAX_TASKS => {
                        tasks.more.push(Task {
                            calls: Vec::new(),
                            ..task.clone()
                        });
                        added_tasks.push(tasks.task_count() - 1);
                        tasks.task_count() - 1
                    }
                    None => {
                        notes.push(crate::i18n::format(
                            "The task {} did not fit; {} runs in the first task.",
                            &[&task.name, new],
                        ));
                        0
                    }
                },
                None => 0,
            };
            let mut list = tasks.calls_of(place);
            list.push(Call {
                program: new.clone(),
                instance,
            });
            tasks.set_calls_of(place, list);
        }
    }
    for index in added_tasks {
        if let Some(mut task) = tasks.task(index) {
            task.event = swap_words(&task.event, &instances);
            tasks.set_task(index, task);
        }
    }
    let paths = |text: &str| swap_words(text, &instances);
    let in_paths = |_: &str, text: &str| changed(text, paths(text));

    let mut count = 0;
    let mut objects = Vec::new();
    if let (Some(name), Some(text)) = (&main, &source.main) {
        let mut map = names.clone();
        map.insert("MAIN".into(), name.clone());
        let mut program = Object::new(
            Some(owner),
            name.clone(),
            Kind::Program,
            Language::St,
            "BOOL",
        );
        program.source = rename_st(text, &map);
        objects.push(program);
        count += 1;
    }
    for item in items.iter().filter(|item| item.imported()) {
        let Part::Object(index) = item.part else {
            continue;
        };
        let object = &source.objects[index];
        objects.push(copy_object(object, Some(owner), item.name.trim(), &names));
        count += 1;
        for member in source.objects.iter().filter(|member| {
            member.kind.is_member()
                && member
                    .parent
                    .as_deref()
                    .is_some_and(|parent| parent.eq_ignore_ascii_case(&object.name))
        }) {
            objects.push(copy_object(member, Some(owner), &member.name, &names));
        }
    }
    let mut libraries = Vec::new();
    for item in items.iter().filter(|item| item.imported()) {
        match &item.part {
            Part::Library(id) => {
                let copies: Vec<Object> = source
                    .objects
                    .iter()
                    .filter(|o| o.library.as_ref().is_some_and(|lock| &lock.id == id))
                    .map(|o| copy_object(o, Some(owner), &o.name, &BTreeMap::new()))
                    .collect();
                let version = source
                    .objects
                    .iter()
                    .find_map(|o| o.library.as_ref().filter(|l| &l.id == id))
                    .map(|l| l.version.clone())
                    .unwrap_or_default();
                libraries.push(Library {
                    id: id.clone(),
                    version,
                    objects: copies,
                });
            }
            Part::Catalog(index) => {
                let library = &source.catalog[*index];
                libraries.push(Library {
                    id: library.id.clone(),
                    version: library.version.clone(),
                    objects: Vec::new(),
                });
            }
            _ => {}
        }
    }

    let mut alarms = target.alarms.clone();
    if imported(&Part::Alarms).is_some() {
        if alarms.alarms.is_empty() {
            alarms.program = mapped(&source.alarms.program, source, items)?;
        }
        for language in &source.alarms.languages {
            if !alarms.languages.contains(language) {
                alarms.languages.push(language.clone());
            }
        }
        for alarm in &source.alarms.alarms {
            if alarms
                .alarms
                .iter()
                .any(|a| a.name.eq_ignore_ascii_case(&alarm.name))
            {
                notes.push(crate::i18n::format(
                    "The alarm {} is in the project already; left out.",
                    &[&alarm.name],
                ));
                continue;
            }
            alarms.alarms.push(rewrite(alarm, &in_paths));
            count += 1;
        }
    }

    let mut data = target.data.clone();
    let data_items: Vec<&Item> = items
        .iter()
        .filter(|i| i.imported() && matches!(i.part, Part::DataSource(_) | Part::Broker(_)))
        .collect();
    if !data_items.is_empty() && data.sources.is_empty() && data.brokers.is_empty() {
        data.program = mapped(&source.data.program, source, items)?;
    }
    for item in data_items {
        match item.part {
            Part::DataSource(index) => {
                let mut copy = rewrite(&source.data.sources[index], &in_paths);
                copy.name = item.name.trim().to_owned();
                data.sources.push(copy);
            }
            Part::Broker(index) => {
                let mut copy = rewrite(&source.data.brokers[index], &in_paths);
                copy.name = item.name.trim().to_owned();
                data.brokers.push(copy);
            }
            _ => {}
        }
        count += 1;
    }

    let mut extensions = target.extensions.clone();
    for item in items.iter().filter(|i| i.imported()) {
        if let Part::Extension(index) = item.part {
            let setup = &source.extensions[index];
            let mut copy = setup.clone();
            copy.program = mapped(&setup.program, source, items)?;
            copy.setup = paths(&setup.setup);
            copy.service = None;
            extensions.push(copy);
            count += 1;
        }
    }

    let mut recipe_names: BTreeMap<String, String> = BTreeMap::new();
    let mut recipes = target.recipes.clone();
    for item in items.iter().filter(|i| i.imported()) {
        if let Part::Recipe(index) = item.part {
            let definition = &source.recipes[index];
            let mut copy = rewrite(definition, &in_paths);
            copy.name = item.name.trim().to_owned();
            if definition.on_plc || !definition.program.trim().is_empty() {
                copy.program = mapped(&definition.program, source, items)?;
            }
            if copy.name != definition.name {
                recipe_names.insert(definition.name.clone(), copy.name.clone());
            }
            recipes.push(copy);
            count += 1;
        }
    }

    // A trace brings the view of its own that it opens with.
    let mut scope_views = target.scope_views.clone();
    let mut traces = target.traces.clone();
    let task_names: Vec<String> = tasks
        .tasks()
        .iter()
        .map(|t| t.name.to_ascii_uppercase())
        .collect();
    for item in items.iter().filter(|i| i.imported()) {
        if let Part::Trace(index) = item.part {
            let mut copy = rewrite(&source.traces[index], &in_paths);
            copy.name = item.name.trim().to_owned();
            if copy
                .task
                .as_ref()
                .is_some_and(|task| !task_names.contains(&task.to_ascii_uppercase()))
            {
                copy.task = None;
            }
            if let Some(board) = copy.view.as_mut().map(|view| &mut view.board) {
                let brought = source.traces[index]
                    .view
                    .as_ref()
                    .and_then(|v| v.board.as_ref());
                let own =
                    brought.and_then(|name| source.scope_views.iter().find(|v| v.name == *name));
                *board = own.and_then(|view| {
                    let mut view = rewrite(view, &in_paths);
                    if !scope_views.contains(&view) {
                        if scope_views.len() >= crate::scope_views::MAX_VIEWS {
                            return None;
                        }
                        let names: Vec<String> =
                            scope_views.iter().map(|v| v.name.clone()).collect();
                        let taken = |name: &str| names.iter().any(|n| n.eq_ignore_ascii_case(name));
                        if taken(&view.name) {
                            let base = view.name.clone();
                            view.name = (2..)
                                .map(|n| format!("{base} {n}"))
                                .find(|name| !taken(name))?;
                        }
                        scope_views.push(view.clone());
                    }
                    Some(view.name)
                });
            }
            traces.push(copy);
            count += 1;
        }
    }

    let mut visualizations = target.visualizations.clone();
    for item in items.iter().filter(|i| i.imported()) {
        if let Part::Visualization(index) = item.part {
            let original = &source.visualizations[index];
            let design = rewrite(&original.design, &|key: &str, text: &str| {
                if key == "plc_recipes" {
                    return recipe_names.get(text).cloned();
                }
                in_paths(key, text)
            });
            let name = item.name.trim().to_owned();
            visualizations.push(Visualization {
                id: plc_studio::visu_project::unique_id(&visualizations, &name),
                name,
                instances: original.instances.clone(),
                design,
            });
            count += 1;
        }
    }
    if !instances.is_empty() {
        let renamed: Vec<String> = instances
            .iter()
            .map(|(old, new)| format!("{old} → {new}"))
            .collect();
        notes.push(format!("{} {}", tr("Instances:"), renamed.join(", ")));
    }
    Ok(Applied {
        objects,
        libraries,
        tasks,
        alarms,
        data,
        recipes,
        traces,
        scope_views,
        extensions,
        visualizations,
        main,
        count,
        notes,
    })
}

/// The open Import from template window.
pub struct Dialog {
    templates: Vec<Template>,
    errors: Vec<String>,
    template: Option<usize>,
    sources: Vec<Source>,
    source: usize,
    items: Vec<Item>,
    error: String,
    search: String,
}

impl Studio {
    /// What the selected controller has, for the import.
    pub(crate) fn import_target(&self, device: u64) -> Option<Target> {
        let instance = self.instances.iter().find(|d| d.id == device)?;
        let runtime = &instance.runtime;
        let owned = || self.objects.iter().filter(move |o| o.owner == Some(device));
        Some(Target {
            objects: owned()
                .filter(|o| !o.kind.is_member() && o.library.is_none())
                .map(|o| Existing {
                    name: o.name.clone(),
                    kind: o.kind,
                    text: object_text(o),
                })
                .collect(),
            libraries: owned()
                .filter_map(|o| {
                    o.library
                        .as_ref()
                        .map(|lock| (lock.id.clone(), lock.version.clone()))
                })
                .collect(),
            tasks: runtime.task.clone(),
            alarms: runtime.alarms.clone().unwrap_or_default(),
            data: runtime.data_sources.clone().unwrap_or_default(),
            recipes: runtime.recipes.clone(),
            traces: runtime.scope.traces.clone(),
            scope_views: runtime.scope.boards.views.clone(),
            extensions: runtime.extensions.clone(),
            visualizations: self.visualization_list().to_vec(),
        })
    }

    /// The controllers a template offers, each as a [`Source`].
    pub(crate) fn template_import_sources(
        &self,
        template: &Template,
    ) -> Result<Vec<Source>, String> {
        let name = template.manifest.name_in(crate::i18n::code()).to_owned();
        if let Some(project) = &template.manifest.project {
            let path = template.asset(project)?;
            let ((main, _, _, devices, objects, tasks, information), _) =
                self.prepare_project_with_notes(&path)?;
            let visualizations = information
                .map(|info| info.visualizations)
                .unwrap_or_default();
            let copies = |owner: Option<u64>| -> Vec<Object> {
                objects
                    .iter()
                    .filter(|o| o.owner == owner || o.owner.is_none())
                    .map(|o| copy_object(o, None, &o.name, &BTreeMap::new()))
                    .collect()
            };
            if devices.is_empty() {
                return Ok(vec![Source {
                    label: name,
                    main: (!main.trim().is_empty()).then_some(main),
                    objects: copies(None),
                    tasks,
                    alarms: Default::default(),
                    data: Default::default(),
                    recipes: Vec::new(),
                    traces: Vec::new(),
                    scope_views: Vec::new(),
                    extensions: Vec::new(),
                    visualizations,
                    catalog: Vec::new(),
                }]);
            }
            let several = devices.len() > 1;
            return Ok(devices
                .into_iter()
                .map(|device| Source {
                    label: if several {
                        format!("{name} · {}", device.name)
                    } else {
                        name.clone()
                    },
                    main: (!device.main.trim().is_empty()).then(|| device.main.clone()),
                    objects: copies(Some(device.id)),
                    tasks: device.runtime.task.clone(),
                    alarms: device.runtime.alarms.clone().unwrap_or_default(),
                    data: device.runtime.data_sources.clone().unwrap_or_default(),
                    recipes: device.runtime.recipes.clone(),
                    traces: device.runtime.scope.traces.clone(),
                    scope_views: device.runtime.scope.boards.views.clone(),
                    extensions: device.runtime.extensions.clone(),
                    visualizations: visualizations.clone(),
                    catalog: Vec::new(),
                })
                .collect());
        }
        let models = self.runtimes.models();
        let prepared = template.prepare(
            &project_templates::Choices::defaults(&template.manifest),
            &models,
        )?;
        let main = prepared
            .hardware
            .first()
            .and_then(|device| prepared.device_main.get(&device.name).cloned())
            .unwrap_or(prepared.main);
        let first = if prepared.hardware.is_empty() {
            None
        } else {
            Some(1)
        };
        Ok(vec![Source {
            label: name,
            main: (!main.trim().is_empty()).then_some(main),
            objects: prepared
                .objects
                .into_iter()
                .filter(|o| o.owner == first)
                .collect(),
            tasks: Tasks {
                program: None,
                calls: Vec::new(),
                more: Vec::new(),
                ..Tasks::default()
            },
            alarms: Default::default(),
            data: Default::default(),
            recipes: Vec::new(),
            traces: Vec::new(),
            scope_views: Vec::new(),
            extensions: Vec::new(),
            visualizations: Vec::new(),
            catalog: prepared.catalog,
        }])
    }

    /// File → Import from template …
    pub(super) fn begin_template_import(&mut self) {
        let Some(device) = self.active_device else {
            self.project_message = crate::i18n::tr(
                "Select a controller in the project tree first: the template's parts come onto it.",
            )
            .into();
            return;
        };
        if !self.instances.iter().any(|d| d.id == device) {
            return;
        }
        let (templates, errors) =
            project_templates::discover_all(&crate::user_templates::roots(), |_, _| {});
        self.template_import = Some(Dialog {
            templates,
            errors,
            template: None,
            sources: Vec::new(),
            source: 0,
            items: Vec::new(),
            error: String::new(),
            search: String::new(),
        });
    }

    fn choose_import_template(dialog: &mut Dialog, studio: &Studio, device: u64, index: usize) {
        dialog.template = Some(index);
        dialog.source = 0;
        dialog.items.clear();
        dialog.error.clear();
        match studio.template_import_sources(&dialog.templates[index]) {
            Ok(sources) => {
                dialog.sources = sources;
                Self::plan_import(dialog, studio, device);
            }
            Err(error) => {
                dialog.sources.clear();
                dialog.error = error;
            }
        }
    }
    fn plan_import(dialog: &mut Dialog, studio: &Studio, device: u64) {
        dialog.items = match (
            dialog.sources.get(dialog.source),
            studio.import_target(device),
        ) {
            (Some(source), Some(target)) => plan(source, &target),
            _ => Vec::new(),
        };
    }

    /// Brings the applied import into the project.
    pub(crate) fn take_import(&mut self, applied: Applied, device: u64, label: &str) {
        let mut notes = applied.notes;
        let before = self.active_device;
        self.active_device = Some(device);
        let base = crate::start_screen::catalogue_base();
        let mut libraries = 0;
        for library in applied.libraries {
            if self.library_version_in_target(&library.id).is_some() {
                continue;
            }
            match crate::library_view::catalogue_package(&base, &library.id, &library.version) {
                Ok(package) => match self.add_library_with_requirements(&package, &base) {
                    Ok(_) => libraries += 1,
                    Err(error) => notes.push(format!(
                        "{} {}: {}",
                        library.id,
                        library.version,
                        crate::i18n::tr(&error)
                    )),
                },
                Err(_) if !library.objects.is_empty() => {
                    self.objects.extend(library.objects);
                    libraries += 1;
                }
                Err(error) => notes.push(error),
            }
        }
        self.active_device = before;
        self.objects.extend(applied.objects);
        if let Some(instance) = self.instances.iter_mut().find(|d| d.id == device) {
            let runtime = &mut instance.runtime;
            runtime.task = applied.tasks;
            let alarms_set = applied.alarms != alarm_config::Settings::default();
            runtime.alarms = if alarms_set || runtime.alarms.is_some() {
                Some(applied.alarms)
            } else {
                None
            };
            let data_set = applied.data != data_sources::Settings::default();
            runtime.data_sources = if data_set || runtime.data_sources.is_some() {
                Some(applied.data)
            } else {
                None
            };
            runtime.recipes = applied.recipes;
            runtime.scope.traces = applied.traces;
            runtime.scope.boards.views = applied.scope_views;
            runtime.extensions = applied.extensions;
        }
        let name = self.project_name();
        let info = self
            .project_info
            .get_or_insert_with(|| crate::project_info::Information::new(name));
        info.visualizations = applied.visualizations;
        self.project_dirty = true;
        self.dirty_checked = None;
        let mut message = crate::i18n::format(
            "Imported from {}: {} parts, {} libraries.",
            &[label, &applied.count.to_string(), &libraries.to_string()],
        );
        if let Some(main) = &applied.main {
            message.push(' ');
            message.push_str(&crate::i18n::format(
                "The main program is now the program {}.",
                &[main],
            ));
        }
        for note in notes {
            message.push_str(" · ");
            message.push_str(&note);
        }
        self.project_message = message;
    }

    pub(super) fn template_import_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.template_import.take() else {
            return;
        };
        let Some(device) = self
            .active_device
            .filter(|id| self.instances.iter().any(|d| d.id == *id))
        else {
            return;
        };
        let tr = crate::i18n::tr;
        let device_name = self
            .instances
            .iter()
            .find(|d| d.id == device)
            .map(|d| d.name.clone())
            .unwrap_or_default();
        let language = crate::i18n::code();
        let mut open = true;
        let mut close = false;
        let mut import = false;
        let mut choose: Option<usize> = None;
        let mut replan = false;
        egui::Window::new(tr("Import from template"))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .id(egui::Id::unique("template-import"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([860.0, 560.0])
            .show(ctx, |ui| {
                ui.label(crate::i18n::format(
                    "The ticked parts come onto {}.",
                    &[&device_name],
                ));
                ui.separator();
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(240.0, ui.available_height()),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.add(
                                crate::theme::field(&mut dialog.search)
                                    .hint_text(crate::theme::hint(tr("Søk")))
                                    .desired_width(242.0),
                            );
                            egui::ScrollArea::vertical()
                                .id_salt("import-templates")
                                .show(ui, |ui| {
                                    let search = dialog.search.trim().to_lowercase();
                                    for (index, template) in dialog.templates.iter().enumerate() {
                                        if !search.is_empty()
                                            && !template.manifest.matches(&search, language)
                                        {
                                            continue;
                                        }
                                        let selected = dialog.template == Some(index);
                                        if ui
                                            .selectable_label(
                                                selected,
                                                template.manifest.name_in(language),
                                            )
                                            .on_hover_text(
                                                template.manifest.description_in(language),
                                            )
                                            .clicked()
                                            && !selected
                                        {
                                            choose = Some(index);
                                        }
                                    }
                                    for error in &dialog.errors {
                                        ui.small(
                                            egui::RichText::new(error).color(theme::warning()),
                                        );
                                    }
                                });
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        if !dialog.error.is_empty() {
                            ui.colored_label(theme::error(), &dialog.error);
                        }
                        if dialog.template.is_none() {
                            ui.label(tr("Choose a template on the left."));
                            return;
                        }
                        if dialog.sources.len() > 1 {
                            let before = dialog.source;
                            egui::ComboBox::from_label(tr("From the controller"))
                                .selected_text(dialog.sources[dialog.source].label.clone())
                                .show_ui(ui, |ui| {
                                    for (index, source) in dialog.sources.iter().enumerate() {
                                        ui.selectable_value(
                                            &mut dialog.source,
                                            index,
                                            source.label.clone(),
                                        );
                                    }
                                });
                            replan = before != dialog.source;
                        }
                        let Some(source) = dialog.sources.get(dialog.source) else {
                            return;
                        };
                        let Some(target) = self.import_target(device) else {
                            return;
                        };
                        if dialog.items.is_empty() {
                            ui.label(tr("The template has nothing to import."));
                            return;
                        }
                        let problems = problems(&dialog.items, source, &target);
                        ui.horizontal(|ui| {
                            if ui.small_button(tr("Tick all")).clicked() {
                                dialog
                                    .items
                                    .iter_mut()
                                    .filter(|i| matches!(i.state, State::New | State::Renamed))
                                    .for_each(|i| i.chosen = true);
                            }
                            if ui.small_button(tr("Tick none")).clicked() {
                                dialog.items.iter_mut().for_each(|i| i.chosen = false);
                            }
                        });
                        egui::ScrollArea::vertical()
                            .id_salt("import-items")
                            .max_height(ui.available_height() - 40.0)
                            .show(ui, |ui| {
                                for group in Group::ALL {
                                    if !dialog.items.iter().any(|i| i.group == group) {
                                        continue;
                                    }
                                    ui.add_space(4.0);
                                    ui.strong(group.title());
                                    for (index, item) in dialog
                                        .items
                                        .iter_mut()
                                        .enumerate()
                                        .filter(|(_, i)| i.group == group)
                                    {
                                        ui.horizontal_wrapped(|ui| {
                                            let open =
                                                matches!(item.state, State::New | State::Renamed);
                                            ui.add_enabled(
                                                open,
                                                egui::Checkbox::new(
                                                    &mut item.chosen,
                                                    &item.original,
                                                ),
                                            );
                                            if item.renamable()
                                                && item.chosen
                                                && (item.state == State::Renamed
                                                    || item.part == Part::Main
                                                    || item.name != item.original)
                                            {
                                                ui.label("→");
                                                ui.add(
                                                    crate::theme::field(&mut item.name)
                                                        .desired_width(192.0),
                                                );
                                            }
                                            ui.small(
                                                egui::RichText::new(&item.detail)
                                                    .color(theme::muted()),
                                            );
                                            match &item.state {
                                                State::Present => {
                                                    ui.small(
                                                        egui::RichText::new(tr(
                                                            "In the project already",
                                                        ))
                                                        .color(theme::muted()),
                                                    );
                                                }
                                                State::Renamed => {
                                                    ui.small(
                                                        egui::RichText::new(tr(
                                                            "The name is taken in the project",
                                                        ))
                                                        .color(theme::warning()),
                                                    );
                                                }
                                                State::Blocked(reason) => {
                                                    ui.small(
                                                        egui::RichText::new(reason)
                                                            .color(theme::warning()),
                                                    );
                                                }
                                                State::New => {}
                                            }
                                            if let Some(problem) =
                                                problems[index].as_ref().filter(|_| item.imported())
                                            {
                                                ui.small(
                                                    egui::RichText::new(problem)
                                                        .color(theme::error()),
                                                );
                                            }
                                        });
                                    }
                                }
                            });
                        ui.separator();
                        let chosen = dialog.items.iter().filter(|i| i.imported()).count();
                        let blocked = problems
                            .iter()
                            .zip(&dialog.items)
                            .any(|(p, i)| p.is_some() && i.imported());
                        crate::page::dialog_buttons(ui, |ui| {
                            if crate::page::primary(
                                ui,
                                chosen > 0 && !blocked,
                                &crate::i18n::format("Import {} parts", &[&chosen.to_string()]),
                            )
                            .clicked()
                            {
                                import = true;
                            }
                            if ui.button(tr("Avbryt")).clicked() {
                                close = true;
                            }
                        });
                    });
                });
            });
        if let Some(index) = choose {
            Self::choose_import_template(&mut dialog, self, device, index);
        } else if replan {
            Self::plan_import(&mut dialog, self, device);
        }
        if import {
            let result = match (
                dialog.sources.get(dialog.source),
                self.import_target(device),
            ) {
                (Some(source), Some(target)) => apply(source, &dialog.items, &target, device)
                    .map(|applied| (applied, source.label.clone())),
                _ => Err(tr("The controller is gone.").into()),
            };
            match result {
                Ok((applied, label)) => {
                    self.take_import(applied, device, &label);
                    return;
                }
                Err(error) => dialog.error = error,
            }
        }
        if open && !close {
            self.template_import = Some(dialog);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn template(folder: &str) -> Template {
        Template::load(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../templates")
                .join(folder)
                .join("template.toml"),
        )
        .unwrap()
    }
    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_ascii_uppercase(), b.to_string()))
            .collect()
    }

    #[test]
    fn words_and_identifiers_are_renamed_but_not_members_comments_or_strings() {
        let instances = map(&[("MainInstance", "EvChargingInstance")]);
        assert_eq!(
            swap_words("MainInstance.Prices.Times", &instances),
            "EvChargingInstance.Prices.Times"
        );
        assert_eq!(
            swap_words("NOT mainInstance.A AND X.MainInstance", &instances),
            "NOT EvChargingInstance.A AND X.MainInstance"
        );
        assert_eq!(swap_words("MainInstance2.A", &instances), "MainInstance2.A");
        let names = map(&[("Main", "EvCharging"), ("FB_A", "FB_A2")]);
        let text = "PROGRAM Main (* Main *)\nVAR a : FB_A; s : STRING := 'FB_A'; END_VAR\nx := y.FB_A;\nEND_PROGRAM\n";
        assert_eq!(
            rename_st(text, &names),
            "PROGRAM EvCharging (* Main *)\nVAR a : FB_A2; s : STRING := 'FB_A'; END_VAR\nx := y.FB_A;\nEND_PROGRAM\n"
        );
        assert_eq!(
            free_name("Prices", &["prices".into(), "Prices2".into()]),
            "Prices3"
        );
        assert_eq!(program_name("EV charging"), "EVCharging");
        assert_eq!(program_name("Hjemmebryggeri"), "Hjemmebryggeri");
        assert_eq!(program_name("1 2"), "Imported12");
        assert_eq!(
            program_name("Elbillading med strømpriser"),
            "ElbilladingMedStromPriser".replace("StromPriser", "Strompriser")
        );
    }

    /// The EV charging template comes into the home brewery: the main program becomes a
    /// program of its own with an instance of its own, and the HMI, the data source, the trace
    /// and the extension follow it; the alarms cannot run in two programs.
    #[test]
    fn a_template_comes_into_a_project_beside_what_it_has() {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances[0].id;
        studio.active_device = Some(device);
        let sources = studio
            .template_import_sources(&template("15-ev-charging"))
            .unwrap();
        assert_eq!(sources.len(), 1);
        let source = &sources[0];
        let target = studio.import_target(device).unwrap();
        let mut items = plan(source, &target);
        let main = items.iter().find(|i| i.part == Part::Main).unwrap();
        assert_eq!(main.name, program_name(&source.label));
        assert!(
            items
                .iter()
                .any(|i| matches!(i.part, Part::Library(ref id) if id.contains("energy.prices"))),
            "{items:?}"
        );
        // The brewery has its alarms in Main; the charging alarms run in the new program.
        let problems_now = problems(&items, source, &target);
        let alarms = items.iter().position(|i| i.part == Part::Alarms).unwrap();
        assert!(
            problems_now[alarms]
                .as_ref()
                .unwrap()
                .contains("One program"),
            "{problems_now:?}"
        );
        // Without the main program, what runs in it cannot come.
        let main_index = items.iter().position(|i| i.part == Part::Main).unwrap();
        items[main_index].chosen = false;
        let without = problems(&items, source, &target);
        let extension = items
            .iter()
            .position(|i| matches!(i.part, Part::Extension(_)))
            .unwrap();
        assert!(
            without[extension]
                .as_ref()
                .unwrap()
                .contains("main program"),
            "{without:?}"
        );
        items[main_index].chosen = true;
        items[main_index].name = "EvCharging".into();
        items[alarms].chosen = false;
        assert!(
            problems(&items, source, &target)
                .iter()
                .all(Option::is_none),
            "{:?}",
            problems(&items, source, &target)
        );
        let applied = apply(source, &items, &target, device).unwrap();
        assert_eq!(applied.main.as_deref(), Some("EvCharging"));
        let program = applied
            .objects
            .iter()
            .find(|o| o.name == "EvCharging")
            .unwrap();
        assert!(program.source.contains("PROGRAM EvCharging"));
        let calls = applied.tasks.entries();
        assert!(
            calls
                .iter()
                .any(|c| c.program == "EvCharging" && c.instance == "EvChargingInstance"),
            "{calls:?}"
        );
        assert!(applied.tasks.tasks().iter().any(|t| t.name == "ChargeTask"));
        let visu = applied.visualizations.last().unwrap();
        let text = toml::to_string(&visu.design).unwrap();
        assert!(
            text.contains("EvChargingInstance.PriceNow") && !text.contains("MainInstance.PriceNow")
        );
        let prices = applied
            .data
            .sources
            .iter()
            .find(|s| s.name == "Prices")
            .unwrap();
        assert!(toml::to_string(prices)
            .unwrap()
            .contains("EvChargingInstance.Prices"));
        assert_eq!(applied.data.program, "EvCharging");
        assert_eq!(applied.extensions.last().unwrap().program, "EvCharging");
        assert!(toml::to_string(&applied.traces)
            .unwrap()
            .contains("EvChargingInstance."));
        assert_eq!(applied.alarms, target.alarms);

        let before = studio.objects.len();
        studio.take_import(applied, device, &source.label);
        assert!(studio.objects.len() > before);
        assert!(studio.objects.iter().any(|o| o.owner == Some(device)
            && o.library
                .as_ref()
                .is_some_and(|l| l.id.contains("energy.prices"))));
        assert!(
            studio.project_message.contains("EvCharging"),
            "{}",
            studio.project_message
        );
        studio.select_device(Some(device));
        let build = studio.configured_build_source().unwrap();
        assert!(build.contains("PROGRAM EvCharging"), "{build}");
        assert!(
            build.contains("EvChargingInstance WITH ChargeTask"),
            "{build}"
        );
        assert!(build.contains("FB_PRICE_OPTIMIZER"));
        // The project is saved and opened again as it is.
        let text = studio.project_text().unwrap();
        let file =
            std::env::temp_dir().join(format!("procerion-import-{}.procerion", std::process::id()));
        std::fs::write(&file, &text).unwrap();
        let opened = studio.prepare_project_with_notes(&file);
        let _ = std::fs::remove_file(&file);
        let ((_, _, _, devices, objects, _, information), _) = opened.unwrap();
        assert!(objects.iter().any(|o| o.name == "EvCharging"));
        assert!(devices[0]
            .runtime
            .task
            .entries()
            .iter()
            .any(|c| c.instance == "EvChargingInstance"));
        assert!(information
            .unwrap()
            .visualizations
            .iter()
            .any(|v| v.name == "Charging"));

        // Again: what came in is there now, the same.
        let target = studio.import_target(device).unwrap();
        let again = plan(source, &target);
        assert!(again.iter().any(|i| i.state == State::Present), "{again:?}");
        assert!(again
            .iter()
            .filter(|i| matches!(i.part, Part::Visualization(_)))
            .all(|i| i.state == State::Renamed));
    }

    /// The brewery with the EV charging imported builds and runs on the Procerion runtime: both
    /// programs run, each in its own task.
    #[test]
    #[ignore = "needs PROCERION_COMPILER, PROCERION_ZIG and target/release/procerion-runtime.exe"]
    fn the_project_with_an_imported_template_runs_on_the_procerion_runtime() {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances[0].id;
        studio.active_device = Some(device);
        let sources = studio
            .template_import_sources(&template("15-ev-charging"))
            .unwrap();
        let target = studio.import_target(device).unwrap();
        let mut items = plan(&sources[0], &target);
        items
            .iter_mut()
            .filter(|i| i.part == Part::Alarms)
            .for_each(|i| i.chosen = false);
        let applied = apply(&sources[0], &items, &target, device).unwrap();
        let main = applied.main.clone().unwrap();
        studio.take_import(applied, device, &sources[0].label);
        studio.select_device(Some(device));
        let built = studio.configured_build_source().unwrap();
        let instance = format!("{main}Instance").to_uppercase();
        let values = crate::sfc::tests::run_native(
            &built,
            20,
            &format!("{instance}.MODE,MAININSTANCE.SIMULATION"),
        );
        assert_eq!(
            values[format!("{instance}.MODE")],
            serde_json::json!(1),
            "{values}"
        );
        assert_eq!(
            values["MAININSTANCE.SIMULATION"],
            serde_json::json!(true),
            "{values}"
        );
    }

    /// The window lists the templates, shows the parts of the chosen one and stays open.
    #[test]
    fn the_window_shows_the_parts_of_the_chosen_template() {
        let mut studio = crate::template_brewing::studio();
        studio.active_device = Some(studio.instances[0].id);
        studio.begin_template_import();
        let dialog = studio.template_import.as_mut().unwrap();
        // The tests run in crates/studio; Studio itself in its resource folder.
        let (templates, errors) = project_templates::discover(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates"),
        );
        assert!(errors.is_empty(), "{errors:?}");
        dialog.templates = templates;
        let index = dialog
            .templates
            .iter()
            .position(|t| t.manifest.id.contains("ev-charging"))
            .unwrap();
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
            studio.template_import_window(ctx)
        });
        let mut dialog = studio.template_import.take().unwrap();
        let device = studio.instances[0].id;
        Studio::choose_import_template(&mut dialog, &studio, device, index);
        assert!(dialog.error.is_empty(), "{}", dialog.error);
        assert!(dialog.items.iter().any(|i| i.part == Part::Main));
        studio.template_import = Some(dialog);
        for _ in 0..2 {
            let _ = procerion_ui::preview::run(&ctx, Default::default(), |ctx| {
                studio.template_import_window(ctx)
            });
        }
        assert!(studio.template_import.is_some());
    }

    /// A template without a project file offers its main program, its sources and the
    /// libraries of the library catalogue.
    #[test]
    fn a_simple_template_offers_its_main_program_and_catalogue_libraries() {
        let mut studio = crate::template_brewing::studio();
        let device = studio.instances[0].id;
        studio.active_device = Some(device);
        let sources = studio
            .template_import_sources(&template("14-energy-metering"))
            .unwrap();
        let target = studio.import_target(device).unwrap();
        let items = plan(&sources[0], &target);
        assert!(items.iter().any(|i| i.part == Part::Main));
        assert_eq!(
            items
                .iter()
                .filter(|i| matches!(i.part, Part::Catalog(_)))
                .count(),
            6
        );
        let applied = apply(&sources[0], &items, &target, device).unwrap();
        let main = applied.main.clone().unwrap();
        assert!(applied
            .tasks
            .calls_of(0)
            .iter()
            .any(|c| c.program == main && c.instance == format!("{main}Instance")));
        studio.take_import(applied, device, &sources[0].label);
        for name in ["FB_SERIAL_PORT", "FB_MBUS_METERS", "FB_VESTEL_EVC04"] {
            assert!(
                studio
                    .objects
                    .iter()
                    .any(|o| o.owner == Some(device) && o.name == name),
                "{name}: {}",
                studio.project_message
            );
        }
    }
}
