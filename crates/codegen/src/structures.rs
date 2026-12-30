//! The structures of the project, so a diagram can name a member of a declared variable
//! (`Power.ThdU`) where a plain variable can stand (Studio 0.999.379).
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::BTreeMap;
use std::sync::RwLock;

/// Structures inside structures.
const DEPTH: usize = 4;
/// More members than this are left out; a list to choose from is of no use then either.
const MOST: usize = 4000;

/// Type name in upper case → its members in order, with the types in upper case.
pub type Structures = BTreeMap<String, Vec<(String, String)>>;

static AVAILABLE: RwLock<(u64, Structures)> = RwLock::new((0, Structures::new()));

thread_local! {
    static TEST_AVAILABLE: std::cell::RefCell<Option<Structures>> = const { std::cell::RefCell::new(None) };
}

#[doc(hidden)]
pub fn set_for_test(texts: &[&str]) {
    let all = texts.iter().flat_map(|text| parse(text)).collect();
    TEST_AVAILABLE.with(|t| *t.borrow_mut() = Some(all));
}

/// Changes when the structures do.
pub fn version() -> u64 {
    AVAILABLE.read().map(|a| a.0).unwrap_or_default()
}

/// The texts of the project's data types; parsed again only when one has changed.
pub fn update_from(texts: &[&str]) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    texts.hash(&mut hasher);
    let key = hasher.finish().max(1);
    if version() == key {
        return;
    }
    let all = texts.iter().flat_map(|text| parse(text)).collect();
    if let Ok(mut available) = AVAILABLE.write() {
        *available = (key, all);
    }
}

/// The structures a text of TYPE declarations defines. What it cannot read is left out; the
/// compiler checks the types.
pub fn parse(source: &str) -> Vec<(String, Vec<(String, String)>)> {
    let tokens: Vec<&str> = crate::lex::lex(source, crate::lex::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                crate::lex::Kind::Comment | crate::lex::Kind::Whitespace
            )
        })
        .map(|t| &source[t.bytes])
        .collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at + 2 < tokens.len() {
        if tokens[at + 1] != ":" || !tokens[at + 2].eq_ignore_ascii_case("STRUCT") {
            at += 1;
            continue;
        }
        let Some(length) = tokens[at + 3..]
            .iter()
            .position(|t| t.eq_ignore_ascii_case("END_STRUCT"))
        else {
            break;
        };
        let mut members = Vec::new();
        for declaration in tokens[at + 3..at + 3 + length].split(|t| *t == ";") {
            let Some(colon) = declaration.iter().position(|t| *t == ":") else {
                continue;
            };
            let end = declaration
                .windows(2)
                .position(|pair| pair == [":", "="])
                .unwrap_or(declaration.len());
            if end <= colon + 1 {
                continue;
            }
            let kind = declaration[colon + 1..end].join(" ").to_uppercase();
            for name in declaration[..colon].split(|t| *t == ",") {
                if let Some(name) = name.first() {
                    members.push((name.to_string(), kind.clone()));
                }
            }
        }
        found.push((tokens[at].to_uppercase(), members));
        at += 3 + length;
    }
    found
}

/// The declared variables, and the members of those that are structures of the project.
pub fn with_members(variables: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let local = TEST_AVAILABLE.with(|t| t.borrow().clone());
    if let Some(structures) = local {
        return expand(variables, &structures);
    }
    match AVAILABLE.read() {
        Ok(available) => expand(variables, &available.1),
        Err(_) => variables,
    }
}

fn expand(
    mut variables: BTreeMap<String, String>,
    structures: &Structures,
) -> BTreeMap<String, String> {
    if structures.is_empty() {
        return variables;
    }
    let mut open: Vec<(String, String, usize)> = variables
        .iter()
        .map(|(name, kind)| (name.clone(), kind.clone(), 0))
        .collect();
    let mut added = 0;
    while let Some((name, kind, depth)) = open.pop() {
        let Some(members) = structures.get(&kind) else {
            continue;
        };
        for (member, kind) in members {
            if added == MOST {
                return variables;
            }
            added += 1;
            let path = format!("{name}.{member}");
            if depth + 1 < DEPTH {
                open.push((path.clone(), kind.clone(), depth + 1));
            }
            variables.insert(path, kind.clone());
        }
    }
    variables
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_members_of_structures_are_variables_too() {
        set_for_test(&[
            "TYPE\n  ST_In : STRUCT (* a : BOOL; *) Level, Flow : REAL := 1.0; Text : STRING[20]; END_STRUCT;\n  E : (A, B);\nEND_TYPE",
            "TYPE ST_Pump : STRUCT\n Run : BOOL;\n Value : st_in;\nEND_STRUCT\nEND_TYPE",
        ]);
        let all = with_members(
            crate::declarations::variables(
                "VAR_EXTERNAL Pump : ST_Pump; END_VAR VAR Other : BOOL; END_VAR",
            )
            .unwrap(),
        );
        assert_eq!(all["Pump.Run"], "BOOL");
        assert_eq!(all["Pump.Value.Flow"], "REAL");
        assert_eq!(all["Pump.Value.Text"], "STRING [ 20 ]");
        assert_eq!(all["Other"], "BOOL");
        assert_eq!(all.len(), 7);
        // A structure that names itself ends.
        set_for_test(&["TYPE T : STRUCT N : T; END_STRUCT END_TYPE"]);
        assert_eq!(
            with_members([("X".to_owned(), "T".to_owned())].into()).len(),
            5
        );
    }
}
