//! Recipes on the PLC (plugin API v1.32): the recipe definitions Studio's Recipe Manager marks
//! «on the PLC» come with the program (`recipes.json` in the package). The program loads and
//! saves them itself through four INT variables per definition that Studio declares in it:
//! setting `load` to a recipe's number (1, 2, …) writes the recipe's values into the program
//! between two scans, setting `save` to one reads the program's values into the recipe and keeps
//! them in a file on the PLC. The runtime sets `loaded` and `status` and puts `load`/`save`
//! back to 0, so the program sees when it is done.
//!
//! A value saved on the PLC is kept until the project gives that value another one: the last
//! change wins, whether it was made in the program or in Studio.
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Lists the recipes as the PLC has them now (the package's values with what was saved).
pub const RECIPE_LIST_METHOD: &str = "runtime.recipes.list";

/// The package file with the recipes.
pub const FILE: &str = "recipes.json";
/// At most this many definitions, variables per definition and recipes per definition.
pub const MAX_DEFINITIONS: usize = 64;
pub const MAX_VARIABLES: usize = 1024;
pub const MAX_RECIPES: usize = 256;
/// The longest definition or recipe name.
pub const MAX_NAME: usize = 64;

/// `status` after a load.
pub const STATUS_LOADED: i16 = 1;
/// `status` after a save.
pub const STATUS_SAVED: i16 = 2;
/// `status` when `load`/`save` named no recipe of the definition.
pub const STATUS_NO_RECIPE: i16 = -1;
/// `status` when the values could not be written into the program.
pub const STATUS_WRITE_FAILED: i16 = -2;
/// `status` when the saved values could not be kept on the PLC.
pub const STATUS_SAVE_FAILED: i16 = -3;

/// The program's INT variables that control one definition.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeControl {
    /// Set to a recipe's number by the program to load it; back to 0 when done.
    pub load: String,
    /// Set to a recipe's number by the program to save into it; back to 0 when done.
    pub save: String,
    /// The number of the recipe loaded last.
    pub loaded: String,
    /// 1 loaded, 2 saved, negative: what went wrong (see the `STATUS_*` constants).
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeVariable {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
}

/// A recipe: one value per variable, as `IecValue::to_json` writes it; null: not written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredRecipe {
    pub name: String,
    pub values: Vec<Value>,
    /// When the values were saved on the PLC (ms since 1970); only in `runtime.recipes.list`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_ms: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeDefinition {
    pub name: String,
    pub control: RecipeControl,
    pub variables: Vec<RecipeVariable>,
    pub recipes: Vec<StoredRecipe>,
}

/// `recipes.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecipeSetup {
    /// 1.
    pub format: u32,
    pub definitions: Vec<RecipeDefinition>,
}

fn is_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 512
        && !path.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn is_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= MAX_NAME
        && !name.chars().any(char::is_control)
}

impl RecipeSetup {
    pub fn parse(text: &str) -> Result<Self, String> {
        let setup: Self = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        setup.check()?;
        Ok(setup)
    }

    /// The limits, the names and the values' types.
    pub fn check(&self) -> Result<(), String> {
        if self.format != 1 {
            return Err(format!(
                "{FILE}: format {} is not known (1 is).",
                self.format
            ));
        }
        if self.definitions.len() > MAX_DEFINITIONS {
            return Err(format!(
                "{FILE}: at most {MAX_DEFINITIONS} recipe definitions."
            ));
        }
        let mut names = std::collections::BTreeSet::new();
        for definition in &self.definitions {
            let name = &definition.name;
            if !is_name(name) {
                return Err(format!("{FILE}: {name:?} is not a definition name."));
            }
            if !names.insert(name.to_lowercase()) {
                return Err(format!("{FILE}: the definition {name} is there twice."));
            }
            let control = &definition.control;
            if ![
                &control.load,
                &control.save,
                &control.loaded,
                &control.status,
            ]
            .into_iter()
            .all(|p| is_path(p))
            {
                return Err(format!(
                    "{FILE}: {name}: the control variables are not paths."
                ));
            }
            if definition.variables.len() > MAX_VARIABLES {
                return Err(format!(
                    "{FILE}: {name}: at most {MAX_VARIABLES} variables."
                ));
            }
            if definition.recipes.len() > MAX_RECIPES {
                return Err(format!("{FILE}: {name}: at most {MAX_RECIPES} recipes."));
            }
            let mut paths = std::collections::BTreeSet::new();
            for variable in &definition.variables {
                if !is_path(&variable.path) || crate::width(&variable.kind).is_none() {
                    return Err(format!(
                        "{FILE}: {name}: {:?} of type {} cannot be in a recipe.",
                        variable.path, variable.kind
                    ));
                }
                if !paths.insert(variable.path.to_ascii_uppercase()) {
                    return Err(format!("{FILE}: {name}: {} is there twice.", variable.path));
                }
            }
            let mut recipes = std::collections::BTreeSet::new();
            for recipe in &definition.recipes {
                if !is_name(&recipe.name) || !recipes.insert(recipe.name.to_lowercase()) {
                    return Err(format!(
                        "{FILE}: {name}: {:?} is not a recipe name of its own.",
                        recipe.name
                    ));
                }
                if recipe.values.len() != definition.variables.len() {
                    return Err(format!(
                        "{FILE}: {name}: {}: one value per variable.",
                        recipe.name
                    ));
                }
                for (value, variable) in recipe.values.iter().zip(&definition.variables) {
                    if !value.is_null() {
                        crate::IecValue::from_json(&variable.kind, value).map_err(|e| {
                            format!("{FILE}: {name}: {}: {}: {e}", recipe.name, variable.path)
                        })?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// `runtime.recipes.list` result: the definitions with the values the PLC loads now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecipeList {
    /// The running program brought recipes.
    pub configured: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub definitions: Vec<RecipeDefinition>,
    /// Why the recipes are not used, or the last save that failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setup_checks_its_names_paths_and_values() {
        let good = r#"{"format": 1, "definitions": [{"name": "Beer", "control": {"load": "M.Recipe_Beer_Load", "save": "M.Recipe_Beer_Save", "loaded": "M.Recipe_Beer_Loaded", "status": "M.Recipe_Beer_Status"}, "variables": [{"path": "M.Mash", "type": "REAL"}, {"path": "M.Hops", "type": "INT"}], "recipes": [{"name": "IPA", "values": [66.5, null]}]}]}"#;
        let setup = RecipeSetup::parse(good).unwrap();
        assert_eq!(setup.definitions[0].recipes[0].values[1], Value::Null);
        for (from, to) in [
            ("\"format\": 1", "\"format\": 2"),
            ("66.5, null", "66.5"),
            ("null]", "70000]"),
            ("\"REAL\"", "\"ARRAY\""),
            ("M.Hops", "M.Mash"),
            ("\"IPA\"", "\"\""),
            ("M.Recipe_Beer_Save", "M Save"),
            ("}]}]}", "}], \"extra\": 1}]}"),
        ] {
            let broken = good.replacen(from, to, 1);
            assert!(RecipeSetup::parse(&broken).is_err(), "{broken}");
        }
    }
}
