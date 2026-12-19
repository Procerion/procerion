//! Enum value templates from complete named type declarations.
use crate::{Dialect, Hint, Kind};
struct Definition {
    name: String,
    values: Option<Vec<String>>,
}
fn definitions(source: &str, dialect: Dialect) -> Vec<Definition> {
    if source.len() > 1_000_000 {
        return Vec::new();
    }
    let all = crate::lex(source, dialect);
    let tokens: Vec<_> = all
        .iter()
        .filter(|token| !matches!(token.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let mut result = Vec::new();
    let mut active = false;
    let mut structs = 0usize;
    let mut parens = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let word = text(index);
        if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("TYPE") {
            active = true;
            structs = 0;
            parens = 0;
            continue;
        }
        if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("END_TYPE") {
            active = false;
            continue;
        }
        if !active {
            continue;
        }
        if word.eq_ignore_ascii_case("STRUCT") {
            structs += 1;
        }
        if word.eq_ignore_ascii_case("END_STRUCT") {
            structs = structs.saturating_sub(1);
        }
        if structs == 0
            && parens == 0
            && token.kind == Kind::Identifier
            && tokens
                .get(index + 1)
                .is_some_and(|_| text(index + 1) == ":")
        {
            let values = (index + 2 < tokens.len() && text(index + 2) == "(")
                .then(|| {
                    let close = (index + 3..tokens.len())
                        .find(|position| matches!(text(*position), ")" | "(" | ";"))?;
                    if text(close) != ")"
                        || !tokens.get(close + 1).is_some_and(|_| {
                            text(close + 1) == ";"
                                || text(close + 1).eq_ignore_ascii_case("END_TYPE")
                        })
                    {
                        return None;
                    }
                    let mut values = Vec::new();
                    let mut start = index + 3;
                    for end in index + 3..=close {
                        if end != close && text(end) != "," {
                            continue;
                        }
                        let group = &tokens[start..end];
                        let valid = match group {
                            [name] => name.kind == Kind::Identifier,
                            [name, colon, equal, value] => {
                                name.kind == Kind::Identifier
                                    && &source[colon.bytes.clone()] == ":"
                                    && &source[equal.bytes.clone()] == "="
                                    && value.kind == Kind::Number
                                    && source[value.bytes.clone()]
                                        .chars()
                                        .all(|ch| ch.is_ascii_digit())
                            }
                            [name, colon, equal, sign, value] => {
                                name.kind == Kind::Identifier
                                    && &source[colon.bytes.clone()] == ":"
                                    && &source[equal.bytes.clone()] == "="
                                    && matches!(&source[sign.bytes.clone()], "-" | "+")
                                    && value.kind == Kind::Number
                                    && source[value.bytes.clone()]
                                        .chars()
                                        .all(|ch| ch.is_ascii_digit())
                            }
                            _ => false,
                        };
                        if !valid || values.len() >= 128 {
                            return None;
                        }
                        let name = source[group[0].bytes.clone()].to_owned();
                        if values
                            .iter()
                            .any(|existing: &String| existing.eq_ignore_ascii_case(&name))
                        {
                            return None;
                        }
                        values.push(name);
                        start = end + 1;
                    }
                    Some(values)
                })
                .flatten();
            result.push(Definition {
                name: word.to_owned(),
                values,
            });
        }
        if word == "(" {
            parens += 1;
        }
        if word == ")" {
            parens = parens.saturating_sub(1);
        }
    }
    result
}
pub(super) fn is_enum(source: &str, datatype: &str) -> bool {
    let matching: Vec<_> = definitions(source, Dialect::Portable)
        .into_iter()
        .filter(|definition| definition.name.eq_ignore_ascii_case(datatype))
        .collect();
    matches!(matching.as_slice(), [definition] if definition.values.is_some())
}
pub(super) fn hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    context: &str,
    datatype: &str,
    prefix: &str,
) -> Vec<Hint> {
    let local = definitions(source, dialect);
    let project = definitions(context, dialect);
    let merged: Vec<_> = local
        .iter()
        .chain(project.iter().filter(|definition| {
            !local
                .iter()
                .any(|own| own.name.eq_ignore_ascii_case(&definition.name))
        }))
        .collect();
    let aliases = crate::TypeAliases::new(source, context, dialect);
    let Some(datatype) = aliases.resolved_name(datatype) else {
        return Vec::new();
    };
    let selected: Vec<_> = merged
        .iter()
        .filter(|definition| definition.name.eq_ignore_ascii_case(datatype.trim()))
        .collect();
    let [definition] = selected.as_slice() else {
        return Vec::new();
    };
    let Some(values) = &definition.values else {
        return Vec::new();
    };
    let locals = crate::local_variable_info(source, cursor, dialect);
    values
        .iter()
        .filter(|name| {
            name.to_ascii_uppercase()
                .starts_with(&prefix.to_ascii_uppercase())
                && !locals
                    .iter()
                    .any(|local| local.name.eq_ignore_ascii_case(name))
                && merged
                    .iter()
                    .filter_map(|definition| definition.values.as_ref())
                    .flat_map(|values| values.iter())
                    .filter(|value| value.eq_ignore_ascii_case(name))
                    .count()
                    == 1
        })
        .map(|name| Hint {
            label: name.clone(),
            insert: name.clone(),
            detail: format!("{} · enum value · source type declaration", definition.name),
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enum_alias_chains_offer_the_underlying_members_without_duplicate_candidates() {
        let types="TYPE OperatingMode:(Stopped,Manual,Automatic); SelectedMode:OperatingMode; ModeChain:SelectedMode; END_TYPE";
        let result = hints("", 0, Dialect::Portable, types, "ModeChain", "A");
        assert_eq!(result.len(), 1);
        assert_eq!(result[0].insert, "Automatic");
        for types in [
            "TYPE A:B; B:A; END_TYPE",
            "TYPE Mode:(Automatic); Alias:Mode; Alias:Mode; END_TYPE",
        ] {
            assert!(hints("", 0, Dialect::Portable, types, "Alias", "").is_empty());
        }
    }
    #[test]
    fn enum_hints_preserve_names_and_support_explicit_integer_members() {
        let types = "TYPE OperatingMode:(Stopped:=0, Manual:=10, Automatic:=20); END_TYPE";
        let source = "PROGRAM Main VAR Mode:OperatingMode; END_VAR";
        let result = hints(
            source,
            source.chars().count(),
            Dialect::Portable,
            types,
            "OperatingMode",
            "A",
        );
        assert_eq!(result[0].insert, "Automatic");
        assert!(result[0].detail.contains("OperatingMode"));
    }
    #[test]
    fn duplicate_values_ambiguous_types_and_local_shadowing_are_not_suggested() {
        let source = "PROGRAM Main VAR Automatic:BOOL; END_VAR";
        assert!(hints(
            source,
            source.chars().count(),
            Dialect::Portable,
            "TYPE Mode:(Automatic); END_TYPE",
            "Mode",
            ""
        )
        .is_empty());
        for types in [
            "TYPE Mode:(A,B); Other:(A,C); END_TYPE",
            "TYPE Mode:(A,A); END_TYPE",
            "TYPE Mode:(A); Mode:(B); END_TYPE",
            "TYPE Mode:(A:=Unknown); END_TYPE",
        ] {
            assert!(
                hints("", 0, Dialect::Portable, types, "Mode", "A").is_empty(),
                "{types}"
            );
        }
    }
}
