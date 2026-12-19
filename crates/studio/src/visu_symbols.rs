//! PLC variables that the Visu Designer offers for signal bindings.
//!
//! The symbol table of the latest build is authoritative: the HMI gateway resolves bindings
//! against exactly those paths. Without a build, the declarations of the task-bound programs,
//! their function block instances and the global variables are offered instead.
use plc_runtime_client::ELEMENTARY_TYPES;
use std::collections::BTreeMap;

/// Nested function block instances deeper than this are not offered.
const MAX_DEPTH: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Build,
    Declarations,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub datatype: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub origin: Origin,
    pub device: String,
    entries: Vec<Entry>,
}

impl Catalog {
    fn new(origin: Origin, device: &str, mut entries: Vec<Entry>) -> Self {
        entries.retain(|entry| ELEMENTARY_TYPES.contains(&entry.datatype.as_str()));
        entries.sort_by_key(|entry| entry.path.to_ascii_uppercase());
        entries.dedup_by(|a, b| a.path.eq_ignore_ascii_case(&b.path));
        Self {
            origin,
            device: device.to_owned(),
            entries,
        }
    }

    /// The readable variables of a build, with the paths the runtime and gateway use.
    pub fn from_build(device: &str, variables: &[plc_studio::watch_data::Variable]) -> Self {
        let entries = variables
            .iter()
            .map(|variable| Entry {
                path: variable.path.clone(),
                datatype: variable.kind.to_ascii_uppercase(),
            })
            .collect();
        Self::new(Origin::Build, device, entries)
    }

    /// Globals, variables of task-bound program instances and the interface of their
    /// function block instances.
    pub fn from_declarations(
        device: &str,
        report: &crate::semantic::Report,
        calls: &[crate::task::Call],
        objects: &[crate::objects::Object],
        main: &str,
    ) -> Self {
        let symbols = &report.symbols;
        let mut entries = Vec::new();
        for symbol in symbols.iter().filter(|symbol| {
            symbol.kind == "variable"
                && !symbol.external
                && crate::io_mapping::persistent_variable(symbol, objects, main)
        }) {
            if symbol.scope == "GLOBAL" {
                add(
                    symbols,
                    &mut entries,
                    symbol.name.clone(),
                    &symbol.datatype,
                    0,
                );
                continue;
            }
            let Some(program) = symbols.iter().find(|item| {
                item.kind == "program"
                    && item.name.eq_ignore_ascii_case(&symbol.scope)
                    && item.location.object == symbol.location.object
            }) else {
                continue;
            };
            let reference = program
                .location
                .object
                .and_then(|index| objects.get(index))
                .map_or("@main", |object| object.name.as_str());
            for call in calls
                .iter()
                .filter(|call| call.program.eq_ignore_ascii_case(reference))
            {
                let path = format!("{}.{}", call.instance, symbol.name);
                add(symbols, &mut entries, path, &symbol.datatype, 0);
            }
        }
        Self::new(Origin::Declarations, device, entries)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Bindings match symbol paths without regard to case, as in the gateway.
    pub fn find(&self, path: &str) -> Option<&Entry> {
        let path = path.trim();
        self.entries
            .iter()
            .find(|entry| entry.path.eq_ignore_ascii_case(path))
    }

    /// Entries whose path contains every word of the filter, optionally BOOL only.
    pub fn matches<'a>(
        &'a self,
        filter: &str,
        only_bool: bool,
    ) -> impl Iterator<Item = &'a Entry> + 'a {
        let words: Vec<String> = filter
            .split_whitespace()
            .map(str::to_ascii_uppercase)
            .collect();
        self.entries.iter().filter(move |entry| {
            let path = entry.path.to_ascii_uppercase();
            (!only_bool || entry.datatype == "BOOL")
                && words.iter().all(|word| path.contains(word.as_str()))
        })
    }

    /// The entries as a tree of path segments, for browsing.
    pub fn tree(&self, only_bool: bool) -> Node<'_> {
        let mut root = Node::default();
        for entry in self.matches("", only_bool) {
            let mut node = &mut root;
            let segments: Vec<&str> = entry.path.split('.').collect();
            for segment in &segments[..segments.len() - 1] {
                node = node.children.entry(segment).or_default();
            }
            node.leaves.push(entry);
        }
        root
    }
}

#[derive(Default)]
pub struct Node<'a> {
    pub children: BTreeMap<&'a str, Node<'a>>,
    pub leaves: Vec<&'a Entry>,
}

impl Node<'_> {
    pub fn count(&self) -> usize {
        self.leaves.len() + self.children.values().map(Node::count).sum::<usize>()
    }
}

fn add(
    symbols: &[crate::semantic::Symbol],
    entries: &mut Vec<Entry>,
    path: String,
    datatype: &str,
    depth: usize,
) {
    let datatype = datatype.trim().to_ascii_uppercase();
    if ELEMENTARY_TYPES.contains(&datatype.as_str()) {
        entries.push(Entry { path, datatype });
        return;
    }
    if depth >= MAX_DEPTH {
        return;
    }
    let Some(block) = symbols
        .iter()
        .find(|item| item.kind == "functionBlock" && item.name.eq_ignore_ascii_case(&datatype))
    else {
        return;
    };
    for parameter in block
        .parameters
        .iter()
        .filter(|parameter| matches!(parameter.direction.as_str(), "VAR_INPUT" | "VAR_OUTPUT"))
    {
        let path = format!("{path}.{}", parameter.name);
        add(symbols, entries, path, &parameter.datatype, depth + 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_studio::watch_data::Variable;

    fn variable(path: &str, kind: &str) -> Variable {
        Variable {
            address: None,
            array: 0,
            element: 0,
            path: path.into(),
            kind: kind.into(),
            size: 1,
        }
    }

    #[test]
    fn a_build_catalog_is_sorted_searchable_and_matches_paths_without_case() {
        let catalog = Catalog::from_build(
            "PLC_1",
            &[
                variable("MAININSTANCE.ZONE1.TEMP", "REAL"),
                variable("MAININSTANCE.FAN", "BOOL"),
                variable("MAININSTANCE.NAME", "WSTRING"),
                variable("MAININSTANCE.ZONE1.ALARM", "BOOL"),
            ],
        );
        assert_eq!(catalog.len(), 3, "WSTRING is not readable");
        assert_eq!(
            catalog
                .find(" MainInstance.Zone1.Temp ")
                .map(|e| e.datatype.as_str()),
            Some("REAL")
        );
        let found: Vec<_> = catalog
            .matches("zone1 al", false)
            .map(|e| &e.path)
            .collect();
        assert_eq!(found, ["MAININSTANCE.ZONE1.ALARM"]);
        assert_eq!(catalog.matches("", true).count(), 2);
        let tree = catalog.tree(false);
        let main = &tree.children["MAININSTANCE"];
        assert_eq!(main.leaves.len(), 1);
        assert_eq!(main.children["ZONE1"].leaves.len(), 2);
        assert_eq!(tree.count(), 3);
    }

    #[test]
    fn declarations_offer_globals_task_bound_variables_and_fb_interfaces() {
        let main = "VAR_GLOBAL Mode : INT; END_VAR\n\
                    PROGRAM Main\n\
                    VAR Lamp : BOOL; Fan : Drive; Text : STRING; END_VAR\n\
                    VAR_TEMP Scratch : BOOL; END_VAR\n\
                    END_PROGRAM";
        let at = |line: usize| {
            serde_json::json!({"source": "Main", "object": null, "line": line, "column": 5,
                               "message": "", "code_line": ""})
        };
        let symbol = |name: &str, kind: &str, scope: &str, datatype: &str, line: usize| {
            serde_json::json!({"name": name, "kind": kind, "scope": scope,
                               "datatype": datatype, "location": at(line)})
        };
        let mut drive = symbol("Drive", "functionBlock", "", "", 1);
        drive["parameters"] = serde_json::json!([
            {"name": "Enable", "datatype": "BOOL", "direction": "VAR_INPUT"},
            {"name": "Speed", "datatype": "REAL", "direction": "VAR_OUTPUT"},
            {"name": "State", "datatype": "INT", "direction": "VAR"}
        ]);
        let report: crate::semantic::Report = serde_json::from_value(serde_json::json!({
            "engine": "test", "diagnostics": [], "total": 0,
            "symbols": [
                symbol("Mode", "variable", "GLOBAL", "INT", 1),
                symbol("Main", "program", "", "", 2),
                symbol("Lamp", "variable", "Main", "BOOL", 3),
                symbol("Fan", "variable", "Main", "Drive", 3),
                symbol("Text", "variable", "Main", "WSTRING", 3),
                symbol("Scratch", "variable", "Main", "BOOL", 4),
                drive,
            ]
        }))
        .unwrap();
        let calls = [crate::task::Call {
            program: "@main".into(),
            instance: "MainInstance".into(),
        }];
        let catalog = Catalog::from_declarations("PLC_1", &report, &calls, &[], main);
        assert_eq!(catalog.origin, Origin::Declarations);
        let paths: Vec<_> = catalog
            .matches("", false)
            .map(|e| e.path.as_str())
            .collect();
        assert_eq!(
            paths,
            [
                "MainInstance.Fan.Enable",
                "MainInstance.Fan.Speed",
                "MainInstance.Lamp",
                "Mode"
            ]
        );
    }
}
