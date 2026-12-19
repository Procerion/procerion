//! Conservative resolution of named aliases, with optional elementary IEC lookup.
use crate::{Dialect, Kind};
use std::collections::{BTreeMap, BTreeSet};
// Canonical source spelling for bounded text aliases; no runtime size inference.
pub(super) fn bounded_text(datatype: &str) -> Option<String> {
    let (base, rest) = datatype.trim().split_once('(')?;
    let base = base.trim().to_ascii_uppercase();
    if !matches!(base.as_str(), "STRING" | "WSTRING" | "USTRING") {
        return None;
    }
    let length = rest.strip_suffix(')')?.trim();
    if length.is_empty() || !length.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let length = length.parse::<u16>().ok()?;
    (length > 0).then(|| format!("{base}({length})"))
}
type Definitions = BTreeMap<String, Vec<Option<String>>>;
pub struct TypeAliases {
    local: Definitions,
    project: Definitions,
}
impl TypeAliases {
    pub fn new(source: &str, project: &str, dialect: Dialect) -> Self {
        Self {
            local: definitions(source, dialect),
            project: definitions(project, dialect),
        }
    }
    pub(super) fn from_tokens(source: &str, tokens: &[crate::Token]) -> Self {
        Self {
            local: definitions_from_tokens(source, tokens),
            project: Definitions::new(),
        }
    }
    pub fn resolved_name(&self, datatype: &str) -> Option<String> {
        let mut name =
            bounded_text(datatype).unwrap_or_else(|| datatype.trim().to_ascii_uppercase());
        if name.is_empty()
            || (bounded_text(&name).is_none()
                && !name.chars().all(|ch| ch.is_alphanumeric() || ch == '_'))
        {
            return None;
        }
        let mut seen = BTreeSet::new();
        for _ in 0..16 {
            if !seen.insert(name.clone()) {
                return None;
            }
            match self
                .local
                .get(&name)
                .or_else(|| self.project.get(&name))
                .map(Vec::as_slice)
            {
                Some([Some(target)]) => name = target.clone(),
                Some([None]) | None => return Some(name),
                _ => return None,
            }
        }
        None
    }
    pub fn elementary(&self, datatype: &str) -> Option<String> {
        let name = self.resolved_name(datatype)?;
        let name = bounded_text(&name)
            .and_then(|text| text.split_once('(').map(|(base, _)| base.to_owned()))
            .unwrap_or(name);
        matches!(
            name.as_str(),
            "BOOL"
                | "SINT"
                | "INT"
                | "DINT"
                | "LINT"
                | "USINT"
                | "UINT"
                | "UDINT"
                | "ULINT"
                | "BYTE"
                | "WORD"
                | "DWORD"
                | "LWORD"
                | "REAL"
                | "LREAL"
                | "TIME"
                | "DATE"
                | "TIME_OF_DAY"
                | "TOD"
                | "DATE_AND_TIME"
                | "DT"
                | "STRING"
                | "WSTRING"
        )
        .then_some(name)
    }
}
fn definitions(source: &str, dialect: Dialect) -> Definitions {
    if source.len() > 1_000_000 {
        return Definitions::new();
    }
    definitions_from_tokens(source, &crate::lex(source, dialect))
}
fn definitions_from_tokens(source: &str, all: &[crate::Token]) -> Definitions {
    let mut result = Definitions::new();
    if source.len() > 1_000_000 {
        return result;
    }
    let tokens: Vec<_> = all
        .iter()
        .filter(|token| !matches!(token.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let mut statement = None;
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        let word = text(index);
        if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("TYPE") {
            statement = Some(index + 1);
            depth = 0;
        } else if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("END_TYPE") {
            if let Some(start) = statement {
                if start + 1 < index
                    && tokens[start].kind == Kind::Identifier
                    && text(start + 1) == ":"
                {
                    result
                        .entry(text(start).to_ascii_uppercase())
                        .or_default()
                        .push(None);
                }
            }
            statement = None;
        } else if let Some(start) = statement {
            if word.eq_ignore_ascii_case("STRUCT") {
                depth += 1;
            }
            if word.eq_ignore_ascii_case("END_STRUCT") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    if start + 1 < index
                        && tokens[start].kind == Kind::Identifier
                        && text(start + 1) == ":"
                    {
                        result
                            .entry(text(start).to_ascii_uppercase())
                            .or_default()
                            .push(None);
                    }
                    statement = Some(index + 1);
                }
            }
            if word == ";" && depth == 0 {
                if start + 1 < index
                    && tokens[start].kind == Kind::Identifier
                    && text(start + 1) == ":"
                {
                    let target = (index == start + 3
                        && matches!(tokens[start + 2].kind, Kind::Identifier | Kind::Type))
                    .then(|| text(start + 2).to_ascii_uppercase())
                    .or_else(|| {
                        bounded_text(&(start + 2..index).map(text).collect::<Vec<_>>().join(" "))
                    });
                    result
                        .entry(text(start).to_ascii_uppercase())
                        .or_default()
                        .push(target);
                }
                statement = Some(index + 1);
            }
        } else if token.kind == Kind::Keyword && word.eq_ignore_ascii_case("FUNCTION_BLOCK") {
            if let Some(name) = tokens
                .get(index + 1)
                .filter(|token| token.kind == Kind::Identifier)
            {
                result
                    .entry(source[name.bytes.clone()].to_ascii_uppercase())
                    .or_default()
                    .push(None);
            }
        }
    }
    if let Some(start) = statement {
        if start + 1 < tokens.len()
            && tokens[start].kind == Kind::Identifier
            && text(start + 1) == ":"
        {
            result
                .entry(text(start).to_ascii_uppercase())
                .or_default()
                .push(None);
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_text_aliases_follow_chains_and_keep_declared_lengths() {
        let aliases = TypeAliases::new(
            "TYPE TLabel:STRING(80); TWide:WSTRING(40); Chain:TLabel; END_TYPE",
            "",
            Dialect::Portable,
        );
        assert_eq!(
            aliases.resolved_name("Chain").as_deref(),
            Some("STRING(80)")
        );
        assert_eq!(aliases.elementary("Chain").as_deref(), Some("STRING"));
        assert_eq!(aliases.elementary("TWide").as_deref(), Some("WSTRING"));
        assert_eq!(
            aliases.resolved_name(" string ( 080 ) ").as_deref(),
            Some("STRING(80)")
        );
        assert_eq!(aliases.elementary("STRING(80)").as_deref(), Some("STRING"));
        for bad in [
            "STRING(0)",
            "STRING(-1)",
            "STRING(80+1)",
            "STR ING(80)",
            "STRING(8 0)",
            "STRING(80);END_TYPE",
            "STRING(65536)",
        ] {
            assert!(aliases.elementary(bad).is_none(), "{bad}");
        }
        for source in [
            "TYPE TLabel:STRING(80); tlabel:STRING(40); END_TYPE",
            "TYPE TLabel:STRING(0); END_TYPE",
            "TYPE TLabel:",
        ] {
            assert!(TypeAliases::new(
                source,
                "TYPE TLabel:STRING(80); END_TYPE",
                Dialect::Portable
            )
            .elementary("TLabel")
            .is_none());
        }
    }
    #[test]
    fn aliases_after_structs_resolve_and_incomplete_local_definitions_shadow_project_types() {
        let aliases = TypeAliases::new(
            "TYPE State:STRUCT Ready:BOOL; END_STRUCT Flag:BOOL; END_TYPE",
            "",
            Dialect::Portable,
        );
        assert_eq!(aliases.elementary("Flag").as_deref(), Some("BOOL"));
        for source in ["TYPE Flag:INT END_TYPE", "TYPE Flag:"] {
            assert!(
                TypeAliases::new(source, "TYPE Flag:BOOL; END_TYPE", Dialect::Portable)
                    .elementary("Flag")
                    .is_none()
            );
        }
    }
    #[test]
    fn resolves_elementary_chains_with_local_precedence_and_no_struct_guessing() {
        let aliases = TypeAliases::new(
            "TYPE Flag:BOOL; Chain:Flag; END_TYPE",
            "TYPE Flag:INT; Delay:TIME; END_TYPE",
            Dialect::Portable,
        );
        assert_eq!(aliases.elementary("Chain").as_deref(), Some("BOOL"));
        assert_eq!(aliases.elementary("Delay").as_deref(), Some("TIME"));
        assert!(aliases.elementary("Unknown").is_none());
        let aliases = TypeAliases::new(
            "TYPE State:STRUCT Ready:BOOL; END_STRUCT END_TYPE",
            "",
            Dialect::Portable,
        );
        assert!(aliases.elementary("State").is_none());
    }
    #[test]
    fn cyclic_duplicate_and_non_elementary_aliases_fail_closed() {
        for source in [
            "TYPE A:B; B:A; END_TYPE",
            "TYPE A:BOOL; A:BOOL; END_TYPE",
            "TYPE A:ARRAY[0..1] OF BOOL; END_TYPE",
            "TYPE A:BOOL; END_TYPE FUNCTION_BLOCK A END_FUNCTION_BLOCK",
        ] {
            assert!(
                TypeAliases::new(source, "", Dialect::Portable)
                    .elementary("A")
                    .is_none(),
                "{source}"
            );
        }
    }
}
