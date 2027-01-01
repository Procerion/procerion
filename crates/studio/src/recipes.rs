//! Recipe Manager (Studio 0.999.194): recipe definitions kept with the PLC in the project, as
//! CODESYS's Recipe Manager. A definition has variables (rows) and recipes (columns of values);
//! a recipe is written to the PLC once (not forced, in parts of at most 64 values, each taken
//! between two scans, every value in the audit log), and the PLC's values can be read into a
//! recipe. CSV goes both ways for spreadsheets.
use crate::icons::Icon;
use crate::runtime::RecipeOutcome;
use crate::{Studio, Tab};
use eframe::egui;
use serde::{Deserialize, Serialize};

/// At most this many definitions per PLC, variables per definition and recipes per definition.
pub const MAX_DEFINITIONS: usize = 64;
pub const MAX_VARIABLES: usize = 1024;
pub const MAX_RECIPES: usize = 256;

/// A recipe definition. Plain values come before the tables (TOML).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    pub name: String,
    /// Kept on the PLC (Studio 0.999.241): the program loads and saves the recipes itself
    /// through the control variables Studio declares in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_plc: bool,
    /// The program the control variables go in; empty: the first the task calls.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub program: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<Variable>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipes: Vec<Recipe>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variable {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// A recipe: one value (as IEC text) per variable; an empty value is not written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub name: String,
    #[serde(default)]
    pub values: Vec<String>,
}

impl Definition {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            on_plc: false,
            program: String::new(),
            variables: Vec::new(),
            recipes: vec![Recipe {
                name: crate::i18n::tr("Recipe 1").into(),
                values: Vec::new(),
            }],
        }
    }

    /// Every recipe has one value per variable.
    pub fn normalize(&mut self) {
        let count = self.variables.len();
        for recipe in &mut self.recipes {
            recipe.values.resize(count, String::new());
        }
    }

    /// Adds a variable (once, whatever the case); whether it was added.
    pub fn add_variable(&mut self, path: &str, kind: &str) -> bool {
        if self.variables.len() >= MAX_VARIABLES
            || self
                .variables
                .iter()
                .any(|v| v.path.eq_ignore_ascii_case(path))
        {
            return false;
        }
        self.variables.push(Variable {
            path: path.into(),
            kind: kind.into(),
            comment: String::new(),
        });
        self.normalize();
        true
    }

    pub fn remove_variable(&mut self, index: usize) {
        if index < self.variables.len() {
            self.variables.remove(index);
            for recipe in &mut self.recipes {
                if index < recipe.values.len() {
                    recipe.values.remove(index);
                }
            }
        }
    }

    /// The values recipe `index` writes: (path, text), the empty ones left out.
    pub fn values(&self, index: usize) -> Vec<(String, String)> {
        let Some(recipe) = self.recipes.get(index) else {
            return Vec::new();
        };
        self.variables
            .iter()
            .zip(&recipe.values)
            .filter(|(_, value)| !value.trim().is_empty())
            .map(|(variable, value)| (variable.path.clone(), value.trim().to_owned()))
            .collect()
    }

    /// The first problem with a value of recipe `index`: (variable, message).
    pub fn problem(&self, index: usize) -> Option<(usize, String)> {
        let recipe = self.recipes.get(index)?;
        self.variables
            .iter()
            .zip(&recipe.values)
            .enumerate()
            .find_map(|(row, (variable, value))| {
                let value = value.trim();
                if value.is_empty() {
                    return None;
                }
                plc_studio::iec_text::parse(&variable.kind, value)
                    .err()
                    .map(|error| (row, format!("{}: {error}", variable.path)))
            })
    }

    /// Puts values read from the PLC (path → text) into recipe `index`.
    pub fn take_values(
        &mut self,
        index: usize,
        values: &std::collections::BTreeMap<String, String>,
    ) -> usize {
        let mut taken = 0;
        let paths: Vec<String> = self.variables.iter().map(|v| v.path.clone()).collect();
        if let Some(recipe) = self.recipes.get_mut(index) {
            recipe.values.resize(paths.len(), String::new());
            for (row, path) in paths.iter().enumerate() {
                if let Some(value) = values
                    .iter()
                    .find(|(p, _)| p.eq_ignore_ascii_case(path))
                    .map(|(_, v)| v)
                {
                    recipe.values[row] = value.clone();
                    taken += 1;
                }
            }
        }
        taken
    }

    /// The definition as CSV (semicolon, the decimal point as the PLC writes it): a heading
    /// `Variable;Type;Comment;<recipe>…`, then a row per variable.
    pub fn csv(&self) -> String {
        let field = |text: &str| {
            if text.contains([';', '"', '\n', '\r']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.to_owned()
            }
        };
        let mut lines = vec![["Variable", "Type", "Comment"]
            .into_iter()
            .map(str::to_owned)
            .chain(self.recipes.iter().map(|r| field(&r.name)))
            .collect::<Vec<_>>()
            .join(";")];
        for (row, variable) in self.variables.iter().enumerate() {
            let mut cells = vec![
                field(&variable.path),
                field(&variable.kind),
                field(&variable.comment),
            ];
            cells.extend(
                self.recipes
                    .iter()
                    .map(|r| field(r.values.get(row).map_or("", String::as_str))),
            );
            lines.push(cells.join(";"));
        }
        lines.join("\r\n") + "\r\n"
    }

    /// Reads CSV written by [`Self::csv`] (or a spreadsheet saving it), keeping the name.
    pub fn from_csv(name: &str, text: &str) -> Result<Self, String> {
        let rows = parse_csv(text.trim_start_matches('\u{feff}'));
        let mut rows = rows
            .into_iter()
            .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()));
        let heading = rows
            .next()
            .ok_or_else(|| crate::i18n::tr("The file is empty.").to_owned())?;
        if heading.len() < 3
            || !heading[0].trim().eq_ignore_ascii_case("Variable")
            || !heading[1].trim().eq_ignore_ascii_case("Type")
        {
            return Err(crate::i18n::tr(
                "The first row must start with Variable;Type;Comment, as Export CSV writes it.",
            )
            .into());
        }
        let mut definition = Definition {
            name: name.into(),
            on_plc: false,
            program: String::new(),
            variables: Vec::new(),
            recipes: heading[3..]
                .iter()
                .map(|n| Recipe {
                    name: n.trim().to_owned(),
                    values: Vec::new(),
                })
                .collect(),
        };
        if definition.recipes.len() > MAX_RECIPES {
            return Err(crate::i18n::format(
                "At most {} recipes.",
                &[&MAX_RECIPES.to_string()],
            ));
        }
        for row in rows {
            let path = row.first().map_or("", |s| s.trim());
            if path.is_empty() {
                continue;
            }
            if !definition.add_variable(path, row.get(1).map_or("", |s| s.trim())) {
                return Err(crate::i18n::format(
                    "{} is in the file twice, or there are too many variables.",
                    &[path],
                ));
            }
            let at = definition.variables.len() - 1;
            definition.variables[at].comment = row.get(2).map_or("", |s| s.trim()).to_owned();
            for (column, recipe) in definition.recipes.iter_mut().enumerate() {
                recipe.values[at] = row.get(3 + column).map_or("", |s| s.trim()).to_owned();
            }
        }
        Ok(definition)
    }
}

/// Rows of semicolon- (or comma-, by the heading) separated fields with quotes.
pub(crate) fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or("");
    let separator = if first.contains(';') { ';' } else { ',' };
    parse_csv_with(text, separator)
}

/// The rows of a CSV text with `separator` between fields.
pub(crate) fn parse_csv_with(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let (mut row, mut field, mut quoted) = (Vec::new(), String::new(), false);
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            c if c == separator && !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            c => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Whether `name` can be a definition's (or a recipe's) name among `taken` (`except`: its own).
pub fn check_name<'a>(
    name: &str,
    taken: impl IntoIterator<Item = &'a str>,
    except: Option<usize>,
) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::tr("Enter a name."));
    }
    if name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(crate::i18n::tr(
            "A name has at most 64 characters and no control characters.",
        ));
    }
    if taken
        .into_iter()
        .enumerate()
        .any(|(i, other)| Some(i) != except && other.trim().eq_ignore_ascii_case(name))
    {
        return Err(crate::i18n::tr("That name is taken."));
    }
    Ok(())
}

/// The identifier part of generated control variables (in procerion-codegen, MIT).
pub use procerion_codegen::injected::identifier;

impl Definition {
    /// The program's INT variables that control the recipes on the PLC: load, save, loaded and
    /// status.
    pub fn control_names(&self) -> [String; 4] {
        procerion_codegen::injected::recipe_controls(&self.name)
    }

    /// The program the recipes on the PLC are declared in: the chosen one, else the first the
    /// task calls.
    pub fn program_among<'a>(&'a self, calls: &'a [crate::task::Call]) -> Option<&'a str> {
        crate::task::program_among(&self.program, calls)
    }
}

/// What stops the recipes on the PLC from being built: names that give no identifier or the
/// same one, variables a recipe cannot hold, values that do not fit their type.
pub fn plc_problems(definitions: &[Definition]) -> Vec<String> {
    let format = crate::i18n::format;
    let mut problems = Vec::new();
    let mut seen = std::collections::BTreeMap::new();
    for definition in definitions.iter().filter(|d| d.on_plc) {
        let id = identifier(&definition.name);
        if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
            problems.push(format("The recipe definition «{}» needs a name that starts with a letter to be on the PLC.", &[&definition.name]));
            continue;
        }
        if let Some(other) = seen.insert(id.to_ascii_uppercase(), definition.name.clone()) {
            problems.push(format("The recipe definitions «{}» and «{}» give the same variable names on the PLC.", &[&other, &definition.name]));
        }
        for variable in &definition.variables {
            if plc_runtime_client::width(&variable.kind).is_none() {
                problems.push(format("{}: {} ({}) cannot be in a recipe on the PLC.", &[&definition.name, &variable.path, &variable.kind]));
            }
        }
        for index in 0..definition.recipes.len() {
            if let Some((_, problem)) = definition.problem(index) {
                problems.push(format("{}: {}: {}", &[&definition.name, &definition.recipes[index].name, &problem]));
            }
        }
    }
    problems
}

/// The declarations of the control variables for the definitions on the PLC in the program the tasks
/// call `call`, as one line (`VAR … END_VAR`), or none.
pub fn declarations(definitions: &[Definition], calls: &[crate::task::Call], call: &str) -> Option<String> {
    let names: Vec<(String, &str)> = definitions
        .iter()
        .filter(|d| d.on_plc && d.program_among(calls).is_some_and(|p| p.eq_ignore_ascii_case(call)))
        .flat_map(|d| d.control_names())
        .map(|name| (name, "INT"))
        .collect();
    procerion_codegen::injected::var_line(&names)
}

/// `source` with the control variables of the recipes on the PLC that PROGRAM `program`, which the
/// tasks call `call`, declares, right after its declarations on that same line (line numbers stay); unchanged when
/// it declares none.
pub fn inject(definitions: &[Definition], calls: &[crate::task::Call], source: &str, call: &str, program: &str) -> Result<String, String> {
    let Some(text) = declarations(definitions, calls, call) else {
        return Ok(source.to_owned());
    };
    if let Some(problem) = plc_problems(definitions).into_iter().next() {
        return Err(problem);
    }
    procerion_codegen::injected::after_declarations(source, program, &text)
        .ok_or_else(|| crate::i18n::format("The program {} for the recipes was not found.", &[program]))
}

/// The programs the definitions on the PLC want, each once.
pub fn plc_programs(definitions: &[Definition], calls: &[crate::task::Call]) -> Vec<String> {
    let mut programs: Vec<String> = Vec::new();
    for definition in definitions.iter().filter(|d| d.on_plc) {
        if let Some(program) = definition.program_among(calls) {
            if !programs.iter().any(|p| p.eq_ignore_ascii_case(program)) {
                programs.push(program.to_owned());
            }
        }
    }
    programs
}

/// `recipes.json` for the package: the definitions on the PLC with their control variables
/// under the instance `instance` gives for their program; none without any.
pub fn plc_setup(
    definitions: &[Definition],
    instance: impl Fn(&Definition) -> Option<String>,
) -> Result<Option<String>, String> {
    use plc_runtime_client::recipes::{RecipeControl, RecipeDefinition, RecipeSetup, RecipeVariable, StoredRecipe};
    if let Some(problem) = plc_problems(definitions).into_iter().next() {
        return Err(problem);
    }
    let mut out = Vec::new();
    for definition in definitions.iter().filter(|d| d.on_plc) {
        let instance = instance(definition).ok_or_else(|| {
            crate::i18n::format("The recipes «{}» are declared in a program no task calls.", &[&definition.name])
        })?;
        let [load, save, loaded, status] = definition.control_names().map(|name| format!("{instance}.{name}"));
        let mut definition = definition.clone();
        definition.normalize();
        out.push(RecipeDefinition {
            name: definition.name.trim().to_owned(),
            control: RecipeControl { load, save, loaded, status },
            variables: definition
                .variables
                .iter()
                .map(|v| RecipeVariable { path: v.path.trim().to_owned(), kind: v.kind.clone() })
                .collect(),
            recipes: definition
                .recipes
                .iter()
                .map(|recipe| StoredRecipe {
                    name: recipe.name.trim().to_owned(),
                    values: recipe
                        .values
                        .iter()
                        .zip(&definition.variables)
                        .map(|(value, variable)| match value.trim() {
                            "" => serde_json::Value::Null,
                            text => plc_studio::iec_text::parse(&variable.kind, text)
                                .map_or(serde_json::Value::Null, |v| v.to_json()),
                        })
                        .collect(),
                    saved_ms: None,
                })
                .collect(),
        });
    }
    if out.is_empty() {
        return Ok(None);
    }
    let setup = RecipeSetup { format: 1, definitions: out };
    setup.check()?;
    serde_json::to_string_pretty(&setup).map(Some).map_err(|e| e.to_string())
}

impl Definition {
    /// Takes the values the PLC loads now (`runtime.recipes.list`) into the recipes of the same
    /// name, for the variables of the same path; the number of values that changed.
    pub fn take_plc(&mut self, from: &plc_runtime_client::recipes::RecipeDefinition) -> usize {
        self.normalize();
        let mut changed = 0;
        for stored in &from.recipes {
            let Some(recipe) = self.recipes.iter_mut().find(|r| r.name.trim() == stored.name) else { continue };
            for (variable, value) in from.variables.iter().zip(&stored.values) {
                let Some(row) = self.variables.iter().position(|v| v.path.trim().eq_ignore_ascii_case(&variable.path) && v.kind == variable.kind) else { continue };
                let text = if value.is_null() {
                    String::new()
                } else {
                    match plc_runtime_client::IecValue::from_json(&variable.kind, value) {
                        Ok(value) => value.display(),
                        Err(_) => continue,
                    }
                };
                if recipe.values[row].trim() != text {
                    recipe.values[row] = text;
                    changed += 1;
                }
            }
        }
        changed
    }
}

/// Recipes an HMI parameter list offers at most (the choices of one input).
pub const MAX_HMI_RECIPES: usize = plc_studio::visu_design::MAX_INPUT_OPTIONS;

impl Definition {
    /// The rows an HMI parameter list shows for these recipes on the PLC (Studio 0.999.242):
    /// a heading, «Load recipe» and «Save into recipe» with the recipes as choices (the number
    /// written to `_Load`/`_Save`), and the recipe loaded last and the status with names for
    /// their values. All marked `plc`, so Studio keeps them in step.
    pub fn hmi_rows(&self, instance: &str) -> Vec<plc_studio::visu_design::DataRow> {
        use plc_studio::visu_design::{DataRow, Input, InputOption, ParameterKind};
        let tr = crate::i18n::tr;
        let [load, save, loaded, status] = self.control_names().map(|name| format!("{instance}.{name}"));
        let recipes: Vec<InputOption> = self
            .recipes
            .iter()
            .take(MAX_HMI_RECIPES)
            .enumerate()
            .map(|(index, recipe)| InputOption {
                label: recipe.name.trim().chars().take(64).collect(),
                value: (index + 1).to_string(),
            })
            .collect();
        let choices = |options: Vec<InputOption>| Input { options, ..Default::default() };
        let row = |label: &str, binding: String, kind: ParameterKind, input: Option<Input>| DataRow {
            label: label.chars().take(64).collect(),
            binding,
            kind,
            plc: true,
            input,
            ..Default::default()
        };
        let mut rows = vec![row(self.name.trim(), String::new(), ParameterKind::Heading, None)];
        if !recipes.is_empty() {
            rows.push(row(tr("Load recipe"), load, ParameterKind::Number, Some(choices(recipes.clone()))));
            rows.push(row(tr("Save into recipe"), save, ParameterKind::Number, Some(choices(recipes.clone()))));
            let mut shown = recipes;
            shown.push(InputOption { label: "—".into(), value: "0".into() });
            rows.push(row(tr("Recipe loaded"), loaded, ParameterKind::Value, Some(choices(shown))));
        }
        let states = [
            ("0", "—"),
            ("1", tr("Loaded")),
            ("2", tr("Saved")),
            ("-1", tr("No such recipe")),
            ("-2", tr("Not written")),
            ("-3", tr("Not saved")),
        ]
        .map(|(value, label)| InputOption { label: label.into(), value: value.into() });
        rows.push(row(tr("Recipe status"), status, ParameterKind::Value, Some(choices(states.to_vec()))));
        rows
    }
}

/// `rows` of a parameter list with its recipe rows replaced by `plc` (first, before the
/// list's own rows); whether anything changed.
pub fn place_hmi_rows(rows: &mut Vec<plc_studio::visu_design::DataRow>, plc: &[plc_studio::visu_design::DataRow]) -> bool {
    let mut wanted: Vec<_> = plc.to_vec();
    wanted.extend(rows.iter().filter(|row| !row.plc).cloned());
    if *rows == wanted {
        return false;
    }
    *rows = wanted;
    true
}

impl Studio {
    /// The rows for the recipe definition `name` on the PLC: the selected PLC's, else the
    /// first PLC's that has one by that name; none when there is none.
    fn hmi_recipe_rows(&self, name: &str) -> Vec<plc_studio::visu_design::DataRow> {
        let name = name.trim();
        let found = self
            .instances
            .iter()
            .filter_map(|device| {
                device
                    .runtime
                    .recipes
                    .iter()
                    .find(|d| d.on_plc && d.name.trim().eq_ignore_ascii_case(name))
                    .map(|d| (device, d))
            })
            .min_by_key(|(device, _)| Some(device.id) != self.active_device);
        let Some((device, definition)) = found else {
            return Vec::new();
        };
        let calls = device.runtime.task.entries();
        let instance = if calls.is_empty() {
            Some(device.runtime.task.instance.clone())
        } else {
            definition
                .program_among(&calls)
                .and_then(|program| calls.iter().find(|c| c.program.eq_ignore_ascii_case(program)))
                .map(|c| c.instance.clone())
        };
        instance.map(|instance| definition.hmi_rows(&instance)).unwrap_or_default()
    }

    /// The recipe definitions on the PLC an HMI parameter list can show, by name.
    pub(super) fn hmi_recipe_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for definition in self.instances.iter().flat_map(|d| &d.runtime.recipes).filter(|d| d.on_plc) {
            if !names.iter().any(|n| n.eq_ignore_ascii_case(definition.name.trim())) {
                names.push(definition.name.trim().to_owned());
            }
        }
        names
    }

    /// Keeps the recipe rows of every parameter list in step with the Recipe Manager (Studio
    /// 0.999.242); called each frame.
    pub(super) fn sync_hmi_recipe_rows(&mut self) {
        let wanted: Vec<String> = self
            .visualization_list()
            .iter()
            .flat_map(|v| &v.design.widgets)
            .filter(|w| w.preset.kind == plc_studio::visu_design::Kind::Parameters)
            .filter(|w| !w.preset.plc_recipes.trim().is_empty() || w.preset.rows.iter().any(|r| r.plc))
            .map(|w| w.preset.plc_recipes.trim().to_owned())
            .collect();
        if wanted.is_empty() {
            return;
        }
        let rows: Vec<(String, Vec<plc_studio::visu_design::DataRow>)> = wanted
            .iter()
            .map(|name| (name.clone(), if name.is_empty() { Vec::new() } else { self.hmi_recipe_rows(name) }))
            .collect();
        let Some(info) = self.project_info.as_mut() else { return };
        for visualization in &mut info.visualizations {
            for widget in &mut visualization.design.widgets {
                if widget.preset.kind != plc_studio::visu_design::Kind::Parameters {
                    continue;
                }
                let name = widget.preset.plc_recipes.trim();
                if name.is_empty() && !widget.preset.rows.iter().any(|r| r.plc) {
                    continue;
                }
                if let Some((_, plc)) = rows.iter().find(|(n, _)| n == name) {
                    place_hmi_rows(&mut widget.preset.rows, plc);
                }
            }
        }
    }
}

/// A free name «base», «base 2», … among `taken`.
pub fn free_name(base: &str, taken: &[&str]) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|name| check_name(name, taken.iter().copied(), None).is_ok())
        .unwrap_or_else(|| base.to_owned())
}

/// The editor's own state and the open dialogs.
#[derive(Default)]
pub struct View {
    filter: String,
    picker: bool,
    rename: Option<(u64, usize, String)>,
    remove: Option<(u64, usize)>,
    /// A recipe to write once confirmed: (definition, recipe).
    confirm: Option<(usize, usize)>,
    /// The recipe the next read goes into (none: a new one).
    reading_into: Option<(u64, usize, Option<usize>)>,
    /// The definition the PLC's recipes go into: (device, definition).
    fetching: Option<(u64, usize)>,
    message: String,
}

impl Studio {
    fn recipe_device(&self, owner: Option<u64>) -> Result<usize, &'static str> {
        let tr = crate::i18n::tr;
        let index = owner
            .and_then(|id| self.instances.iter().position(|d| d.id == id))
            .ok_or(tr("Recipes belong to a PLC: add a device first."))?;
        if !self.instances[index].entry.package.programmable() {
            return Err(tr(
                "This device runs no program of its own, so it has no recipes.",
            ));
        }
        Ok(index)
    }

    /// The menu's «Recipe Manager …»: a new definition, opened.
    pub(super) fn begin_new_recipes(&mut self, owner: Option<u64>) {
        let index = match self.recipe_device(owner) {
            Ok(index) => index,
            Err(error) => {
                self.project_message = error.into();
                return;
            }
        };
        let recipes = &mut self.instances[index].runtime.recipes;
        if recipes.len() >= MAX_DEFINITIONS {
            self.project_message = crate::i18n::format(
                "At most {} recipe definitions.",
                &[&MAX_DEFINITIONS.to_string()],
            );
            return;
        }
        let taken: Vec<&str> = recipes.iter().map(|d| d.name.as_str()).collect();
        let name = free_name(crate::i18n::tr("Recipes"), &taken);
        recipes.push(Definition::new(&name));
        let at = recipes.len() - 1;
        self.select_device(owner);
        self.open(Tab::Recipes(at));
    }

    /// The «Recipes» node under a PLC with definitions.
    pub(super) fn recipe_tree(&mut self, ui: &mut egui::Ui, index: usize) {
        let tr = crate::i18n::tr;
        let device = self.instances[index].id;
        let count = self.instances[index].runtime.recipes.len();
        if count == 0 {
            return;
        }
        let title = format!("{} ({count})", tr("Recipes"));
        crate::tree_view::branch(ui, ("recipes", device), true, true, crate::tree_view::Row::new(Icon::Recipe, &title), |ui| {
            for at in 0..count {
                let (name, variables, recipes) = {
                    let definition = &self.instances[index].runtime.recipes[at];
                    (
                        definition.name.clone(),
                        definition.variables.len(),
                        definition.recipes.len(),
                    )
                };
                let selected =
                    self.active == Tab::Recipes(at) && self.active_device == Some(device);
                let response = crate::icon_tree_row(ui, Icon::Recipe, &name, selected)
                    .on_hover_text(crate::i18n::format(
                        "{} variables · {} recipes",
                        &[&variables.to_string(), &recipes.to_string()],
                    ));
                if response.clicked() {
                    self.select_device(Some(device));
                    self.open(Tab::Recipes(at));
                }
                procerion_ui::menu::context(&response, |ui| {
                    if ui.button(tr("Gi nytt navn …")).clicked() {
                        self.recipe_view.rename = Some((device, at, name.clone()));
                        procerion_ui::menu::close(ui);
                    }
                    if ui
                        .add_enabled(count < MAX_DEFINITIONS, egui::Button::new(tr("Dupliser")))
                        .clicked()
                    {
                        let list = &mut self.instances[index].runtime.recipes;
                        let mut copy = list[at].clone();
                        let taken: Vec<&str> = list.iter().map(|d| d.name.as_str()).collect();
                        copy.name = free_name(&format!("{name} {}", tr("kopi")), &taken);
                        list.push(copy);
                        procerion_ui::menu::close(ui);
                    }
                    ui.separator();
                    if ui.button(tr("Slett …")).clicked() {
                        self.recipe_view.remove = Some((device, at));
                        procerion_ui::menu::close(ui);
                    }
                });
            }
        });
    }

    /// Rename and delete, for the tree.
    pub(super) fn recipe_dialogs(&mut self, ctx: &egui::Context) {
        let tr = crate::i18n::tr;
        if let Some((device, at, mut name)) = self.recipe_view.rename.take() {
            let Some(index) = self.instances.iter().position(|d| d.id == device) else {
                return;
            };
            let check = check_name(
                &name,
                self.instances[index]
                    .runtime
                    .recipes
                    .iter()
                    .map(|d| d.name.as_str()),
                Some(at),
            );
            let (mut keep, mut done) = (true, false);
            egui::Window::new(tr("Gi nytt navn")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    let field = ui.add(crate::theme::field(&mut name));
                    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if let Err(error) = check {
                        ui.colored_label(crate::theme::warning(), error);
                    }
                    crate::page::dialog_buttons(ui, |ui| {
                        if (crate::page::primary(ui, check.is_ok(), tr("OK"))
                            .clicked()
                            || enter)
                            && check.is_ok()
                        {
                            if let Some(definition) =
                                self.instances[index].runtime.recipes.get_mut(at)
                            {
                                definition.name = name.trim().to_owned();
                            }
                            done = true;
                        }
                        if ui.button(tr("Avbryt")).clicked() {
                            done = true;
                        }
                    });
                });
            if keep && !done {
                self.recipe_view.rename = Some((device, at, name));
            }
        }
        if let Some((device, at)) = self.recipe_view.remove {
            let Some(index) = self.instances.iter().position(|d| d.id == device) else {
                self.recipe_view.remove = None;
                return;
            };
            let name = self.instances[index]
                .runtime
                .recipes
                .get(at)
                .map(|d| d.name.clone())
                .unwrap_or_default();
            let (mut keep, mut done) = (true, false);
            egui::Window::new(tr("Delete the recipes")).pivot(egui::Align2::CENTER_CENTER).default_pos(ctx.content_rect().center())
                .collapsible(false)
                .resizable(false)
                .open(&mut keep)
                .show(ctx, |ui| {
                    ui.label(crate::i18n::format(
                        "Delete {} with all its recipes? Export CSV first to keep them.",
                        &[&name],
                    ));
                    crate::page::dialog_buttons(ui, |ui| {
                        if crate::page::danger(ui, true, tr("Slett")).clicked() {
                            let list = &mut self.instances[index].runtime.recipes;
                            if at < list.len() {
                                list.remove(at);
                            }
                            // Tabs of this device's later definitions move up one.
                            if self.active_device == Some(device) {
                                self.close(Tab::Recipes(at));
                                let moved: Vec<Tab> = self
                                    .tabs
                                    .iter()
                                    .copied()
                                    .filter(|t| matches!(t, Tab::Recipes(i) if *i > at))
                                    .collect();
                                for tab in moved {
                                    if let Tab::Recipes(i) = tab {
                                        self.close(tab);
                                        self.open(Tab::Recipes(i - 1));
                                    }
                                }
                            }
                            done = true;
                        }
                        if ui.button(tr("Avbryt")).clicked() {
                            done = true;
                        }
                    });
                });
            if !keep || done {
                self.recipe_view.remove = None;
            }
        }
    }

    /// The editor of definition `at` of the selected PLC.
    pub(super) fn recipes_ui(&mut self, ui: &mut egui::Ui, at: usize) {
        let tr = crate::i18n::tr;
        let Some(index) = self
            .instances
            .iter()
            .position(|d| Some(d.id) == self.active_device)
        else {
            ui.label(tr("Velg en enhet i prosjekttreet."));
            return;
        };
        let device = self.instances[index].id;
        let mut view = std::mem::take(&mut self.recipe_view);
        let runtime = &mut self.instances[index].runtime;
        // What came back from the PLC.
        match runtime.take_recipe_result() {
            Some(RecipeOutcome::Written(result)) => view.message = result.unwrap_or_else(|e| e),
            Some(RecipeOutcome::Read(Ok(values))) => {
                if let Some((_, definition, into)) = view
                    .reading_into
                    .take()
                    .filter(|(owner, _, _)| *owner == device)
                {
                    if let Some(definition) = runtime.recipes.get_mut(definition) {
                        let target = match into {
                            Some(recipe) => recipe,
                            None => {
                                let taken: Vec<String> =
                                    definition.recipes.iter().map(|r| r.name.clone()).collect();
                                let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
                                definition.recipes.push(Recipe {
                                    name: free_name(tr("From the PLC"), &taken),
                                    values: Vec::new(),
                                });
                                definition.recipes.len() - 1
                            }
                        };
                        let count = definition.take_values(target, &values);
                        view.message = crate::i18n::format(
                            "Read {} values into {}.",
                            &[&count.to_string(), &definition.recipes[target].name],
                        );
                    }
                }
            }
            Some(RecipeOutcome::Read(Err(error))) => {
                view.reading_into = None;
                view.message = error;
            }
            None => {}
        }
        // The recipes as the PLC has them (runtime v0.60.0).
        match runtime.take_recipe_list() {
            Some(Ok(list)) => {
                if let Some((_, definition)) = view.fetching.take().filter(|(owner, _)| *owner == device) {
                    let found = runtime.recipes.get(definition).and_then(|d| list.definitions.iter().find(|p| p.name == d.name.trim()));
                    view.message = match (found, runtime.recipes.get_mut(definition)) {
                        (Some(from), Some(definition)) => {
                            let count = definition.take_plc(from);
                            let saved = from.recipes.iter().filter(|r| r.saved_ms.is_some()).count();
                            crate::i18n::format("Fetched from the PLC: {} values changed ({} recipes saved by the program).", &[&count.to_string(), &saved.to_string()])
                        }
                        _ if !list.configured => list.message.clone().unwrap_or_else(|| tr("The program on the PLC has no recipes; build and upload it.").into()),
                        _ => tr("The program on the PLC does not have these recipes; build and upload it.").into(),
                    };
                }
            }
            Some(Err(error)) => {
                view.fetching = None;
                view.message = error;
            }
            None => {}
        }
        let programs: Vec<String> = {
            let mut programs: Vec<String> = Vec::new();
            for call in runtime.task.entries() {
                if !programs.iter().any(|p| p.eq_ignore_ascii_case(&call.program)) {
                    programs.push(call.program);
                }
            }
            programs
        };
        let can_fetch = runtime.recipes_supported() == Some(true) && runtime.recipe_ready();
        let mut fetch = false;
        let Some(mut definition) = runtime.recipes.get(at).cloned() else {
            ui.label(tr("The recipe definition is gone."));
            self.recipe_view = view;
            return;
        };
        definition.normalize();
        let ready = runtime.recipe_ready();
        let connected = runtime.connected();
        let variables: Vec<(String, String)> = runtime
            .built_variables()
            .map(|(_, v)| v.iter().map(|v| (v.path.clone(), v.kind.clone())).collect())
            .unwrap_or_default();
        let device_name = self.instances[index].name.clone();
        let mut write = None;
        let mut read = None;

        crate::page::header(
            ui,
            crate::icons::Icon::Recipe,
            &definition.name,
            &device_name,
            tr("Rows are variables, columns are recipes. «Write» sets the PLC's variables to a recipe's values once (not forced); an empty value is left as it is. «Read» takes the PLC's values into a recipe. Every write is in the audit log."),
            |_| (),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Add variables…")).clicked() {
                view.picker = !view.picker;
            }
            if ui
                .add_enabled(
                    definition.recipes.len() < MAX_RECIPES,
                    egui::Button::new(tr("Add recipe")),
                )
                .clicked()
            {
                let taken: Vec<String> =
                    definition.recipes.iter().map(|r| r.name.clone()).collect();
                let taken: Vec<&str> = taken.iter().map(String::as_str).collect();
                let name = free_name(tr("Recipe"), &taken);
                definition.recipes.push(Recipe {
                    name,
                    values: vec![String::new(); definition.variables.len()],
                });
            }
            if ui
                .add_enabled(
                    ready
                        && !definition.variables.is_empty()
                        && definition.recipes.len() < MAX_RECIPES,
                    egui::Button::new(tr("Read from the PLC as a new recipe")),
                )
                .on_disabled_hover_text(tr(
                    "Connect to the PLC, with the program built and uploaded.",
                ))
                .clicked()
            {
                read = Some(None);
            }
            ui.separator();
            if ui.button(tr("Export CSV…")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv"])
                    .set_file_name(format!("{}.csv", definition.name))
                    .save_file()
                {
                    view.message = match std::fs::write(&path, definition.csv())
                        .map_err(|e| e.to_string())
                    {
                        Ok(()) => crate::i18n::format("Saved {}", &[&path.display().to_string()]),
                        Err(error) => error,
                    };
                }
            }
            if ui
                .button(tr("Import CSV…"))
                .on_hover_text(tr("Replaces the variables and recipes with the file's"))
                .clicked()
            {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CSV", &["csv", "txt"])
                    .pick_file()
                {
                    match std::fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|text| Definition::from_csv(&definition.name, &text))
                    {
                        Ok(imported) => {
                            view.message = crate::i18n::format(
                                "Imported {} variables and {} recipes.",
                                &[
                                    &imported.variables.len().to_string(),
                                    &imported.recipes.len().to_string(),
                                ],
                            );
                            definition = imported;
                        }
                        Err(error) => view.message = error,
                    }
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut definition.on_plc, tr("On the PLC"))
                .on_hover_text(tr("The recipes go with the program to the PLC. The program loads one by setting Load to its number (1, 2, …) and saves its values into one with Save; the values it saves stay on the PLC until the project changes them."));
            if definition.on_plc {
                ui.label(tr("in the program"));
                let first = programs.first().cloned().unwrap_or_default();
                let shown = if definition.program.trim().is_empty() {
                    crate::i18n::format("{} (the first task call)", &[&first])
                } else {
                    definition.program.clone()
                };
                egui::ComboBox::from_id_salt(("recipe-program", at)).selected_text(shown).show_ui(ui, |ui| {
                    ui.selectable_value(&mut definition.program, String::new(), crate::i18n::format("{} (the first task call)", &[&first]));
                    for program in &programs {
                        ui.selectable_value(&mut definition.program, program.clone(), program);
                    }
                });
                if ui
                    .add_enabled(can_fetch && !definition.variables.is_empty(), egui::Button::new(tr("Fetch from the PLC")))
                    .on_hover_text(tr("Takes the values the PLC loads now, those the program saved too, into the recipes of the same name"))
                    .on_disabled_hover_text(tr("Connect to a Procerion runtime v0.60.0 or newer with the program uploaded."))
                    .clicked()
                {
                    fetch = true;
                }
            }
        });
        if definition.on_plc {
            let [load, save, loaded, status] = definition.control_names();
            ui.weak(crate::i18n::format(
                "Declared in the program at the build: {} and {} (INT, set by the program to a recipe's number), {} (the recipe loaded last) and {} (1 loaded, 2 saved, −1 no such recipe, −2 not written, −3 not saved).",
                &[&load, &save, &loaded, &status],
            ));
            for problem in plc_problems(std::slice::from_ref(&definition)).into_iter().take(3) {
                ui.colored_label(crate::theme::error(), problem);
            }
        }
        if !view.message.is_empty() {
            ui.label(&view.message);
        }
        if view.picker {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Filter"));
                    ui.add(
                        crate::theme::field(&mut view.filter)
                            .desired_width(232.)
                            .hint_text(crate::theme::hint(tr("Path or type"))),
                    );
                    if ui.button("×").on_hover_text(tr("Lukk")).clicked() {
                        view.picker = false;
                    }
                });
                if variables.is_empty() {
                    ui.weak(tr("Build the program to choose from its variables."));
                }
                let filter = view.filter.trim().to_ascii_uppercase();
                let shown: Vec<&(String, String)> = variables
                    .iter()
                    .filter(|(p, k)| {
                        filter.is_empty()
                            || p.to_ascii_uppercase().contains(&filter)
                            || k.to_ascii_uppercase().contains(&filter)
                    })
                    .filter(|(p, _)| {
                        !definition
                            .variables
                            .iter()
                            .any(|v| v.path.eq_ignore_ascii_case(p))
                    })
                    .collect();
                let height = ui.text_style_height(&egui::TextStyle::Body) + 6.;
                egui::ScrollArea::vertical()
                    .id_salt("recipe-picker")
                    .max_height(200.)
                    .show_rows(ui, height, shown.len(), |ui, range| {
                        for (path, kind) in &shown[range] {
                            if ui
                                .selectable_label(false, format!("{path}  ·  {kind}"))
                                .on_hover_text(tr("Add to the recipes"))
                                .clicked()
                            {
                                definition.add_variable(path, kind);
                            }
                        }
                    });
            });
        }
        ui.separator();
        let mut remove_variable = None;
        let mut remove_recipe = None;
        // The variable stays while the recipes scroll; a very long path is cut with an ellipsis.
        let monospace = egui::TextStyle::Monospace.resolve(ui.style());
        let path_width = definition
            .variables
            .iter()
            .map(|v| ui.painter().layout_no_wrap(v.path.clone(), monospace.clone(), egui::Color32::PLACEHOLDER).size().x)
            .fold(80_f32, f32::max)
            .min((ui.available_width() * 0.4).max(120.))
            .ceil();
        let height = ui.available_height();
        crate::wide_table::scroll(ui, ("recipe-table", at), height, |ui| {
            let mut paths = crate::wide_table::Pinned::new(path_width);
            egui::Grid::new(("recipe-grid", at)).striped(true).min_col_width(60.).show(ui, |ui| {
                paths.cell(ui);
                crate::theme::column(ui, tr("Type"));
                // The heading sets the width egui gives the fields below it.
                ui.scope(|ui| {
                    ui.set_min_width(132.);
                    crate::theme::column(ui, tr("Comment"));
                });
                for (column, recipe) in definition.recipes.iter_mut().enumerate() {
                    ui.vertical(|ui| {
                        ui.add(crate::theme::field(&mut recipe.name).desired_width(122.).id_salt(("recipe-name", at, column)));
                        ui.horizontal(|ui| {
                            if ui.add_enabled(ready, egui::Button::new(tr("Skriv")).small()).on_hover_text(tr("Writes this recipe to the PLC")).on_disabled_hover_text(tr("Connect to the PLC, with the program built and uploaded.")).clicked() {
                                write = Some(column);
                            }
                            if ui.add_enabled(ready, egui::Button::new(tr("Les")).small()).on_hover_text(tr("Takes the PLC's values into this recipe")).clicked() {
                                read = Some(Some(column));
                            }
                            if ui.small_button("×").on_hover_text(tr("Delete the recipe")).clicked() {
                                remove_recipe = Some(column);
                            }
                        });
                    });
                }
                ui.label("");
                ui.end_row();
                for row in 0..definition.variables.len() {
                    paths.cell(ui);
                    let variable = &mut definition.variables[row];
                    ui.weak(&variable.kind);
                    ui.add(crate::theme::field(&mut variable.comment).desired_width(132.).id_salt(("recipe-comment", at, row)));
                    let kind = variable.kind.clone();
                    for (column, recipe) in definition.recipes.iter_mut().enumerate() {
                        let value = &mut recipe.values[row];
                        let error = (!value.trim().is_empty()).then(|| plc_studio::iec_text::parse(&kind, value.trim()).err()).flatten();
                        let mut edit = crate::theme::field(value).desired_width(122.).id_salt(("recipe-value", at, row, column));
                        if error.is_some() {
                            edit = edit.text_color(crate::theme::error());
                        }
                        let response = ui.add(edit);
                        if let Some(error) = error {
                            response.on_hover_text(error);
                        }
                    }
                    if ui.small_button("×").on_hover_text(tr("Remove the variable")).clicked() {
                        remove_variable = Some(row);
                    }
                    ui.end_row();
                }
            });
            paths.show(ui, |ui, row| {
                let Some(variable) = row.checked_sub(1).and_then(|at| definition.variables.get(at)) else {
                    crate::theme::column(ui, tr("Variable"));
                    return;
                };
                let built = variables.iter().find(|(p, _)| p.eq_ignore_ascii_case(&variable.path)).map(|(_, k)| k);
                let problem = match built {
                    Some(kind) if *kind != variable.kind => Some(crate::i18n::format("The build has it as {}; the recipe as {}.", &[kind, &variable.kind])),
                    None if !variables.is_empty() => Some(tr("Not in the last build").to_owned()),
                    _ => None,
                };
                let mut text = egui::RichText::new(&variable.path).monospace();
                if problem.is_some() {
                    text = text.color(crate::theme::warning());
                }
                let response = ui.add(egui::Label::new(text).truncate());
                if let Some(problem) = problem {
                    response.on_hover_text(problem);
                }
            });
            if definition.variables.is_empty() {
                ui.weak(tr("Add the variables a recipe sets with «Add variables …»."));
            }
        });
        if let Some(row) = remove_variable {
            definition.remove_variable(row);
        }
        if let Some(column) = remove_recipe {
            definition.recipes.remove(column);
        }
        if let Some(column) = write {
            match definition.problem(column) {
                Some((_, problem)) => view.message = problem,
                None if definition.values(column).is_empty() => {
                    view.message = tr("The recipe has no values to write.").into()
                }
                None => view.confirm = Some((at, column)),
            }
        }
        let runtime = &mut self.instances[index].runtime;
        if fetch {
            match runtime.recipe_list_request() {
                Ok(()) => {
                    view.fetching = Some((device, at));
                    view.message = tr("Fetching…").into();
                }
                Err(error) => view.message = error,
            }
        }
        if let Some(into) = read {
            let paths: Vec<String> = definition
                .variables
                .iter()
                .map(|v| v.path.clone())
                .collect();
            match runtime.recipe_read(&paths) {
                Ok(()) => {
                    view.reading_into = Some((device, at, into));
                    view.message = tr("Reading…").into();
                }
                Err(error) => view.message = error,
            }
        }
        // Writing waits for a yes.
        if let Some((_, column)) = view.confirm.filter(|(d, _)| *d == at) {
            let values = definition.values(column);
            let name = definition
                .recipes
                .get(column)
                .map(|r| r.name.clone())
                .unwrap_or_default();
            let mut decided = false;
            egui::Window::new(tr("Write the recipe to the PLC")).pivot(egui::Align2::CENTER_CENTER).default_pos(ui.ctx().content_rect().center()).collapsible(false).resizable(false).show(ui.ctx(), |ui| {
                ui.label(crate::i18n::format("Write {} values of {} to {}? The program may change them again in the next scan.", &[&values.len().to_string(), &name, &device_name]));
                egui::ScrollArea::vertical().max_height(200.).show(ui, |ui| {
                    for (path, value) in &values {
                        ui.monospace(format!("{path} := {value}"));
                    }
                });
                crate::page::dialog_buttons(ui, |ui| {
                    if crate::page::primary(ui, connected, tr("Skriv")).clicked() {
                        view.message = match runtime.recipe_write(&name, &values) {
                            Ok(count) => crate::i18n::format("Writing {} values…", &[&count.to_string()]),
                            Err(error) => error,
                        };
                        decided = true;
                    }
                    if ui.button(tr("Avbryt")).clicked() {
                        decided = true;
                    }
                });
            });
            if decided {
                view.confirm = None;
            }
        }
        if runtime.recipes.get(at) != Some(&definition) {
            runtime.recipes[at] = definition;
        }
        self.recipe_view = view;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Definition {
        let mut definition = Definition::new("Products");
        assert!(definition.add_variable("MAIN.SPEED", "REAL"));
        assert!(definition.add_variable("MAIN.RUN", "BOOL"));
        assert!(!definition.add_variable("main.speed", "REAL"));
        definition.recipes[0].name = "Slow; careful".into();
        definition.recipes[0].values = vec!["12.5".into(), "TRUE".into()];
        definition.recipes.push(Recipe {
            name: "Fast".into(),
            values: vec!["40".into(), String::new()],
        });
        definition.variables[0].comment = "m/min".into();
        definition
    }

    #[test]
    fn a_recipe_writes_its_values_and_checks_them_by_type() {
        let mut definition = sample();
        assert_eq!(
            definition.values(0),
            [
                ("MAIN.SPEED".to_owned(), "12.5".to_owned()),
                ("MAIN.RUN".to_owned(), "TRUE".to_owned())
            ]
        );
        // An empty value is not written.
        assert_eq!(
            definition.values(1),
            [("MAIN.SPEED".to_owned(), "40".to_owned())]
        );
        assert_eq!(definition.problem(0), None);
        definition.recipes[1].values[1] = "maybe".into();
        assert_eq!(definition.problem(1).map(|(row, _)| row), Some(1));
        // Removing a variable takes its value out of every recipe.
        definition.remove_variable(0);
        assert_eq!(definition.recipes[0].values, ["TRUE"]);
        assert_eq!(definition.recipes[1].values, ["maybe"]);
        // Values read from the PLC go into a recipe by path.
        let mut definition = sample();
        let read = [
            ("main.speed".to_owned(), "33.25".to_owned()),
            ("MAIN.RUN".to_owned(), "FALSE".to_owned()),
        ]
        .into();
        assert_eq!(definition.take_values(1, &read), 2);
        assert_eq!(definition.recipes[1].values, ["33.25", "FALSE"]);
    }

    #[test]
    fn csv_goes_both_ways_with_quotes_and_comments() {
        let definition = sample();
        let text = definition.csv();
        assert!(
            text.starts_with("Variable;Type;Comment;\"Slow; careful\";Fast\r\n"),
            "{text}"
        );
        let back = Definition::from_csv("Products", &text).unwrap();
        assert_eq!(back, definition);
        // A spreadsheet's comma file with a byte order mark.
        let comma = "\u{feff}Variable,Type,Comment,A\nMAIN.SPEED,REAL,,1.5\n";
        let read = Definition::from_csv("X", comma).unwrap();
        assert_eq!(
            read.values(0),
            [("MAIN.SPEED".to_owned(), "1.5".to_owned())]
        );
        assert!(Definition::from_csv("X", "Name;Value\n").is_err());
        assert!(
            Definition::from_csv("X", "Variable;Type;Comment;A\nA;INT;;1\na;INT;;2\n").is_err()
        );
    }

    #[test]
    fn the_menu_adds_a_definition_to_the_plc_and_the_project_file_keeps_it() {
        let mut studio = Studio::new();
        studio.begin_new_recipes(None);
        assert!(!studio.project_message.is_empty());
        studio.runtimes = plc_catalog::RuntimeCatalog::discover(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages"),
        );
        let entry = studio
            .runtimes
            .models()
            .into_iter()
            .find(|m| m.model.id == "procerion-runtime")
            .unwrap();
        studio
            .add_instance(crate::add_device::DeviceSelection {
                name: "PFC200".into(),
                entry,
            })
            .unwrap();
        let id = studio.instances[0].id;
        studio.begin_new_recipes(Some(id));
        assert!(studio.active == Tab::Recipes(0));
        studio.instances[0].runtime.recipes[0] = sample();
        // The editor draws without a connection or a build.
        let ctx = egui::Context::default();
        let _ = procerion_ui::preview::run(&ctx, egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| studio.recipes_ui(ui, 0));
        });
        assert_eq!(studio.instances[0].runtime.recipes[0], sample());
        let text = studio.project_text().unwrap();
        assert!(text.contains("[[devices.recipes]]"), "{text}");
        let path = std::env::temp_dir().join(format!(
            "procerion-recipes-{}.procerion",
            std::process::id()
        ));
        std::fs::write(&path, &text).unwrap();
        let runtimes = std::mem::take(&mut studio.runtimes);
        let mut opened = Studio::new();
        opened.runtimes = runtimes;
        assert!(opened.load_project(&path), "{}", opened.project_message);
        let _ = std::fs::remove_file(&path);
        assert_eq!(opened.instances[0].runtime.recipes, [sample()]);
    }

    #[test]
    fn the_project_keeps_definitions_as_toml_and_names_are_checked() {
        #[derive(Serialize, Deserialize)]
        struct Holder {
            recipes: Vec<Definition>,
        }
        let holder = Holder {
            recipes: vec![sample()],
        };
        let text = toml::to_string(&holder).unwrap();
        assert_eq!(
            toml::from_str::<Holder>(&text).unwrap().recipes,
            holder.recipes
        );
        assert!(check_name("", ["A"], None).is_err());
        assert!(check_name("a", ["A"], None).is_err());
        assert!(check_name("a", ["A"], Some(0)).is_ok());
        assert_eq!(free_name("Recipes", &["Recipes", "Recipes 2"]), "Recipes 3");
    }

    /// Recipes on the PLC (Studio 0.999.241): the control variables go into the chosen program
    /// on its declarations' line, `recipes.json` carries the values as the runtime writes them,
    /// and what the PLC sends back fills the recipes of the same name.
    /// The task calls the entry program `@main`, and the setup may say `Main`.
    #[test]
    fn the_entry_program_declares_the_recipes_by_either_of_its_names() {
        let source = "PROGRAM Main\nVAR\n    Level : REAL;\nEND_VAR\nEND_PROGRAM";
        let call = |program: &str, instance: &str| crate::task::Call { program: program.into(), instance: instance.into() };
        let calls = [call("@main", "Board"), call("Fill", "Filler")];
        for chosen in ["", "@main", "Main", "main"] {
            let definition = Definition { on_plc: true, program: chosen.into(), ..Definition::new("Own") };
            let all = std::slice::from_ref(&definition);
            assert_eq!(plc_programs(all, &calls), ["@main"], "{chosen}");
            assert!(inject(all, &calls, source, "@main", "Main").unwrap().contains("Recipe_Own_Load"));
            assert_eq!(inject(all, &calls, source, "Fill", "Fill").unwrap(), source);
        }
    }

    #[test]
    fn recipes_on_the_plc_are_declared_in_the_program_and_go_with_the_package() {
        assert_eq!(identifier(" Øl-oppskrifter 2 "), "Ol_oppskrifter_2");
        assert_eq!(identifier("Products"), "Products");
        let mut definition = sample();
        definition.on_plc = true;
        let calls = vec![
            crate::task::Call { program: "Main".into(), instance: "MainInstance".into() },
            crate::task::Call { program: "Fill".into(), instance: "FillInstance".into() },
        ];
        let source = "PROGRAM Main\nVAR\n    Speed : REAL;\nEND_VAR\nSpeed := 1.0;\nEND_PROGRAM\n";
        let built = inject(std::slice::from_ref(&definition), &calls, source, "Main", "Main").unwrap();
        assert_eq!(built.lines().count(), source.lines().count());
        assert!(built.contains("END_VAR VAR Recipe_Products_Load : INT; Recipe_Products_Save : INT; Recipe_Products_Loaded : INT; Recipe_Products_Status : INT; END_VAR\nSpeed"), "{built}");
        // Another program declares nothing; a chosen one is used.
        assert_eq!(inject(std::slice::from_ref(&definition), &calls, source, "Fill", "Fill").unwrap(), source);
        definition.program = "Fill".into();
        assert_eq!(plc_programs(std::slice::from_ref(&definition), &calls), ["Fill"]);
        definition.program.clear();
        let text = plc_setup(std::slice::from_ref(&definition), |_| Some("MainInstance".into())).unwrap().unwrap();
        let setup = plc_runtime_client::recipes::RecipeSetup::parse(&text).unwrap();
        let stored = &setup.definitions[0];
        assert_eq!(stored.control.status, "MainInstance.Recipe_Products_Status");
        assert_eq!(stored.recipes[0].values, [serde_json::json!(12.5), serde_json::json!(true)]);
        assert_eq!(stored.recipes[1].values, [serde_json::json!(40.0), serde_json::Value::Null]);
        // A definition off the PLC is left out; a bad value stops the build.
        let mut off = sample();
        off.on_plc = false;
        assert_eq!(plc_setup(&[off], |_| Some("M".into())).unwrap(), None);
        let mut broken = definition.clone();
        broken.recipes[1].values[1] = "maybe".into();
        assert!(plc_setup(&[broken], |_| Some("M".into())).is_err());
        let mut twin = definition.clone();
        twin.name = "Products!".into();
        assert_eq!(plc_problems(&[definition.clone(), twin]).len(), 1);
        // The program saved the fast recipe: Studio takes its values.
        let mut from = stored.clone();
        from.recipes[1].values = vec![serde_json::json!(42.5), serde_json::json!(false)];
        from.recipes[1].saved_ms = Some(1);
        assert_eq!(definition.take_plc(&from), 2);
        assert_eq!(definition.recipes[1].values, ["42.5", "FALSE"]);
        assert_eq!(definition.take_plc(&from), 0);
        // The project file keeps the choice.
        #[derive(Serialize, Deserialize)]
        struct Holder {
            recipes: Vec<Definition>,
        }
        definition.program = "Fill".into();
        let text = toml::to_string(&Holder { recipes: vec![definition.clone()] }).unwrap();
        assert_eq!(toml::from_str::<Holder>(&text).unwrap().recipes, [definition]);
    }

    /// The build carries `recipes.json` for the Procerion runtime only, and stops against one
    /// that does not keep recipes.
    #[test]
    fn the_build_takes_recipes_on_the_plc_for_a_runtime_that_keeps_them() {
        let mut definition = sample();
        definition.on_plc = true;
        let mut panel = crate::runtime::RuntimePanel::default();
        panel.recipes = vec![definition];
        assert!(panel.recipes_file_for_test().is_err(), "not for another runtime");
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages");
        let catalog = plc_catalog::RuntimeCatalog::discover(&root);
        panel.select(catalog.packages.iter().find(|p| p.id == "org.procerion.runtime").unwrap().clone());
        let (name, text) = panel.recipes_file_for_test().unwrap().unwrap();
        assert_eq!(name, plc_runtime_client::recipes::FILE);
        let instance = panel.task.instance.clone();
        assert!(text.contains(&format!("{instance}.Recipe_Products_Load")), "{text}");
        let snapshot = |recipes: bool| -> plc_runtime_client::Snapshot {
            serde_json::from_value(serde_json::json!({
                "version": "procerion-runtime 0.59.0", "state": "RUNNING", "test_server": false,
                "capabilities": {"status": true, "start_stop": true, "deploy": true, "debug": false, "recipes": recipes},
            }))
            .unwrap()
        };
        panel.snapshot = Some(snapshot(false));
        assert!(panel.recipes_file_for_test().unwrap_err().contains("0.59.0"));
        panel.snapshot = Some(snapshot(true));
        assert!(panel.recipes_file_for_test().unwrap().is_some());
        panel.recipes[0].on_plc = false;
        panel.snapshot = Some(snapshot(false));
        assert_eq!(panel.recipes_file_for_test().unwrap(), None);
    }

    /// An HMI parameter list with recipes on the PLC (Studio 0.999.242): the operator picks a
    /// recipe by name to load or save, which writes its number; the recipe loaded and the
    /// status are shown by name; the rows come first and follow the definition.
    #[test]
    fn a_parameter_list_loads_and_saves_recipes_on_the_plc_by_name() {
        use plc_studio::visu_design::{Design, Kind, ParameterKind, Preset, Widget};
        let mut definition = sample();
        definition.on_plc = true;
        let rows = definition.hmi_rows("MainInstance");
        let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
        assert_eq!(kinds, [ParameterKind::Heading, ParameterKind::Number, ParameterKind::Number, ParameterKind::Value, ParameterKind::Value]);
        assert!(rows.iter().all(|r| r.plc));
        assert_eq!(rows[1].binding, "MainInstance.Recipe_Products_Load");
        let load = rows[1].input.as_ref().unwrap();
        assert_eq!(load.check("2").unwrap(), "2");
        assert!(load.check("3").is_err(), "only the recipes' numbers");
        assert_eq!(rows[3].input.as_ref().unwrap().option_label("2"), Some("Fast"));
        assert_eq!(rows[4].input.as_ref().unwrap().option_label("-1"), Some(crate::i18n::tr("No such recipe")));
        // In a design: valid, Load and Save are inputs the gateway takes, the rest is read.
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::Parameters), 0, design.canvas);
        list.preset.plc_recipes = "Products".into();
        list.preset.rows = vec![plc_studio::visu_design::DataRow { label: "Mine".into(), binding: "MainInstance.X".into(), ..Default::default() }];
        assert!(place_hmi_rows(&mut list.preset.rows, &rows));
        assert!(!place_hmi_rows(&mut list.preset.rows, &rows));
        assert_eq!(list.preset.rows.len(), 6);
        assert_eq!(list.preset.rows[5].label, "Mine");
        design.widgets.push(list);
        design.validate().unwrap();
        let inputs: Vec<&str> = design.inputs().map(|(path, _)| path).collect();
        assert_eq!(inputs, ["MainInstance.Recipe_Products_Load", "MainInstance.Recipe_Products_Save"]);
        // Without the definition the recipe rows go, the list's own stay.
        assert!(place_hmi_rows(&mut design.widgets[0].preset.rows, &[]));
        assert_eq!(design.widgets[0].preset.rows.len(), 1);
        // Only a parameter list takes recipes.
        design.widgets[0].preset.kind = Kind::Table;
        assert!(design.validate().is_err());
    }
}
