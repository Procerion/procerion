//! Local source interfaces and advisory standard ports; no project-wide type inference.
use crate::{local_declarations, Hint, Kind, Token};
/// Find the root token of a named member path, crossing balanced array brackets.
/// `tokens` must exclude comments and whitespace. This identifies syntax only.
pub fn member_path_start(source: &str, tokens: &[&Token], target: usize) -> Option<usize> {
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let mut root = target;
    tokens.get(root)?;
    if text(root) == "]" {
        let mut depth = 1usize;
        while root > 0 && depth > 0 {
            root -= 1;
            match text(root) {
                "]" => depth += 1,
                "[" => depth -= 1,
                _ => {}
            }
        }
        if depth != 0 {
            return None;
        }
        root = root.checked_sub(1)?;
    }
    if tokens.get(root)?.kind != Kind::Identifier {
        return None;
    }
    while root >= 2 && text(root - 1) == "." {
        root -= 2;
        if text(root) == "]" {
            let mut depth = 1usize;
            while root > 0 && depth > 0 {
                root -= 1;
                match text(root) {
                    "]" => depth += 1,
                    "[" => depth -= 1,
                    _ => {}
                }
            }
            if depth != 0 {
                return None;
            }
            root = root.checked_sub(1)?;
        }
        if tokens[root].kind != Kind::Identifier {
            return None;
        }
    }
    Some(root)
}

type Resolved = (String, Option<Vec<crate::LocalDeclaration>>);
fn struct_fields(
    source: &str,
    tokens: &[&Token],
    start: usize,
) -> Option<Vec<crate::LocalDeclaration>> {
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    if !tokens
        .get(start)
        .is_some_and(|token| source[token.bytes.clone()].eq_ignore_ascii_case("STRUCT"))
    {
        return None;
    }
    let mut depth = 1usize;
    let mut statement = start + 1;
    let mut fields = Vec::new();
    let mut names = std::collections::BTreeSet::new();
    for index in start + 1..tokens.len() {
        let word = text(index);
        if word.eq_ignore_ascii_case("END_TYPE") {
            return None;
        }
        if word.eq_ignore_ascii_case("STRUCT") {
            depth += 1;
        }
        if word.eq_ignore_ascii_case("END_STRUCT") {
            depth -= 1;
            if depth == 0 {
                return (statement == index).then_some(fields);
            }
        }
        if word == ";" && depth == 1 {
            let colon = (statement..index).find(|index| text(*index) == ":")?;
            let type_end = (colon + 1..index)
                .find(|index| text(*index) == ":")
                .unwrap_or(index);
            if colon + 1 == type_end {
                return None;
            }
            let datatype = if text(colon + 1).eq_ignore_ascii_case("STRUCT") {
                "STRUCT".into()
            } else {
                (colon + 1..type_end)
                    .map(text)
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let mut expect_name = true;
            for token in &tokens[statement..colon] {
                let name = &source[token.bytes.clone()];
                if expect_name {
                    if token.kind != Kind::Identifier || !names.insert(name.to_ascii_uppercase()) {
                        return None;
                    }
                    fields.push(crate::LocalDeclaration {
                        bytes: token.bytes.clone(),
                        detail: datatype.clone(),
                        section: "STRUCT".into(),
                    });
                } else if name != "," {
                    return None;
                }
                expect_name = !expect_name;
            }
            if expect_name {
                return None;
            }
            statement = index + 1;
        }
    }
    None
}
#[derive(Clone, Copy)]
enum ArrayIndex {
    Literal(i64),
    Variable,
}
fn resolve(
    source: &str,
    tokens: &[Token],
    cursor: usize,
    receiver: &str,
    index: Option<ArrayIndex>,
) -> Option<Resolved> {
    let declarations: Vec<_> = local_declarations(source, tokens, cursor)
        .into_iter()
        .filter(|d| source[d.bytes.clone()].eq_ignore_ascii_case(receiver))
        .collect();
    if declarations.len() != 1 {
        return None;
    }
    resolve_declaration(source, tokens, &declarations[0], index)
}
fn resolve_declaration(
    source: &str,
    tokens: &[Token],
    declaration: &crate::LocalDeclaration,
    index: Option<ArrayIndex>,
) -> Option<Resolved> {
    if !declaration.detail.eq_ignore_ascii_case("STRUCT") {
        return resolve_access_type(source, tokens, &declaration.detail, index);
    }
    if index.is_some() {
        return None;
    }
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let name = significant
        .iter()
        .position(|t| t.bytes == declaration.bytes)?;
    let colon = (name + 1..significant.len())
        .take_while(|&i| {
            let word = &source[significant[i].bytes.clone()];
            word != ";"
                && !word.eq_ignore_ascii_case("END_VAR")
                && !word.eq_ignore_ascii_case("END_STRUCT")
        })
        .find(|&i| &source[significant[i].bytes.clone()] == ":")?;
    Some((
        "STRUCT".into(),
        Some(struct_fields(source, &significant, colon + 1)?),
    ))
}
// One-dimensional arrays with decimal bounds and literal or typed local indices.
// This is advisory source lookup; no expression evaluation or runtime reads.
pub(super) fn source_array_type(
    source: &str,
    dialect: crate::Dialect,
    datatype: &str,
) -> Option<crate::ArrayType> {
    let tokens = crate::lex(source, dialect);
    array_from_type(source, &tokens, datatype)
}
fn array_from_type(source: &str, tokens: &[Token], datatype: &str) -> Option<crate::ArrayType> {
    let mut declaration = datatype.to_owned();
    if !datatype
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
        .starts_with("ARRAY[")
    {
        let name = crate::TypeAliases::from_tokens(source, tokens).resolved_name(datatype)?;
        let types = crate::source_types::names(source, tokens);
        let definition = types
            .iter()
            .find(|ty| ty.kind == "TYPE" && ty.name.eq_ignore_ascii_case(&name))?;
        let tail = &source[definition.bytes.end..];
        declaration = tail.strip_prefix(':').unwrap_or(tail).to_owned();
        // Whitespace before the colon is allowed; keep extraction bounded to the declaration.
        declaration = declaration
            .trim_start()
            .strip_prefix(':')
            .unwrap_or(&declaration)
            .to_owned();
        let end = declaration.find(';')?;
        declaration.truncate(end);
    }
    crate::ArrayType::parse(&declaration)
}
fn resolve_access_type(
    source: &str,
    tokens: &[Token],
    datatype: &str,
    index: Option<ArrayIndex>,
) -> Option<Resolved> {
    let Some(index) = index else {
        return resolve_type(source, tokens, datatype);
    };
    let array = array_from_type(source, tokens, datatype)?;
    let literal = match index {
        ArrayIndex::Literal(index) => Some(index),
        ArrayIndex::Variable => None,
    };
    resolve_type(source, tokens, array.element_at(literal)?)
}
pub(super) fn resolve_type(source: &str, tokens: &[Token], datatype: &str) -> Option<Resolved> {
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |token: &Token| &source[token.bytes.clone()];
    let ty = crate::TypeAliases::from_tokens(source, tokens).resolved_name(datatype)?;
    let source_types = crate::source_types::names(source, tokens);
    // A source-defined type can shadow a standard type with the same spelling.
    let mut in_type = false;
    let mut definitions = Vec::new();
    let mut types = Vec::new();
    for (index, token) in significant.iter().enumerate() {
        if token.kind == Kind::Keyword && text(token).eq_ignore_ascii_case("TYPE") {
            in_type = true;
        }
        if token.kind == Kind::Keyword && text(token).eq_ignore_ascii_case("END_TYPE") {
            in_type = false;
        }
        if token.kind == Kind::Identifier && text(token).eq_ignore_ascii_case(&ty) {
            let named_block =
                index > 0 && text(significant[index - 1]).eq_ignore_ascii_case("FUNCTION_BLOCK");
            let named_type = in_type
                && source_types
                    .iter()
                    .any(|item| item.kind == "TYPE" && item.bytes == token.bytes);
            if named_type {
                types.push(index + 2);
            }
            if named_block {
                definitions.push(token.bytes.end);
            }
        }
    }
    if definitions.len() + types.len() > 1 {
        return None;
    }
    if let Some(&start) = types.first() {
        if significant
            .get(start)
            .is_some_and(|token| text(token) == "(")
            && crate::enum_completion::is_enum(source, &ty)
        {
            return Some((ty, None));
        }
        return Some((ty, Some(struct_fields(source, &significant, start)?)));
    }
    if let Some(&definition_cursor) = definitions.first() {
        let public: Vec<_> = local_declarations(source, tokens, definition_cursor)
            .into_iter()
            .filter(|declaration| {
                matches!(
                    declaration.section.as_str(),
                    "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT"
                )
            })
            .collect();
        let mut names = std::collections::BTreeSet::new();
        if public.iter().any(|declaration| {
            !names.insert(source[declaration.bytes.clone()].to_ascii_uppercase())
        }) {
            return None;
        }
        return Some((ty, Some(public)));
    }
    Some((ty, None))
}
pub(super) fn info(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<crate::LocalInfo> {
    if cursor_chars > source.chars().count() {
        return None;
    }
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let member = tokens
        .iter()
        .find(|t| t.bytes.contains(&cursor) && t.kind == Kind::Identifier)
        .or_else(|| {
            tokens
                .iter()
                .find(|t| t.bytes.end == cursor && t.kind == Kind::Identifier)
        })?;
    let before: Vec<_> = tokens
        .iter()
        .filter(|t| {
            t.bytes.end <= member.bytes.start && !matches!(t.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let text = |token: &Token| &source[token.bytes.clone()];
    if before.last().is_none_or(|t| text(t) != ".") {
        return None;
    }
    let (_, public) = resolve_receiver(source, &tokens, cursor, &before)?;
    let declaration = public?
        .into_iter()
        .find(|d| source[d.bytes.clone()].eq_ignore_ascii_case(text(member)))?;
    Some(crate::LocalInfo {
        name: source[declaration.bytes.clone()].into(),
        declared_type: declaration.detail,
        section: declaration.section,
        line: source[..declaration.bytes.start]
            .bytes()
            .filter(|&b| b == b'\n')
            .count()
            + 1,
        declaration: source[..declaration.bytes.start].chars().count()
            ..source[..declaration.bytes.end].chars().count(),
    })
}
pub(super) fn references(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Vec<std::ops::Range<usize>> {
    let Some(port) = info(source, cursor_chars, dialect) else {
        return Vec::new();
    };
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let Some(index) = significant.iter().position(|t| {
        t.kind == Kind::Identifier && t.bytes.start <= cursor && cursor <= t.bytes.end
    }) else {
        return Vec::new();
    };
    let Some(receiver) = index.checked_sub(2).and_then(|i| significant.get(i)) else {
        return Vec::new();
    };
    if index >= 3 && &source[significant[index - 3].bytes.clone()] == "." {
        // Nested navigation is supported; do not apply the direct-instance
        // reference/rename algorithm to an intermediate member name.
        return Vec::new();
    }
    if receiver.kind != Kind::Identifier {
        // Indexed receivers need element-aware reference identity before renaming.
        return Vec::new();
    }
    if local_declarations(source, &tokens, cursor)
        .iter()
        .any(|declaration| {
            source[declaration.bytes.clone()].eq_ignore_ascii_case(&source[receiver.bytes.clone()])
                && declaration.detail.eq_ignore_ascii_case("STRUCT")
        })
    {
        // Grouped inline parents share one field declaration. Do not offer a
        // partial reference/rename set based on only one receiver instance.
        return Vec::new();
    }
    let receiver_cursor = source[..receiver.bytes.end].chars().count();
    let uses = crate::local_references(source, receiver_cursor, dialect);
    let mut result = vec![port.declaration];
    for usage in uses {
        let byte = crate::char_to_byte(source, usage.start);
        let Some(index) = significant.iter().position(|t| t.bytes.start == byte) else {
            continue;
        };
        let Some(dot) = significant.get(index + 1) else {
            continue;
        };
        let Some(member) = significant.get(index + 2) else {
            continue;
        };
        if &source[dot.bytes.clone()] == "."
            && member.kind == Kind::Identifier
            && source[member.bytes.clone()].eq_ignore_ascii_case(&port.name)
        {
            result.push(
                source[..member.bytes.start].chars().count()
                    ..source[..member.bytes.end].chars().count(),
            );
        }
    }
    result.sort_by_key(|r| r.start);
    result.dedup();
    result
}
// Datatype-only lookup keeps incomplete nested assignments independent from
// navigation/reference identities, which are still handled by the symbol service.
pub(super) fn member_datatype(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<String> {
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let member = tokens
        .iter()
        .find(|token| token.kind == Kind::Identifier && token.bytes.end == cursor)?;
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= member.bytes.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let (ty, fields) = resolve_receiver(source, &tokens, cursor, &before)?;
    let name = &source[member.bytes.clone()];
    if let Some(fields) = fields {
        fields
            .into_iter()
            .find(|field| source[field.bytes.clone()].eq_ignore_ascii_case(name))
            .map(|field| field.detail)
    } else {
        standard_ports(&ty)?
            .iter()
            .find(|(field, _, _)| field.eq_ignore_ascii_case(name))
            .map(|(_, datatype, _)| (*datatype).to_owned())
    }
}

pub(super) fn indexed_datatype(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Option<String> {
    if cursor_chars > source.chars().count() {
        return None;
    }
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= cursor && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    if before
        .last()
        .is_none_or(|token| token.bytes.end != cursor || &source[token.bytes.clone()] != "]")
    {
        return None;
    }
    resolve_path(source, &tokens, cursor, &before).map(|resolved| resolved.0)
}
fn resolve_receiver(
    source: &str,
    tokens: &[Token],
    cursor: usize,
    before: &[&Token],
) -> Option<Resolved> {
    let text = |token: &Token| &source[token.bytes.clone()];
    if before.last().is_none_or(|token| text(token) != ".") {
        return None;
    }
    resolve_path(source, tokens, cursor, &before[..before.len() - 1])
}
// Shared source-only path lookup for dot receivers and indexed assignment targets.
fn resolve_path(
    source: &str,
    tokens: &[Token],
    cursor: usize,
    before: &[&Token],
) -> Option<Resolved> {
    let text = |token: &Token| &source[token.bytes.clone()];
    let mut path = Vec::new();
    let mut index = before.len();
    loop {
        let mut receiver_index = index.checked_sub(1)?;
        let element_index = if text(before[receiver_index]) == "]" {
            let close = receiver_index;
            let open = before[..close]
                .iter()
                .rposition(|token| text(token) == "[")?;
            let index_tokens = &before[open + 1..close];
            receiver_index = open.checked_sub(1)?;
            if let [variable] = index_tokens {
                if variable.kind == Kind::Identifier {
                    let declarations: Vec<_> = local_declarations(source, tokens, cursor)
                        .into_iter()
                        .filter(|declaration| {
                            source[declaration.bytes.clone()].eq_ignore_ascii_case(text(variable))
                        })
                        .collect();
                    let [declaration] = declarations.as_slice() else {
                        return None;
                    };
                    let datatype = crate::TypeAliases::from_tokens(source, tokens)
                        .elementary(&declaration.detail)?;
                    if !matches!(
                        datatype.as_str(),
                        "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
                    ) {
                        return None;
                    }
                    Some(ArrayIndex::Variable)
                } else {
                    Some(ArrayIndex::Literal(text(variable).parse::<i64>().ok()?))
                }
            } else if let [sign, number] = index_tokens {
                if !matches!(text(sign), "+" | "-") || number.kind != Kind::Number {
                    return None;
                }
                Some(ArrayIndex::Literal(
                    format!("{}{}", text(sign), text(number))
                        .parse::<i64>()
                        .ok()?,
                ))
            } else if index_tokens.len() <= 31
                && index_tokens.len() % 2 == 1
                && index_tokens.iter().enumerate().all(|(position, token)| {
                    if position % 2 == 0 {
                        token.kind == Kind::Identifier
                    } else {
                        text(token) == "."
                    }
                })
            {
                // Only a dotted field path is accepted here, never an expression
                // or another indexed receiver. This bounds the recursive lookup.
                let (datatype, _) = resolve_path(source, tokens, cursor, index_tokens)?;
                let datatype =
                    crate::TypeAliases::from_tokens(source, tokens).elementary(&datatype)?;
                if !matches!(
                    datatype.as_str(),
                    "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
                ) {
                    return None;
                }
                Some(ArrayIndex::Variable)
            } else {
                return None;
            }
        } else {
            None
        };
        let receiver = before[receiver_index];
        if receiver.kind != Kind::Identifier || path.len() >= 16 {
            return None;
        }
        path.push((text(receiver).to_owned(), element_index));
        index = receiver_index;
        if index > 0 && text(before[index - 1]) == "." {
            index -= 1;
        } else {
            break;
        }
    }
    path.reverse();
    let mut resolved = resolve(source, tokens, cursor, &path[0].0, path[0].1)?;
    for (member, index) in &path[1..] {
        let next = if let Some(public) = &resolved.1 {
            let declaration = public
                .iter()
                .find(|field| source[field.bytes.clone()].eq_ignore_ascii_case(member))?;
            resolve_declaration(source, tokens, declaration, *index)?
        } else {
            let datatype = standard_ports(&resolved.0)?
                .iter()
                .find(|(name, _, _)| name.eq_ignore_ascii_case(member))?
                .1;
            resolve_access_type(source, tokens, datatype, *index)?
        };
        resolved = next;
    }
    Some(resolved)
}

// Resolve all candidate datatypes together, avoiding a full source scan per field.
// Only names/types escape this helper; callers retain their original edit ranges.
pub(super) fn completion_datatypes(
    source: &str,
    cursor_chars: usize,
    dialect: crate::Dialect,
) -> Vec<(String, String)> {
    let cursor = crate::char_to_byte(source, cursor_chars);
    let tokens = crate::lex(source, dialect);
    let mut start = cursor;
    while start > 0 {
        let Some(ch) = source[..start].chars().next_back() else {
            break;
        };
        if !ch.is_alphanumeric() && ch != '_' {
            break;
        }
        start -= ch.len_utf8();
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= start && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let Some((ty, fields)) = resolve_receiver(source, &tokens, cursor, &before) else {
        return Vec::new();
    };
    if let Some(fields) = fields {
        return fields
            .into_iter()
            .map(|field| (source[field.bytes].to_owned(), field.detail))
            .collect();
    }
    standard_ports(&ty)
        .map(|ports| {
            ports
                .iter()
                .map(|(name, datatype, _)| ((*name).to_owned(), (*datatype).to_owned()))
                .collect()
        })
        .unwrap_or_default()
}
pub(super) fn complete(
    source: &str,
    tokens: &[Token],
    cursor: usize,
    start: usize,
    prefix: &str,
) -> Option<Vec<Hint>> {
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let before: Vec<_> = significant
        .iter()
        .filter(|t| t.bytes.end <= start)
        .collect();
    let text = |token: &Token| &source[token.bytes.clone()];
    if before.last().is_none_or(|token| text(token) != ".") {
        return None;
    }
    let empty = || Some(Vec::new());
    let before: Vec<_> = before.into_iter().copied().collect();
    let Some(resolved) = resolve_receiver(source, tokens, cursor, &before) else {
        return empty();
    };
    let (ty, source_ports) = resolved;
    if let Some(public) = source_ports {
        return Some(
            public
                .into_iter()
                .filter_map(|declaration| {
                    let name = &source[declaration.bytes];
                    name.to_ascii_uppercase()
                        .starts_with(&prefix.to_ascii_uppercase())
                        .then(|| Hint {
                            label: name.into(),
                            insert: name.into(),
                            detail: format!(
                                "{ty}.{name}: {} · {} · local source declaration; not type-checked",
                                declaration.detail, declaration.section
                            ),
                        })
                })
                .collect(),
        );
    }
    let Some(ports) = standard_ports(&ty) else {
        return empty();
    };
    Some(ports.iter().filter(|(name,_,_)| name.starts_with(&prefix.to_ascii_uppercase())).map(|(name, datatype, direction)| Hint {
        label: (*name).into(), insert: (*name).into(),
        detail: format!("{ty}.{name}: {datatype} · {direction} · standard-library hint; availability not verified"),
    }).collect())
}
pub(super) fn standard_ports(
    datatype: &str,
) -> Option<&'static [(&'static str, &'static str, &'static str)]> {
    Some(match datatype {
        "TON" | "TOF" | "TP" => &[
            ("IN", "BOOL", "input"),
            ("PT", "TIME", "input"),
            ("Q", "BOOL", "output"),
            ("ET", "TIME", "output"),
        ],
        "CTU" => &[
            ("CU", "BOOL", "input"),
            ("R", "BOOL", "input"),
            ("PV", "INT", "input"),
            ("Q", "BOOL", "output"),
            ("CV", "INT", "output"),
        ],
        "CTD" => &[
            ("CD", "BOOL", "input"),
            ("LD", "BOOL", "input"),
            ("PV", "INT", "input"),
            ("Q", "BOOL", "output"),
            ("CV", "INT", "output"),
        ],
        "CTUD" => &[
            ("CU", "BOOL", "input"),
            ("CD", "BOOL", "input"),
            ("R", "BOOL", "input"),
            ("LD", "BOOL", "input"),
            ("PV", "INT", "input"),
            ("QU", "BOOL", "output"),
            ("QD", "BOOL", "output"),
            ("CV", "INT", "output"),
        ],
        "R_TRIG" | "F_TRIG" => &[("CLK", "BOOL", "input"), ("Q", "BOOL", "output")],
        _ => return None,
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn inline_struct_completion_navigation_and_typed_values_follow_nested_fields() {
        let declarations = "// ø\r\nPROGRAM Main VAR State,Other:STRUCT Enabled:BOOL; \
            Nested:STRUCT Count:INT; Ready:BOOL; END_STRUCT; END_STRUCT; END_VAR ";
        for (suffix, names) in [
            ("State.", vec!["Enabled", "Nested"]),
            ("Other.Nested.", vec!["Count", "Ready"]),
        ] {
            let source = format!("{declarations}{suffix}");
            let hints = complete(&source, source.chars().count(), Dialect::Portable, false).hints;
            assert_eq!(
                hints.into_iter().map(|h| h.label).collect::<Vec<_>>(),
                names
            );
        }
        let source = format!("{declarations}State.Nested.Ready");
        let info = crate::symbol_info(&source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(
            source
                .chars()
                .skip(info.declaration.start)
                .take(info.declaration.len())
                .collect::<String>(),
            "Ready"
        );
        assert_eq!(
            crate::definition(&source, source.chars().count(), Dialect::Portable),
            Some(info.declaration)
        );
        let source = format!("{declarations}State.Nested.Ready := ");
        let hints = crate::complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            "",
        )
        .hints;
        assert!(hints.iter().any(|h| h.label == "TRUE"));
        assert!(hints.iter().any(|h| h.label == "FALSE"));
        let source = format!("{declarations}State.Enabled");
        assert!(crate::references(&source, source.chars().count(), Dialect::Portable).is_empty());
    }
    #[test]
    fn inline_struct_completion_rejects_ambiguous_or_incomplete_field_sets() {
        for declaration in [
            "State:STRUCT Enabled:BOOL; enabled:INT; END_STRUCT;",
            "State:STRUCT Enabled:BOOL END_STRUCT;",
            "State:STRUCT Enabled:BOOL; END_STRUCT; State:INT;",
        ] {
            let source = format!("PROGRAM Main VAR {declaration} END_VAR State.");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .is_empty()
            );
        }
    }
    #[test]
    fn nested_member_hover_and_definition_resolve_the_final_declaration() {
        let source="(* ø *) TYPE Pump:STRUCT Enabled:BOOL; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE PROGRAM Main VAR plant:Plant; END_VAR plant.Unit.Enabled";
        let info = crate::symbol_info(source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(info.section, "STRUCT");
        assert_eq!(
            info.declaration.start,
            source[..source.find("Enabled").unwrap()].chars().count()
        );
        assert_eq!(
            crate::definition(source, source.chars().count(), Dialect::Portable),
            Some(info.declaration)
        );
        assert!(crate::references(source, source.chars().count(), Dialect::Portable).is_empty());
    }
    #[test]
    fn nested_named_struct_members_follow_each_declared_type() {
        let declarations = "TYPE Pump:STRUCT Enabled:BOOL; Count:INT; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE PROGRAM Main VAR plant:Plant; END_VAR ";
        for suffix in ["plant.Unit.", "plant.Unit.En"] {
            let mut source = format!("{declarations}{suffix}");
            let completion = complete(&source, source.chars().count(), Dialect::Portable, false);
            assert_eq!(completion.hints[0].insert, "Enabled");
            crate::apply_completion(&mut source, completion.replace, &completion.hints[0].insert);
            assert!(source.ends_with("plant.Unit.Enabled"));
        }
    }
    #[test]
    fn nested_member_lookup_preserves_visibility_and_rejects_unknown_or_scalar_paths() {
        let declarations = "TYPE Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE FUNCTION_BLOCK Pump VAR_OUTPUT Ready:BOOL; END_VAR VAR Secret:TON; END_VAR END_FUNCTION_BLOCK PROGRAM Main VAR plant:Plant; END_VAR ";
        let source = format!("{declarations}plant.Unit.");
        let hints = complete(&source, source.chars().count(), Dialect::Portable, false).hints;
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].insert, "Ready");
        for suffix in ["plant.Missing.", "plant.Unit.Secret.", "plant.Unit.Ready."] {
            let source = format!("{declarations}{suffix}");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .is_empty(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn struct_variable_completion_and_navigation_preserve_member_type_and_span() {
        let declaration="(* ø *) TYPE MyType : STRUCT Enabled : BOOL; Count,Limit : DINT := 0; END_STRUCT END_TYPE\nPROGRAM Main VAR b : MyType; END_VAR\n";
        let mut source = format!("{declaration}b.en");
        let completion = complete(&source, source.chars().count(), Dialect::Portable, false);
        assert_eq!(completion.hints.len(), 1);
        assert_eq!(completion.hints[0].label, "Enabled");
        assert!(completion.hints[0].detail.contains("BOOL"));
        crate::apply_completion(&mut source, completion.replace, &completion.hints[0].insert);
        assert!(source.ends_with("b.Enabled"));
        let info = crate::symbol_info(&source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(info.section, "STRUCT");
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(
            source
                .chars()
                .skip(info.declaration.start)
                .take(info.declaration.len())
                .collect::<String>(),
            "Enabled"
        );
        let source = format!("{declaration}b.");
        let names = complete(&source, source.chars().count(), Dialect::Portable, false)
            .hints
            .into_iter()
            .map(|hint| hint.label)
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["Enabled", "Count", "Limit"]);
    }
    #[test]
    fn ambiguous_structs_incomplete_fields_and_scalars_do_not_offer_members() {
        for definition in [
            "TYPE T : STRUCT E:BOOL; e:INT; END_STRUCT END_TYPE",
            "TYPE T : STRUCT E:BOOL; END_STRUCT END_TYPE TYPE T:INT; END_TYPE",
            "TYPE T : STRUCT E:BOOL END_STRUCT END_TYPE",
            "TYPE T : INT; END_TYPE",
        ] {
            let source = format!("{definition} PROGRAM P VAR b:T; END_VAR b.");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, true)
                    .hints
                    .is_empty(),
                "{source}"
            );
        }
    }
    #[test]
    fn port_references_are_scoped_to_the_selected_instance() {
        let source = "FUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Motor:Drive; Other:Drive; END_VAR Motor.Ready; Other.Ready; (* Motor.Ready *) Motor.(* note *)ready";
        let ranges = crate::references(source, source.chars().count(), Dialect::Portable);
        assert_eq!(ranges.len(), 3);
        for range in ranges {
            assert!(source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>()
                .eq_ignore_ascii_case("Ready"));
        }
    }

    use crate::{apply_completion, complete, Dialect};
    #[test]
    fn source_port_navigation_preserves_character_offsets_and_visibility() {
        let prefix = "(* unicode: ø *)\r\nFUNCTION_BLOCK Drive VAR_OUTPUT Ready:BOOL; END_VAR VAR Hidden:INT; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Motor:Drive; END_VAR ";
        let source = format!("{prefix}Motor.(* note *)ready");
        let info = crate::symbol_info(&source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(info.name, "Ready");
        assert_eq!(info.section, "VAR_OUTPUT");
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(
            source
                .chars()
                .skip(info.declaration.start)
                .take(info.declaration.len())
                .collect::<String>(),
            "Ready"
        );
        assert_eq!(
            crate::definition(&source, source.chars().count(), Dialect::Portable),
            Some(info.declaration)
        );
        for suffix in ["Motor.Hidden", "Motor.Unknown", "Other.Motor.Ready"] {
            let source = format!("{prefix}{suffix}");
            assert!(
                crate::definition(&source, source.chars().count(), Dialect::Portable).is_none()
            );
        }
        let source = "PROGRAM P VAR Timer:TON; END_VAR Timer.Q";
        assert!(crate::definition(source, source.chars().count(), Dialect::Portable).is_none());
    }
    #[test]
    fn source_defined_blocks_expose_only_public_ports_and_override_standard_names() {
        let source = "FUNCTION_BLOCK Drive VAR_INPUT Enable:BOOL; END_VAR VAR_OUTPUT Ready:BOOL; END_VAR VAR_IN_OUT Setpoint:REAL; END_VAR VAR PrivateState:INT; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Motor:Drive; END_VAR motor.";
        let hints = complete(source, source.chars().count(), Dialect::Portable, false).hints;
        assert_eq!(
            hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
            vec!["Enable", "Ready", "Setpoint"]
        );
        assert!(hints[2].detail.contains("REAL"));
        let source = "FUNCTION_BLOCK TON VAR_INPUT Custom:BOOL; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR Timer:TON; END_VAR Timer.";
        let hints = complete(source, source.chars().count(), Dialect::Portable, false).hints;
        assert_eq!(
            hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
            vec!["Custom"]
        );
    }
    #[test]
    fn ambiguous_block_definitions_or_ports_do_not_produce_member_hints() {
        for source in [
            "FUNCTION_BLOCK Drive VAR_INPUT E:BOOL; e:INT; END_VAR END_FUNCTION_BLOCK PROGRAM P VAR M:Drive; END_VAR M.",
            "FUNCTION_BLOCK Drive END_FUNCTION_BLOCK FUNCTION_BLOCK Drive END_FUNCTION_BLOCK PROGRAM P VAR M:Drive; END_VAR M.",
        ] { assert!(complete(source, source.chars().count(), Dialect::Portable, true).hints.is_empty()); }
    }
    #[test]
    fn member_completion_uses_instance_type_and_replaces_only_port_name() {
        let mut source = "PROGRAM P VAR Timer: TON; Counter: CTU; END_VAR Timer.p".to_owned();
        let completion = complete(&source, source.chars().count(), Dialect::Portable, false);
        assert_eq!(completion.hints.len(), 1);
        assert_eq!(completion.hints[0].label, "PT");
        let cursor = apply_completion(&mut source, completion.replace, &completion.hints[0].insert);
        assert!(source.ends_with("Timer.PT"));
        assert_eq!(cursor, source.chars().count());
        let source = "PROGRAM P VAR Counter: CTU; END_VAR counter.";
        let names: Vec<_> = complete(source, source.chars().count(), Dialect::Portable, false)
            .hints
            .into_iter()
            .map(|h| h.label)
            .collect();
        assert_eq!(names, vec!["CU", "R", "PV", "Q", "CV"]);
    }
    #[test]
    fn unknown_ambiguous_nested_and_shadowed_types_do_not_get_standard_hints() {
        for source in [
            "PROGRAM P VAR T:Unknown; END_VAR T.",
            "PROGRAM P VAR T:TON; t:CTU; END_VAR T.",
            "PROGRAM P VAR T:TON; END_VAR Other.T.",
            "FUNCTION_BLOCK TON END_FUNCTION_BLOCK PROGRAM P VAR T:TON; END_VAR T.",
            "TYPE Alias:BOOL; TON:INT; END_TYPE PROGRAM P VAR T:TON; END_VAR T.",
            "PROGRAM P VAR T:TON; END_VAR // T.",
        ] {
            assert!(
                complete(source, source.chars().count(), Dialect::Portable, true)
                    .hints
                    .is_empty(),
                "{source}"
            );
        }
    }
}

#[cfg(test)]
mod alias_struct_tests {
    use crate::{complete, definition, symbol_info, Dialect};
    const TYPES: &str = "(* ø *) TYPE Data:STRUCT Enabled:BOOL; Name:STRING; END_STRUCT; DataAlias:Data; Chained:DataAlias; Plant:STRUCT Unit:Chained; END_STRUCT; END_TYPE";
    #[test]
    fn aliases_and_nested_alias_fields_resolve_to_original_declarations() {
        for path in ["b.", "plant.Unit."] {
            let source = format!("{TYPES} PROGRAM Main VAR b:Chained; plant:Plant; END_VAR {path}");
            let hints = complete(&source, source.chars().count(), Dialect::Portable, false).hints;
            assert_eq!(
                hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
                vec!["Enabled", "Name"]
            );
        }
        let source = format!("{TYPES} PROGRAM Main VAR b:Chained; END_VAR b.Enabled");
        let info = symbol_info(&source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(
            info.declaration,
            definition(&source, source.chars().count(), Dialect::Portable).unwrap()
        );
        assert_eq!(
            source
                .chars()
                .skip(info.declaration.start)
                .take(info.declaration.len())
                .collect::<String>(),
            "Enabled"
        );
    }
    #[test]
    fn duplicate_cyclic_incomplete_and_array_aliases_offer_no_guessed_fields() {
        for types in [
            "TYPE Alias:Alias; END_TYPE",
            "TYPE Alias:Other; Other:Alias; END_TYPE",
            "TYPE Alias:Data; Alias:Data; Data:STRUCT Enabled:BOOL; END_STRUCT END_TYPE",
            "TYPE Alias:ARRAY[0..1] OF Data; Data:STRUCT Enabled:BOOL; END_STRUCT END_TYPE",
            "TYPE Alias:Data END_TYPE",
        ] {
            let source = format!("{types} PROGRAM Main VAR b:Alias; END_VAR b.");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .is_empty(),
                "{types}"
            );
        }
    }
    #[test]
    fn field_name_matching_type_does_not_create_a_second_type_definition() {
        let source="TYPE Data:STRUCT Data:BOOL; END_STRUCT Alias:Data; END_TYPE PROGRAM Main VAR b:Alias; END_VAR b.";
        assert_eq!(
            complete(source, source.chars().count(), Dialect::Portable, false).hints[0].label,
            "Data"
        );
    }
}

#[cfg(test)]
mod array_member_tests {
    use crate::{complete, definition, references, Dialect};
    const TYPES:&str="TYPE Data:STRUCT Enabled:BOOL; Name:STRING; END_STRUCT Alias:Data; DataArray:ARRAY[-1..2] OF Alias; ArrayAlias:DataArray; Plant:STRUCT Sensors:DataArray; END_STRUCT END_TYPE";
    #[test]
    fn literal_array_elements_follow_struct_aliases_and_nested_array_fields() {
        for path in [
            "Sensors[0].",
            "Named[-1].",
            "Named[2].",
            "plant.Sensors[1].",
        ] {
            let source=format!("{TYPES} PROGRAM Main VAR Sensors:ARRAY[0..2] OF Alias; Named:ArrayAlias; plant:Plant; END_VAR {path}");
            let hints = complete(&source, source.chars().count(), Dialect::Portable, false).hints;
            assert_eq!(
                hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
                vec!["Enabled", "Name"],
                "{path}"
            );
        }
        let source = format!(
            "(* ø *) {TYPES} PROGRAM Main VAR Sensors:DataArray; END_VAR Sensors[0].Enabled"
        );
        let range = definition(&source, source.chars().count(), Dialect::Portable).unwrap();
        assert_eq!(
            source
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect::<String>(),
            "Enabled"
        );
        assert!(references(&source, source.chars().count(), Dialect::Portable).is_empty());
    }
    #[test]
    fn invalid_unknown_out_of_bounds_and_complex_indices_do_not_offer_fields() {
        for path in [
            "Sensors[-2].",
            "Sensors[3].",
            "Sensors[unknown].",
            "Sensors[1+1].",
            "Sensors[0,1].",
            "Sensors[1 2].",
            "Sensors[0 (* comment *) 1].",
            "Sensors[0][1].",
            "Scalar[0].",
            "Sensors.",
        ] {
            let source = format!(
                "{TYPES} PROGRAM Main VAR Sensors:DataArray; Scalar:Data; i:INT; END_VAR {path}"
            );
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .is_empty(),
                "{path}"
            );
        }
    }
}

#[cfg(test)]
mod variable_array_index_tests {
    use crate::{complete, Dialect};
    const TYPES: &str = "TYPE Data:STRUCT Enabled:BOOL; END_STRUCT IndexType:DINT; END_TYPE";
    #[test]
    fn integer_struct_field_indices_preserve_member_and_value_types() {
        let types="TYPE Data:STRUCT Enabled:BOOL; END_STRUCT IndexType:DINT; IndexData:STRUCT Value:IndexType; END_STRUCT PlantType:STRUCT Index:IndexType; Nested:IndexData; END_STRUCT END_TYPE";
        for index in ["Plant.Index", "Plant.Nested.Value"] {
            let declarations=format!("{types} PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; Flags:ARRAY[0..2] OF BOOL; Plant:PlantType; END_VAR ");
            let source = format!("{declarations}Sensors[{index}].");
            assert!(complete(&source, source.len(), Dialect::Portable, false)
                .hints
                .iter()
                .any(|hint| hint.insert == "Enabled"));
            for tail in [
                format!("Flags[{index}] := "),
                format!("IF Flags[{index}] = "),
            ] {
                let source = format!("{declarations}{tail}");
                let hints =
                    crate::complete_in_context(&source, source.len(), Dialect::Portable, false, "")
                        .hints;
                assert!(hints.iter().any(|hint| hint.insert == "TRUE"), "{tail}");
            }
        }
    }
    #[test]
    fn invalid_struct_field_indices_do_not_infer_array_elements() {
        for (fields, index) in [
            ("Index:BOOL;", "Plant.Index"),
            ("Index:REAL;", "Plant.Index"),
            ("Index:BYTE;", "Plant.Index"),
            ("Index:INT; Index:DINT;", "Plant.Index"),
            ("Index:INT;", "Plant.Unknown"),
            ("Index:INT;", "Plant.Index+1"),
            ("Index:INT;", "Plant.Index()"),
            ("Index:INT;", "Unknown.Index"),
        ] {
            let source=format!("TYPE Data:STRUCT Enabled:BOOL; END_STRUCT PlantType:STRUCT {fields} END_STRUCT END_TYPE PROGRAM Main VAR Plant:PlantType; Sensors:ARRAY[0..2] OF Data; END_VAR Sensors[{index}].");
            assert!(
                complete(&source, source.len(), Dialect::Portable, false)
                    .hints
                    .is_empty(),
                "{fields} / {index}"
            );
        }
    }
    #[test]
    fn typed_local_integer_indices_follow_aliases_and_current_pou_scope() {
        for datatype in ["INT", "DINT", "UDINT", "IndexType"] {
            let source=format!("{TYPES} PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; i:{datatype}; END_VAR Sensors[i].");
            assert_eq!(
                complete(&source, source.chars().count(), Dialect::Portable, false).hints[0].label,
                "Enabled"
            );
        }
    }
    #[test]
    fn unknown_ambiguous_non_integer_and_complex_indices_offer_no_fields() {
        for declarations in [
            "i:BOOL;",
            "i:REAL;",
            "i:BYTE;",
            "i:INT; i:DINT;",
            "i:Unknown;",
            "",
        ] {
            let source=format!("{TYPES} PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; {declarations} END_VAR Sensors[i].");
            assert!(
                complete(&source, source.chars().count(), Dialect::Portable, false)
                    .hints
                    .is_empty(),
                "{declarations}"
            );
        }
        let source=format!("{TYPES} PROGRAM Other VAR i:INT; END_VAR END_PROGRAM PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; END_VAR Sensors[i].");
        assert!(
            complete(&source, source.chars().count(), Dialect::Portable, false)
                .hints
                .is_empty()
        );
        let source = format!(
            "{TYPES} PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; i:INT; END_VAR Sensors[i+1]."
        );
        assert!(
            complete(&source, source.chars().count(), Dialect::Portable, false)
                .hints
                .is_empty()
        );
    }
}
