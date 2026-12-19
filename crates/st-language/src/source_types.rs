//! Source-local type names for advisory completion, without semantic resolution.
use crate::{Kind, Token};
pub(super) struct SourceType<'a> {
    pub name: &'a str,
    pub kind: &'static str,
    pub bytes: std::ops::Range<usize>,
}
pub(super) fn names<'a>(source: &'a str, tokens: &[Token]) -> Vec<SourceType<'a>> {
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |i: usize| &source[significant[i].bytes.clone()];
    let mut result = Vec::new();
    let mut in_type = false;
    let mut expect_name = false;
    let mut structs = 0usize;
    let mut brackets = 0usize;
    for (i, token) in significant.iter().enumerate() {
        let word = text(i);
        if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("TYPE") {
            in_type = true;
            expect_name = true;
            continue;
        }
        if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("END_TYPE") {
            in_type = false;
            expect_name = false;
            structs = 0;
            brackets = 0;
            continue;
        }
        if i > 0
            && token.kind == Kind::Identifier
            && text(i - 1).eq_ignore_ascii_case("FUNCTION_BLOCK")
        {
            result.push(SourceType {
                name: word,
                kind: "FUNCTION_BLOCK",
                bytes: token.bytes.clone(),
            });
        }
        if !in_type {
            continue;
        }
        if token.kind == Kind::Keyword {
            if word.eq_ignore_ascii_case("STRUCT") {
                structs += 1;
            } else if word.eq_ignore_ascii_case("END_STRUCT") {
                structs = structs.saturating_sub(1);
                if structs == 0 && brackets == 0 {
                    expect_name = true;
                }
            }
        }
        match word {
            "(" | "[" => brackets += 1,
            ")" | "]" => brackets = brackets.saturating_sub(1),
            ";" if structs == 0 && brackets == 0 => expect_name = true,
            _ => {}
        }
        if expect_name
            && token.kind == Kind::Identifier
            && significant
                .get(i + 1)
                .is_some_and(|t| &source[t.bytes.clone()] == ":")
        {
            result.push(SourceType {
                name: word,
                kind: "TYPE",
                bytes: token.bytes.clone(),
            });
            expect_name = false;
        }
    }
    let mut counts = std::collections::BTreeMap::new();
    for item in &result {
        *counts.entry(item.name.to_uppercase()).or_insert(0) += 1;
    }
    result.retain(|item| counts[&item.name.to_uppercase()] == 1);
    result
}
// Some(None) means a type position with no unambiguous source declaration.
pub(super) fn definition(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<Option<std::ops::Range<usize>>> {
    if cursor_chars > source.chars().count() {
        return None;
    }
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let token = tokens
        .iter()
        .find(|t| t.kind == Kind::Identifier && t.bytes.contains(&cursor))
        .or_else(|| {
            tokens
                .iter()
                .find(|t| t.kind == Kind::Identifier && t.bytes.end == cursor)
        })?;
    let previous = tokens.iter().rev().find(|t| {
        t.bytes.end <= token.bytes.start && !matches!(t.kind, Kind::Comment | Kind::Whitespace)
    })?;
    let before = &source[previous.bytes.clone()];
    if before != ":" && !(previous.kind == Kind::Keyword && before.eq_ignore_ascii_case("OF")) {
        return None;
    }
    let name = &source[token.bytes.clone()];
    Some(
        names(source, &tokens)
            .into_iter()
            .find(|item| item.name.eq_ignore_ascii_case(name))
            .map(|item| {
                source[..item.bytes.start].chars().count()..source[..item.bytes.end].chars().count()
            }),
    )
}
pub(super) fn references(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<Vec<std::ops::Range<usize>>> {
    let target = definition(source, cursor_chars, dialect)?;
    let Some(target) = target else {
        return Some(Vec::new());
    };
    let start = crate::char_to_byte(source, target.start);
    let end = crate::char_to_byte(source, target.end);
    let name = &source[start..end];
    let tokens = crate::lex(source, dialect);
    let mut previous: Option<&Token> = None;
    let mut result = vec![target];
    let mut offset = 0;
    for token in &tokens {
        let text = &source[token.bytes.clone()];
        let length = text.chars().count();
        if token.kind == Kind::Identifier
            && text.eq_ignore_ascii_case(name)
            && previous.is_some_and(|t| {
                &source[t.bytes.clone()] == ":"
                    || (t.kind == Kind::Keyword
                        && source[t.bytes.clone()].eq_ignore_ascii_case("OF"))
            })
        {
            result.push(offset..offset + length);
        }
        if !matches!(token.kind, Kind::Comment | Kind::Whitespace) {
            previous = Some(token);
        }
        offset += length;
    }
    result.sort_by_key(|r| r.start);
    result.dedup();
    Some(result)
}
pub(super) fn info(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<Option<crate::LocalInfo>> {
    let target = definition(source, cursor_chars, dialect)?;
    Some(target.and_then(|declaration| {
        let tokens = crate::lex(source, dialect);
        let start = crate::char_to_byte(source, declaration.start);
        let end = crate::char_to_byte(source, declaration.end);
        let item = names(source, &tokens)
            .into_iter()
            .find(|item| item.bytes.start == start)?;
        let declared_type = if item.kind == "FUNCTION_BLOCK" {
            "FUNCTION_BLOCK".into()
        } else {
            let mut tail = tokens.iter().filter(|t| {
                t.bytes.start >= end && !matches!(t.kind, Kind::Whitespace | Kind::Comment)
            });
            let colon = tail.next()?;
            if &source[colon.bytes.clone()] != ":" {
                return None;
            }
            let first = tail.next()?;
            if source[first.bytes.clone()].eq_ignore_ascii_case("STRUCT") {
                "STRUCT".into()
            } else {
                let stop = tail
                    .find(|t| t.kind == Kind::Operator && &source[t.bytes.clone()] == ";")
                    .map_or(source.len(), |t| t.bytes.start);
                source[first.bytes.start..stop]
                    .trim()
                    .chars()
                    .take(240)
                    .collect()
            }
        };
        Some(crate::LocalInfo {
            name: item.name.into(),
            declared_type,
            section: item.kind.into(),
            line: source[..start].bytes().filter(|&b| b == b'\n').count() + 1,
            declaration,
        })
    }))
}
#[cfg(test)]
mod tests {
    use crate::{apply_completion, complete, Dialect};
    #[test]
    fn type_references_include_alias_and_other_pous_but_not_variables_or_comments() {
        let source = "(* ø *) TYPE TData:INT; TAlias:TData; END_TYPE PROGRAM P VAR A:TData; TData:BOOL; END_VAR TData:=TRUE; S:='TData'; (* X:TData *) END_PROGRAM PROGRAM Q VAR B:ARRAY[0..2] OF (* doc *)tdata";
        let ranges = crate::references(source, source.chars().count(), Dialect::Portable);
        assert_eq!(ranges.len(), 4);
        for range in ranges {
            assert!(source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>()
                .eq_ignore_ascii_case("TData"));
        }
        let source = "FUNCTION_BLOCK Drive END_FUNCTION_BLOCK PROGRAM P VAR M:Drive; END_VAR END_PROGRAM PROGRAM Q VAR N:Drive";
        assert_eq!(
            crate::references(source, source.chars().count(), Dialect::Portable).len(),
            3
        );
        let source = "TYPE TData:INT; tdata:BOOL; END_TYPE PROGRAM P VAR A:TData";
        assert!(crate::references(source, source.chars().count(), Dialect::Portable).is_empty());
    }
    #[test]
    fn type_info_shows_declared_form_without_expanding_aliases_or_private_fields() {
        let prefix = "TYPE TAlias:INT; TNext:TAlias; TData:STRUCT Secret:BOOL; END_STRUCT; TArray:ARRAY[0..2] OF INT; END_TYPE FUNCTION_BLOCK Drive VAR Hidden:INT; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Value:";
        for (name, form, kind) in [
            ("TAlias", "INT", "TYPE"),
            ("TNext", "TAlias", "TYPE"),
            ("TData", "STRUCT", "TYPE"),
            ("TArray", "ARRAY[0..2] OF INT", "TYPE"),
            ("Drive", "FUNCTION_BLOCK", "FUNCTION_BLOCK"),
        ] {
            let source = format!("{prefix}{name}");
            let info =
                crate::symbol_info(&source, source.chars().count(), Dialect::Portable).unwrap();
            assert_eq!(info.name, name);
            assert_eq!(info.declared_type, form);
            assert_eq!(info.section, kind);
            assert_eq!(info.line, 1);
            assert_eq!(
                crate::definition(&source, source.chars().count(), Dialect::Portable),
                Some(info.declaration)
            );
        }
        let source = "PROGRAM P VAR Unknown:INT; V:Unknown";
        assert!(crate::symbol_info(source, source.chars().count(), Dialect::Portable).is_none());
    }
    #[test]
    fn type_navigation_handles_arrays_comments_case_and_unicode_positions() {
        let prefix = "(* ø *) TYPE TData:INT; TAlias:TData; END_TYPE FUNCTION_BLOCK Drive END_FUNCTION_BLOCK PROGRAM P VAR Value:";
        for suffix in ["TData", "(* note *)tdata", "ARRAY[0..2] OF TData", "Drive"] {
            let source = format!("{prefix}{suffix}");
            let range =
                crate::definition(&source, source.chars().count(), Dialect::Portable).unwrap();
            let actual = source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>();
            assert_eq!(actual, if suffix == "Drive" { "Drive" } else { "TData" });
            assert!(range.start < prefix.chars().count());
        }
    }
    #[test]
    fn ambiguous_or_unknown_type_names_do_not_jump_to_same_named_variables() {
        for source in [
            "TYPE TData:INT; tdata:BOOL; END_TYPE PROGRAM P VAR V:TData",
            "PROGRAM P VAR Unknown:INT; V:Unknown",
            "PROGRAM P VAR V:TON",
        ] {
            assert!(crate::definition(source, source.chars().count(), Dialect::Portable).is_none());
        }
    }
    #[test]
    fn completion_includes_multiple_source_types_and_block_types() {
        let prefix = "TYPE TAlias:INT; TData:STRUCT Hidden:BOOL; END_STRUCT; TMode:(Off,On); TArray:ARRAY[0..2] OF INT; END_TYPE FUNCTION_BLOCK Drive END_FUNCTION_BLOCK PROGRAM P VAR Value:";
        let source = format!("{prefix}TD");
        let hints = complete(&source, source.chars().count(), Dialect::Portable, false);
        assert_eq!(hints.hints.len(), 1);
        assert_eq!(hints.hints[0].label, "TData");
        let mut edited = source.clone();
        apply_completion(&mut edited, hints.replace, &hints.hints[0].insert);
        assert!(edited.ends_with("Value:TData"));
        let source = format!("{prefix}Dr");
        assert!(
            complete(&source, source.chars().count(), Dialect::Portable, false)
                .hints
                .iter()
                .any(|h| h.label == "Drive")
        );
        for name in ["TAlias", "TMode", "TArray"] {
            let source = format!("{prefix}{name}");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .iter()
                    .any(|h| h.label == name)
            );
        }
    }
    #[test]
    fn duplicate_types_comments_strings_and_nested_fields_do_not_add_type_hints() {
        let source = "(* TYPE TFake:INT; END_TYPE *) TYPE TSame:INT; tsame:BOOL; TData:STRUCT THidden:INT; END_STRUCT; END_TYPE PROGRAM P VAR S:STRING:='TYPE TString:INT; END_TYPE'; END_VAR T";
        let hints = complete(source, source.chars().count(), Dialect::Portable, true);
        for name in ["TFake", "TSame", "tsame", "THidden", "TString"] {
            assert!(!hints.hints.iter().any(|h| h.label == name), "{name}");
        }
        assert!(hints.hints.iter().any(|h| h.label == "TData"));
    }
}
