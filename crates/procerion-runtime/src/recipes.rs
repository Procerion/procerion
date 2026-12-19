//! Recipes on the PLC (runtime v0.60.0, plugin API v1.32). A program package may carry
//! `recipes.json` ([`plc_runtime_client::recipes::RecipeSetup`]): recipe definitions from
//! Studio's Recipe Manager with the program's INT variables that control them. The controller
//! reads `load` and `save` every tenth of a second
//! ([`crate::control::Controller::keep_recipes`]): a recipe's number in `load` writes its values
//! into the program between two scans, one in `save` reads the program's values into the recipe
//! and keeps them in `saved.json` in the runtime's `recipes` folder.
//!
//! A saved value remembers the package's value it replaced. When a later package gives that
//! value another one, the package wins and the saved value is dropped: the last change wins,
//! whether it was made in the program or in Studio. The file is written only when the program
//! saves (or a package drops saved values), so the flash is spared.
use plc_runtime_client::recipes::{RecipeList, RecipeSetup, FILE};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The saved values in the runtime's `recipes` folder.
pub const SAVED: &str = "saved.json";

/// The setup a program package brought, or none.
pub fn load(dir: &Path) -> Result<Option<RecipeSetup>, String> {
    match std::fs::read_to_string(dir.join(FILE)) {
        Ok(text) => RecipeSetup::parse(&text).map(Some),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

/// One saved value: its type, the value and the package's value it replaced.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedValue {
    #[serde(rename = "type")]
    kind: String,
    value: Value,
    base: Value,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedRecipe {
    saved_ms: u64,
    /// Upper-case path → value.
    values: BTreeMap<String, SavedValue>,
}

/// `saved.json`: definition → recipe → saved values.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedFile {
    format: u32,
    definitions: BTreeMap<String, BTreeMap<String, SavedRecipe>>,
}

impl Default for SavedFile {
    fn default() -> Self {
        Self {
            format: 1,
            definitions: BTreeMap::new(),
        }
    }
}

/// The recipes the running program brought and the values saved on the PLC.
#[derive(Debug, Default)]
pub struct Store {
    /// Where `saved.json` is; none: kept in memory only (tests).
    dir: Option<PathBuf>,
    setup: Option<RecipeSetup>,
    saved: SavedFile,
    /// Why the recipes are not used, or the last save that failed.
    pub message: Option<String>,
}

impl Store {
    /// The store kept in `dir` (made when missing); the saved values are read back.
    pub fn open_dir(dir: PathBuf) -> Self {
        let mut store = Self::default();
        if let Err(error) = std::fs::create_dir_all(&dir) {
            store.message = Some(format!("recipes: {}: {error}", dir.display()));
            return store;
        }
        match std::fs::read_to_string(dir.join(SAVED)) {
            Ok(text) => match serde_json::from_str::<SavedFile>(&text) {
                Ok(saved) if saved.format == 1 => store.saved = saved,
                Ok(saved) => {
                    store.message = Some(format!(
                        "recipes: {SAVED}: format {} is not known",
                        saved.format
                    ))
                }
                Err(error) => store.message = Some(format!("recipes: {SAVED}: {error}")),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => store.message = Some(format!("recipes: {SAVED}: {error}")),
        }
        store.dir = Some(dir);
        store
    }

    pub fn setup(&self) -> Option<&RecipeSetup> {
        self.setup.as_ref()
    }

    /// The program's recipes, or none. Saved values the package has changed since are dropped.
    pub fn set_setup(&mut self, setup: Option<RecipeSetup>) {
        self.setup = setup;
        let Some(setup) = &self.setup else { return };
        let mut changed = false;
        for definition in &setup.definitions {
            let Some(saved) = self.saved.definitions.get_mut(&definition.name) else {
                continue;
            };
            for recipe in &definition.recipes {
                let Some(kept) = saved.get_mut(&recipe.name) else {
                    continue;
                };
                kept.values.retain(|path, value| {
                    let keep = definition
                        .variables
                        .iter()
                        .zip(&recipe.values)
                        .find(|(v, _)| v.path.eq_ignore_ascii_case(path))
                        .is_none_or(|(v, package)| v.kind == value.kind && *package == value.base);
                    changed |= !keep;
                    keep
                });
            }
            saved.retain(|_, recipe| !recipe.values.is_empty());
        }
        self.saved
            .definitions
            .retain(|_, recipes| !recipes.is_empty());
        if changed {
            if let Err(error) = self.write() {
                self.message = Some(error);
            }
        }
    }

    /// The values recipe `recipe` of definition `definition` loads: the saved ones where the
    /// package still has the value they replaced, else the package's (null: not written).
    pub fn values(&self, definition: usize, recipe: usize) -> Vec<Value> {
        let Some(setup) = &self.setup else {
            return Vec::new();
        };
        let Some(def) = setup.definitions.get(definition) else {
            return Vec::new();
        };
        let Some(stored) = def.recipes.get(recipe) else {
            return Vec::new();
        };
        let saved = self
            .saved
            .definitions
            .get(&def.name)
            .and_then(|d| d.get(&stored.name));
        def.variables
            .iter()
            .zip(&stored.values)
            .map(|(variable, package)| {
                saved
                    .and_then(|s| s.values.get(&variable.path.to_ascii_uppercase()))
                    .filter(|s| s.kind == variable.kind && s.base == *package)
                    .map_or_else(|| package.clone(), |s| s.value.clone())
            })
            .collect()
    }

    /// Keeps `values` (one per variable, null: not read) as recipe `recipe` of `definition`.
    pub fn save(
        &mut self,
        definition: usize,
        recipe: usize,
        values: &[Value],
        now_ms: u64,
    ) -> Result<(), String> {
        let setup = self.setup.as_ref().ok_or("recipes: no recipes")?;
        let def = setup
            .definitions
            .get(definition)
            .ok_or("recipes: no such definition")?;
        let stored = def.recipes.get(recipe).ok_or("recipes: no such recipe")?;
        let mut kept = SavedRecipe {
            saved_ms: now_ms,
            values: BTreeMap::new(),
        };
        for ((variable, package), value) in def.variables.iter().zip(&stored.values).zip(values) {
            if !value.is_null() {
                kept.values.insert(
                    variable.path.to_ascii_uppercase(),
                    SavedValue {
                        kind: variable.kind.clone(),
                        value: value.clone(),
                        base: package.clone(),
                    },
                );
            }
        }
        self.saved
            .definitions
            .entry(def.name.clone())
            .or_default()
            .insert(stored.name.clone(), kept);
        match self.write() {
            Ok(()) => {
                self.message = None;
                Ok(())
            }
            Err(error) => {
                self.message = Some(error.clone());
                Err(error)
            }
        }
    }

    /// `runtime.recipes.list`: every recipe with the values it loads now.
    pub fn list(&self) -> RecipeList {
        let Some(setup) = &self.setup else {
            return RecipeList {
                configured: false,
                definitions: Vec::new(),
                message: self.message.clone(),
            };
        };
        let mut definitions = setup.definitions.clone();
        for (d, definition) in definitions.iter_mut().enumerate() {
            let saved = self.saved.definitions.get(&definition.name);
            for (r, recipe) in definition.recipes.iter_mut().enumerate() {
                recipe.values = self.values(d, r);
                recipe.saved_ms = saved.and_then(|s| s.get(&recipe.name)).map(|s| s.saved_ms);
            }
        }
        RecipeList {
            configured: true,
            definitions,
            message: self.message.clone(),
        }
    }

    /// Writes `saved.json` whole (temporary file, then renamed).
    fn write(&self) -> Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let text =
            serde_json::to_string_pretty(&self.saved).map_err(|e| format!("recipes: {e}"))?;
        let temporary = dir.join(format!("{SAVED}.tmp"));
        let fail =
            |error: std::io::Error| format!("recipes: {}: {error}", dir.join(SAVED).display());
        {
            use std::io::Write;
            let mut file = std::fs::File::create(&temporary).map_err(fail)?;
            file.write_all(text.as_bytes()).map_err(fail)?;
            file.sync_all().map_err(fail)?;
        }
        std::fs::rename(&temporary, dir.join(SAVED)).map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn setup(mash: f64) -> RecipeSetup {
        RecipeSetup::parse(&json!({"format": 1, "definitions": [{"name": "Beer",
            "control": {"load": "M.L", "save": "M.S", "loaded": "M.D", "status": "M.T"},
            "variables": [{"path": "M.Mash", "type": "REAL"}, {"path": "M.Hops", "type": "INT"}],
            "recipes": [{"name": "IPA", "values": [mash, null]}, {"name": "Stout", "values": [64.0, 3]}]}]}).to_string()).unwrap()
    }

    /// A saved value is loaded until the package changes the value it replaced, and the file
    /// keeps it across a restart.
    #[test]
    fn the_last_change_wins_between_the_program_and_the_project() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open_dir(folder.path().join("recipes"));
        store.set_setup(Some(setup(66.5)));
        assert_eq!(store.values(0, 0), [json!(66.5), Value::Null]);
        store.save(0, 0, &[json!(67.0), json!(5)], 1000).unwrap();
        assert_eq!(store.values(0, 0), [json!(67.0), json!(5)]);
        assert_eq!(store.values(0, 1), [json!(64.0), json!(3)]);
        // A restart reads the file back; the same package keeps the saved values.
        let mut store = Store::open_dir(folder.path().join("recipes"));
        store.set_setup(Some(setup(66.5)));
        let list = store.list();
        assert!(list.configured);
        assert_eq!(
            list.definitions[0].recipes[0].values,
            [json!(67.0), json!(5)]
        );
        assert_eq!(list.definitions[0].recipes[0].saved_ms, Some(1000));
        assert_eq!(list.definitions[0].recipes[1].saved_ms, None);
        // The project gives the mash another value: it wins, the hops saved stay.
        store.set_setup(Some(setup(68.0)));
        assert_eq!(store.values(0, 0), [json!(68.0), json!(5)]);
        let text = std::fs::read_to_string(folder.path().join("recipes").join(SAVED)).unwrap();
        assert!(!text.contains("67.0") && text.contains("M.HOPS"), "{text}");
        // Without recipes nothing is configured.
        store.set_setup(None);
        assert!(!store.list().configured);
    }
}
