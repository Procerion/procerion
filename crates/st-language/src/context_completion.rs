//! Advisory completion from current TYPE text, independent of successful body analysis.
use crate::{Completion, Dialect, Hint, Kind};

pub fn type_declarations(context: &str, dialect: Dialect) -> String {
    if context.len() > 1_000_000 {
        return String::new();
    }
    let mut start = None;
    let mut result = String::new();
    for token in crate::lex(context, dialect) {
        if token.kind != Kind::Keyword {
            continue;
        }
        let word = &context[token.bytes.clone()];
        if start.is_none()
            && (word.eq_ignore_ascii_case("TYPE") || word.eq_ignore_ascii_case("FUNCTION_BLOCK"))
        {
            start = Some((
                token.bytes.start,
                if word.eq_ignore_ascii_case("TYPE") {
                    "END_TYPE"
                } else {
                    "END_FUNCTION_BLOCK"
                },
            ));
        }
        if start.is_some_and(|(_, end)| word.eq_ignore_ascii_case(end)) {
            if let Some((start, _)) = start.take() {
                result.push_str(&context[start..token.bytes.end]);
                result.push('\n');
            }
        }
    }
    result
}

pub fn complete_in_context(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    explicit: bool,
    types: &str,
) -> Completion {
    let mut result = crate::complete(source, cursor, dialect, explicit);
    let byte = crate::char_to_byte(source, cursor);
    let tokens = crate::lex(source, dialect);
    if tokens.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return result;
    }
    if let Some(hints) =
        crate::named_completion::hints(source, cursor, dialect, types, &result.replace)
    {
        result.hints = hints;
        return result;
    }
    let combined = || format!("{source}\n{types}");
    let context_available = !types.is_empty() && types.len() <= 1_000_000;
    if result.hints.is_empty()
        && context_available
        && source[..result.replace.start].trim_end().ends_with('.')
    {
        // The edit cursor and replacement range stay in the original source; only
        // type lookup sees the appended declarations. No foreign navigation spans escape.
        result = crate::complete(&combined(), cursor, dialect, explicit);
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= result.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    if let Some(hints) = array_index_hints(
        source,
        cursor,
        dialect,
        types,
        &before,
        &source[result.replace.start..byte],
    ) {
        result.hints = hints;
        return result;
    }
    if let Some(datatype) = case_label_datatype(source, dialect, types, &before) {
        let prefix = source[result.replace.start..byte].to_ascii_uppercase();
        result.hints = case_enum_hints(
            source,
            cursor,
            dialect,
            types,
            &datatype,
            &prefix,
            &result.replace,
        );
        return result;
    }
    if let Some(datatype) =
        next_case_label_datatype(source, dialect, types, &before, result.replace.start)
    {
        let prefix = source[result.replace.start..byte].to_ascii_uppercase();
        let mut hints = case_enum_hints(
            source,
            cursor,
            dialect,
            types,
            &datatype,
            &prefix,
            &result.replace,
        );
        // A fresh line can also start another statement in the current branch.
        // Keep ordinary suggestions available rather than assuming a label.
        if !hints.is_empty() {
            for hint in result.hints {
                if !hints
                    .iter()
                    .any(|existing| existing.label.eq_ignore_ascii_case(&hint.label))
                {
                    hints.push(hint);
                }
            }
            result.hints = hints;
            return result;
        }
    }
    // BOOL suggestions lead, while numeric comparison operands remain available.
    if condition_operand(source, &before) {
        let prefix = source[result.replace.start..byte].to_ascii_uppercase();
        let mut hints = value_hints(source, cursor, dialect, "BOOL", &prefix, types);
        for hint in crate::complete(source, cursor, dialect, true).hints {
            if !hints
                .iter()
                .any(|existing| existing.label.eq_ignore_ascii_case(&hint.label))
            {
                hints.push(hint);
            }
        }
        result.hints = hints;
        return result;
    }
    let Some(datatype) = assignment_datatype(source, dialect, types, &before)
        .or_else(|| comparison_datatype(source, dialect, types, &before))
    else {
        return result;
    };
    let prefix = source[result.replace.start..byte].to_ascii_uppercase();
    result.hints = value_hints(source, cursor, dialect, &datatype, &prefix, types);
    result
}

/// Declared bounds at a simple ARRAY index editing position; no runtime evaluation.
pub fn array_index_bounds(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    types: &str,
) -> Option<crate::ArrayType> {
    if cursor > source.chars().count() {
        return None;
    }
    let completion = crate::complete(source, cursor, dialect, false);
    let byte = crate::char_to_byte(source, cursor);
    let tokens = crate::lex(source, dialect);
    if tokens.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= completion.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    array_index_from_before(source, dialect, types, &before)
}
fn array_index_from_before(
    source: &str,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
) -> Option<crate::ArrayType> {
    let last = before.last()?;
    let open = if &source[last.bytes.clone()] == "[" {
        before.len() - 1
    } else if &source[last.bytes.clone()] == "." {
        let open = before
            .iter()
            .rposition(|token| &source[token.bytes.clone()] == "[")?;
        let path = &before[open + 1..];
        if path.is_empty()
            || path.len() > 30
            || !path.len().is_multiple_of(2)
            || !path.iter().enumerate().all(|(index, token)| {
                if index % 2 == 0 {
                    token.kind == Kind::Identifier
                } else {
                    &source[token.bytes.clone()] == "."
                }
            })
        {
            return None;
        }
        open
    } else {
        return None;
    };
    let receiver = before.get(open.checked_sub(1)?)?;
    let datatype = target_datatype(source, dialect, types, receiver)?;
    let combined = if types.is_empty() || types.len() > 1_000_000 {
        source.to_owned()
    } else {
        format!("{source}\n{types}")
    };
    crate::members::source_array_type(&combined, dialect, &datatype)
}
fn array_index_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
    prefix: &str,
) -> Option<Vec<Hint>> {
    let array = array_index_from_before(source, dialect, types, before)?;
    if before
        .last()
        .is_some_and(|token| &source[token.bytes.clone()] == ".")
    {
        let types = if types.len() <= 1_000_000 { types } else { "" };
        let combined = format!("{source}\n{types}");
        let completion = crate::complete(&combined, cursor, dialect, false);
        let datatypes = crate::members::completion_datatypes(&combined, cursor, dialect);
        let aliases = crate::TypeAliases::new(source, types, dialect);
        let hints = completion
            .hints
            .into_iter()
            .filter_map(|mut hint| {
                let (_, datatype) = datatypes
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&hint.insert))?;
                let datatype = aliases.elementary(datatype)?;
                if !matches!(
                    datatype.as_str(),
                    "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
                ) {
                    return None;
                }
                hint.detail.push_str(&format!(
                    " · array index {}..{} · runtime value not checked",
                    array.lower, array.upper
                ));
                Some(hint)
            })
            .collect();
        return Some(hints);
    }
    let prefix = prefix.to_ascii_uppercase();
    let mut hints = Vec::new();
    for (value, label) in [(array.lower, "Lower bound"), (array.upper, "Upper bound")] {
        let insert = value.to_string();
        if insert.starts_with(&prefix) && !hints.iter().any(|h: &Hint| h.insert == insert) {
            hints.push(Hint {
                label: insert.clone(),
                insert,
                detail: format!(
                    "{label} · array index {}..{} · source declaration",
                    array.lower, array.upper
                ),
            });
        }
    }
    let aliases = crate::TypeAliases::new(source, types, dialect);
    let locals = crate::local_variable_info(source, cursor, dialect);
    let mut counts = std::collections::BTreeMap::new();
    for local in &locals {
        *counts
            .entry(local.name.to_ascii_uppercase())
            .or_insert(0usize) += 1;
    }
    for local in locals {
        if counts[&local.name.to_ascii_uppercase()] != 1
            || !local.name.to_ascii_uppercase().starts_with(&prefix)
        {
            continue;
        }
        let Some(datatype) = aliases.elementary(&local.declared_type) else {
            continue;
        };
        if !matches!(
            datatype.as_str(),
            "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
        ) {
            continue;
        }
        hints.push(Hint {
            label: local.name.clone(),
            insert: local.name,
            detail: format!(
                "{datatype} · array index {}..{} · runtime value not checked",
                array.lower, array.upper
            ),
        });
    }
    Some(hints)
}

/// Declared selector type at a CASE label editing position; no expression evaluation.
pub fn expected_case_datatype(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    types: &str,
) -> Option<String> {
    if cursor > source.chars().count() {
        return None;
    }
    let completion = crate::complete(source, cursor, dialect, false);
    let byte = crate::char_to_byte(source, cursor);
    let tokens = crate::lex(source, dialect);
    if tokens.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= completion.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    case_label_datatype(source, dialect, types, &before).or_else(|| {
        next_case_label_datatype(source, dialect, types, &before, completion.replace.start)
    })
}

/// Expected type after an assignment or a comparison with a known source operand.
/// No type is inferred for an arbitrary expression or a condition operand.
pub fn expected_value_datatype(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    types: &str,
) -> Option<String> {
    let result = crate::complete(source, cursor, dialect, true);
    let byte = crate::char_to_byte(source, cursor);
    let tokens = crate::lex(source, dialect);
    if tokens.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    if let Some(datatype) =
        crate::named_completion::expected_datatype(source, cursor, dialect, types, &result.replace)
    {
        return Some(datatype);
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= result.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    assignment_datatype(source, dialect, types, &before)
        .or_else(|| comparison_datatype(source, dialect, types, &before))
}

// Inspect the whole active CASE so later branches count too. The label under
// the caret is excluded, allowing an existing label to be edited in place.
fn case_enum_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    types: &str,
    datatype: &str,
    prefix: &str,
    replacement: &std::ops::Range<usize>,
) -> Vec<Hint> {
    let used = used_case_labels(source, dialect, replacement);
    crate::enum_completion::hints(source, cursor, dialect, types, datatype, prefix)
        .into_iter()
        .filter(|hint| !used.contains(&hint.insert.to_ascii_uppercase()))
        .collect()
}

fn used_case_labels(
    source: &str,
    dialect: Dialect,
    replacement: &std::ops::Range<usize>,
) -> std::collections::HashSet<String> {
    let tokens: Vec<_> = crate::lex(source, dialect)
        .into_iter()
        .filter(|token| !matches!(token.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let word = |index: usize| source[tokens[index].bytes.clone()].to_ascii_uppercase();
    let mut cases = Vec::new();
    for (index, token) in tokens
        .iter()
        .enumerate()
        .take_while(|(_, token)| token.bytes.end <= replacement.start)
    {
        match source[token.bytes.clone()].to_ascii_uppercase().as_str() {
            "CASE" => cases.push(index),
            "END_CASE" => {
                cases.pop();
            }
            _ => {}
        }
    }
    let mut used = std::collections::HashSet::new();
    let Some(start) = cases.last() else {
        return used;
    };
    let Some(of) = (*start + 1..tokens.len()).find(|&index| word(index) == "OF") else {
        return used;
    };
    let mut blocks = Vec::new();
    let mut candidate = Some(Vec::<usize>::new());
    for index in of + 1..tokens.len() {
        let text = word(index);
        match text.as_str() {
            "IF" => {
                blocks.push("END_IF");
                candidate = None;
            }
            "FOR" => {
                blocks.push("END_FOR");
                candidate = None;
            }
            "WHILE" => {
                blocks.push("END_WHILE");
                candidate = None;
            }
            "REPEAT" => {
                blocks.push("END_REPEAT");
                candidate = None;
            }
            "CASE" => {
                blocks.push("END_CASE");
                candidate = None;
            }
            "END_IF" | "END_FOR" | "END_WHILE" | "END_REPEAT" | "END_CASE" => {
                if blocks.pop() != Some(text.as_str()) {
                    break;
                }
            }
            "ELSE" if blocks.is_empty() => break,
            ";" if blocks.is_empty() => candidate = Some(Vec::new()),
            _ if blocks.is_empty() => {
                if let Some(labels) = &mut candidate {
                    if text == ":" || text == "," {
                        let is_label =
                            labels.len() == 1 && tokens[labels[0]].kind == Kind::Identifier;
                        let assignment = text == ":"
                            && tokens
                                .get(index + 1)
                                .is_some_and(|t| &source[t.bytes.clone()] == "=");
                        if is_label && !assignment {
                            let token = &tokens[labels[0]];
                            if !(token.bytes.start < replacement.end
                                && replacement.start < token.bytes.end)
                            {
                                used.insert(source[token.bytes.clone()].to_ascii_uppercase());
                            }
                        }
                        if text == "," && is_label {
                            labels.clear();
                        } else {
                            candidate = None;
                        }
                    } else {
                        labels.push(index);
                    }
                }
            }
            _ => {}
        }
    }
    used
}

// Only unambiguous label positions: OF and a comma-separated label list.
// Once a colon starts a branch, ordinary expression completion takes over.
fn case_label_datatype(
    source: &str,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
) -> Option<String> {
    let mut cases = Vec::new();
    for (index, token) in before.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        if text.eq_ignore_ascii_case("CASE") {
            cases.push(index);
        } else if text.eq_ignore_ascii_case("END_CASE") {
            cases.pop();
        }
    }
    let start = *cases.last()?;
    let tail = &before[start + 1..];
    let of = tail
        .iter()
        .position(|token| source[token.bytes.clone()].eq_ignore_ascii_case("OF"))?;
    let selector = &tail[..of];
    // Require one complete named/indexed path; never infer a compound selector.
    let last = selector.len().checked_sub(1)?;
    if crate::member_path_start(source, selector, last)? != 0 {
        return None;
    }
    let labels = &tail[of + 1..];
    if !labels.is_empty()
        && (!labels.len().is_multiple_of(2)
            || !labels.iter().enumerate().all(|(i, token)| {
                if i % 2 == 0 {
                    token.kind == Kind::Identifier
                } else {
                    &source[token.bytes.clone()] == ","
                }
            }))
    {
        return None;
    }
    target_datatype(source, dialect, types, selector.last()?)
}

fn next_case_label_datatype(
    source: &str,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
    replacement: usize,
) -> Option<String> {
    let word = |index: usize| source[before[index].bytes.clone()].to_ascii_uppercase();
    let mut cases = Vec::new();
    for index in 0..before.len() {
        match word(index).as_str() {
            "CASE" => cases.push(index),
            "END_CASE" => {
                cases.pop();
            }
            _ => {}
        }
    }
    let start = *cases.last()?;
    let of = (start + 1..before.len()).find(|&index| word(index) == "OF")?;
    let mut blocks = Vec::new();
    let mut boundary = None;
    for index in of + 1..before.len() {
        let text = word(index);
        match text.as_str() {
            "IF" => blocks.push("END_IF"),
            "FOR" => blocks.push("END_FOR"),
            "WHILE" => blocks.push("END_WHILE"),
            "REPEAT" => blocks.push("END_REPEAT"),
            "CASE" => blocks.push("END_CASE"),
            "END_IF" | "END_FOR" | "END_WHILE" | "END_REPEAT" | "END_CASE" => {
                if blocks.pop()? != text {
                    return None;
                }
            }
            "ELSE" if blocks.is_empty() => return None,
            ";" if blocks.is_empty() => boundary = Some(index),
            _ => {}
        }
    }
    if !blocks.is_empty() {
        return None;
    }
    let boundary = boundary?;
    let label_start = before
        .get(boundary + 1)
        .map_or(replacement, |token| token.bytes.start);
    let gap = &source[before[boundary].bytes.end..label_start];
    if !gap.contains('\n') {
        return None;
    }
    let mut label_context = before[..=of].to_vec();
    label_context.extend_from_slice(&before[boundary + 1..]);
    case_label_datatype(source, dialect, types, &label_context)
}

fn assignment_datatype(
    source: &str,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
) -> Option<String> {
    let operator = before.len().checked_sub(2)?;
    if &source[before[operator].bytes.clone()] != ":"
        || &source[before[operator + 1].bytes.clone()] != "="
    {
        return None;
    }
    if let Some(datatype) = declaration_datatype(source, &before[..operator]) {
        return datatype;
    }
    let target = operator.checked_sub(1).map(|index| before[index])?;
    target_datatype(source, dialect, types, target)
}

fn target_datatype(
    source: &str,
    dialect: Dialect,
    types: &str,
    target: &crate::Token,
) -> Option<String> {
    let context_available = !types.is_empty() && types.len() <= 1_000_000;
    let combined = || format!("{source}\n{types}");
    let indexed = &source[target.bytes.clone()] == "]";
    if target.kind != Kind::Identifier && !indexed {
        return None;
    }
    let target_cursor = source[..target.bytes.end].chars().count();
    let lookup = |text: &str| {
        if indexed {
            return crate::members::indexed_datatype(text, target_cursor, dialect);
        }
        crate::members::member_datatype(text, target_cursor, dialect).or_else(|| {
            crate::symbol_info(text, target_cursor, dialect).map(|info| info.declared_type)
        })
    };
    lookup(source).or_else(|| context_available.then(|| lookup(&combined())).flatten())
}

fn comparison_datatype(
    source: &str,
    dialect: Dialect,
    types: &str,
    before: &[&crate::Token],
) -> Option<String> {
    let text = |index: usize| &source[before[index].bytes.clone()];
    let mut operator = before.len().checked_sub(1)?;
    let last = text(operator);
    let previous = operator.checked_sub(1).map(text);
    if matches!((previous, last), (Some(":" | "="), "=") | (Some("="), ">")) {
        return None;
    }
    if matches!((previous, last), (Some("<"), ">" | "=") | (Some(">"), "=")) {
        operator -= 1;
    } else if !matches!(last, "=" | "<>" | "<" | "<=" | ">" | ">=") {
        return None;
    }
    let target = operator.checked_sub(1)?;
    let root = crate::member_path_start(source, before, target)?;
    if root.checked_sub(1).is_some_and(|index| {
        matches!(
            text(index).to_ascii_uppercase().as_str(),
            "+" | "-" | "*" | "/" | "MOD"
        )
    }) {
        return None;
    }
    target_datatype(source, dialect, types, before[target])
}

// Some(None) means a declaration was recognized but its type is unsupported.
fn declaration_datatype(source: &str, tokens: &[&crate::Token]) -> Option<Option<String>> {
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let mut active = false;
    let mut start = 0;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind == Kind::Keyword {
            match text(index).to_ascii_uppercase().as_str() {
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "VAR_GLOBAL"
                | "VAR_EXTERNAL" => {
                    active = true;
                    start = index + 1;
                }
                "END_VAR" | "PROGRAM" | "END_PROGRAM" | "FUNCTION" | "END_FUNCTION"
                | "FUNCTION_BLOCK" | "END_FUNCTION_BLOCK" => active = false,
                _ => {}
            }
        }
        if active && text(index) == ";" {
            start = index + 1;
        }
    }
    if !active {
        return None;
    }
    while start < tokens.len()
        && ["CONSTANT", "RETAIN", "NON_RETAIN"]
            .iter()
            .any(|word| text(start).eq_ignore_ascii_case(word))
    {
        start += 1;
    }
    let Some(colon) = (start..tokens.len()).find(|index| text(*index) == ":") else {
        return Some(None);
    };
    if tokens[start].kind != Kind::Identifier {
        return Some(None);
    }
    let names = &tokens[start..colon];
    let invalid_names = names.len().is_multiple_of(2)
        || names.iter().enumerate().any(|(index, token)| {
            if index.is_multiple_of(2) {
                token.kind != Kind::Identifier
            } else {
                &source[token.bytes.clone()] != ","
            }
        });
    if names.len() > 1
        && !source[names[1].bytes.clone()].eq_ignore_ascii_case("AT")
        && invalid_names
    {
        return Some(None);
    }
    let datatype = match &tokens[colon + 1..] {
        [name] if matches!(name.kind, Kind::Identifier | Kind::Type) => {
            Some(source[name.bytes.clone()].to_owned())
        }
        [name, open, size, close]
            if ["STRING", "WSTRING"]
                .iter()
                .any(|word| source[name.bytes.clone()].eq_ignore_ascii_case(word))
                && &source[open.bytes.clone()] == "["
                && size.kind == Kind::Number
                && source[size.bytes.clone()]
                    .chars()
                    .all(|ch| ch.is_ascii_digit())
                && &source[close.bytes.clone()] == "]" =>
        {
            Some(format!(
                "{}[{}]",
                &source[name.bytes.clone()],
                &source[size.bytes.clone()]
            ))
        }
        _ => None,
    };
    Some(datatype)
}

// Track the unfinished condition while excluding argument lists and subscripts.
// This is advisory ranking, not inference of the type of the complete expression.
fn condition_operand(source: &str, tokens: &[&crate::Token]) -> bool {
    let mut active = false;
    let mut nesting = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        let word = source[token.bytes.clone()].to_ascii_uppercase();
        match word.as_str() {
            "IF" | "ELSIF" | "WHILE" | "UNTIL" if token.kind == Kind::Keyword => {
                active = true;
                nesting.clear();
            }
            ";" | "THEN" | "DO" | "ELSE" | "END_IF" | "END_WHILE" | "END_REPEAT"
            | "END_PROGRAM" | "END_FUNCTION" | "END_FUNCTION_BLOCK" | "END_VAR" => {
                active = false;
                nesting.clear();
            }
            "(" | "[" => {
                let call = word == "["
                    || index.checked_sub(1).is_some_and(|previous| {
                        let previous = tokens[previous];
                        previous.kind == Kind::Identifier
                            || matches!(&source[previous.bytes.clone()], ")" | "]")
                    });
                nesting.push(call);
            }
            ")" | "]" => {
                nesting.pop();
            }
            _ => {}
        }
    }
    active
        && !nesting.contains(&true)
        && tokens.last().is_some_and(|token| {
            let word = source[token.bytes.clone()].to_ascii_uppercase();
            matches!(
                word.as_str(),
                "IF" | "ELSIF" | "WHILE" | "UNTIL" | "NOT" | "AND" | "OR" | "XOR" | "("
            )
        })
}

/// Advisory values for a type established by the caller's source or analysis context.
pub fn typed_value_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    datatype: &str,
    prefix: &str,
    context: &str,
) -> Vec<Hint> {
    value_hints(source, cursor, dialect, datatype, prefix, context)
}

pub(super) fn value_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    datatype: &str,
    prefix: &str,
    context: &str,
) -> Vec<Hint> {
    let aliases = crate::TypeAliases::new(source, context, dialect);
    let canonical = |text: &str| {
        if let Some(resolved) = aliases.resolved_name(text) {
            return resolved;
        }
        text.chars()
            .filter(|ch| !ch.is_whitespace())
            .collect::<String>()
            .to_ascii_uppercase()
    };
    let expected = canonical(datatype);
    let prefix = prefix.to_ascii_uppercase();
    let locals = crate::local_variable_info(source, cursor, dialect);
    let mut names = std::collections::BTreeMap::<String, (usize, bool)>::new();
    for local in &locals {
        let item = names.entry(local.name.to_ascii_uppercase()).or_default();
        item.0 += 1;
        item.1 = canonical(&local.declared_type) == expected;
    }
    let mut hints = literal_hints(
        &aliases
            .elementary(datatype)
            .unwrap_or_else(|| datatype.to_owned()),
        &prefix,
    );
    if aliases.elementary(datatype).is_none() {
        hints.extend(crate::enum_completion::hints(
            source, cursor, dialect, context, datatype, &prefix,
        ));
    }
    for local in &locals {
        if local.name.to_ascii_uppercase().starts_with(&prefix)
            && names[&local.name.to_ascii_uppercase()] == (1, true)
        {
            hints.push(Hint {
                label: local.name.clone(),
                insert: local.name.clone(),
                detail: format!(
                    "{} · matching local variable · {}",
                    local.declared_type, local.section
                ),
            });
        }
    }
    // Direct members are expressions too. Resolve each declared receiver type
    // once, and expose only STRUCT fields and FB outputs as value candidates.
    if context.len() <= 1_000_000 {
        let combined = format!("{source}\n{context}");
        let tokens = crate::lex(&combined, dialect);
        let mut cache = std::collections::BTreeMap::new();
        for local in locals.iter().take(128) {
            if names[&local.name.to_ascii_uppercase()].0 != 1 {
                continue;
            }
            let fields = cache
                .entry(canonical(&local.declared_type))
                .or_insert_with(|| {
                    let Some((ty, fields)) =
                        crate::members::resolve_type(&combined, &tokens, &local.declared_type)
                    else {
                        return Vec::new();
                    };
                    if let Some(fields) = fields {
                        fields
                            .into_iter()
                            .filter(|field| {
                                matches!(field.section.as_str(), "STRUCT" | "VAR_OUTPUT")
                            })
                            .map(|field| {
                                (
                                    combined[field.bytes].to_owned(),
                                    field.detail,
                                    field.section,
                                )
                            })
                            .collect()
                    } else {
                        crate::members::standard_ports(&ty)
                            .unwrap_or_default()
                            .iter()
                            .filter(|(_, _, direction)| *direction == "output")
                            .map(|(name, datatype, _)| {
                                (
                                    (*name).to_owned(),
                                    (*datatype).to_owned(),
                                    "standard-library hint; availability not verified".to_owned(),
                                )
                            })
                            .collect()
                    }
                });
            for (name, datatype, origin) in fields.iter().take(128) {
                let expression = format!("{}.{name}", local.name);
                if canonical(datatype) == expected
                    && expression.to_ascii_uppercase().starts_with(&prefix)
                {
                    hints.push(Hint {
                        label: expression.clone(),
                        insert: expression,
                        detail: format!("{datatype} · member value · {origin}"),
                    });
                }
                if hints.len() >= 512 {
                    break;
                }
            }
            if hints.len() >= 512 {
                break;
            }
        }
    }
    // Preserve ordinary keyword/function hints, but remove local variables whose
    // declared type differs from the expected target. No implicit casts inferred.
    for hint in crate::complete(source, cursor, dialect, false).hints {
        if names
            .get(&hint.label.to_ascii_uppercase())
            .is_some_and(|item| *item != (1, true))
        {
            continue;
        }
        if !hints
            .iter()
            .any(|existing| existing.label.eq_ignore_ascii_case(&hint.label))
        {
            hints.push(hint);
        }
    }
    hints
}
pub(super) fn literal_hints(datatype: &str, prefix: &str) -> Vec<Hint> {
    let datatype = datatype.trim().to_ascii_uppercase();
    let values: &[&str] = if datatype == "BOOL" {
        &["TRUE", "FALSE"]
    } else if datatype == "TIME" {
        &["T#0ms"]
    } else if matches!(
        datatype.as_str(),
        "SINT"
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
    ) {
        &["0"]
    } else if matches!(datatype.as_str(), "REAL" | "LREAL") {
        &["0.0"]
    } else if datatype == "STRING"
        || datatype.starts_with("STRING ")
        || datatype.starts_with("STRING[")
        || datatype.starts_with("STRING(")
    {
        &["''"]
    } else if datatype == "WSTRING"
        || datatype.starts_with("WSTRING ")
        || datatype.starts_with("WSTRING[")
        || datatype.starts_with("WSTRING(")
    {
        &["\"\""]
    } else {
        &[]
    };
    values
        .iter()
        .filter(|value| value.starts_with(&prefix.to_ascii_uppercase()))
        .map(|value| Hint {
            label: (*value).into(),
            insert: (*value).into(),
            detail: format!("{datatype} literal · assignment target type · source declaration"),
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn large_index_member_completion_preserves_filtering_and_original_ranges() {
        let declarations = (0..2000)
            .map(|index| format!("Signal{index:04}:BOOL;\n"))
            .collect::<String>();
        let fields = (0..200)
            .map(|index| format!("Flag{index:03}:BOOL;\n"))
            .collect::<String>();
        let types =
            format!("TYPE TIndex:DINT; TPlant:STRUCT {fields} Index:TIndex; END_STRUCT END_TYPE");
        let source=format!("(* Måling 😀 *) PROGRAM Main\nVAR\n{declarations}Flags:ARRAY[0..7] OF BOOL; Plant:TPlant; END_VAR\nFlags[Plant.In");
        let start = std::time::Instant::now();
        let completion = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            &types,
        );
        eprintln!(
            "large index completion: {} source bytes, 2000 locals, 201 fields, {:?}",
            source.len(),
            start.elapsed()
        );
        assert_eq!(completion.hints.len(), 1);
        assert_eq!(completion.hints[0].insert, "Index");
        assert_eq!(&source[completion.replace], "In");
        let source = source.strip_suffix("In").unwrap();
        let completion = complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            &types,
        );
        assert_eq!(completion.hints.len(), 1);
        assert_eq!(completion.hints[0].insert, "Index");
        assert!(completion.hints[0].detail.contains("array index 0..7"));
    }
    #[test]
    fn index_member_datatypes_preserve_unicode_prefixes_and_aliases() {
        let types =
            "TYPE TIndex:DINT; TPlant:STRUCT Index:TIndex; Enabled:BOOL; END_STRUCT END_TYPE";
        for prefix in ["", "In"] {
            let source=format!("(* Måling 😀 *) PROGRAM Main VAR Flags:ARRAY[0..7] OF BOOL; Plant:TPlant; END_VAR Flags[Plant.{prefix}");
            let completion = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            );
            assert_eq!(completion.hints.len(), 1);
            assert_eq!(completion.hints[0].insert, "Index");
            assert_eq!(&source[completion.replace.clone()], prefix);
        }
    }
    #[test]
    fn array_index_member_hints_filter_non_integer_fields_and_keep_empty_results() {
        let types="TYPE TPlant:STRUCT Index:INT; Limit:DINT; Enabled:BOOL; Pressure:REAL; END_STRUCT END_TYPE";
        let body = "PROGRAM Main VAR Flags:ARRAY[0..7] OF BOOL; Plant:TPlant; END_VAR Flags[Plant.";
        for (suffix, expected) in [
            ("", vec!["Index", "Limit"]),
            ("In", vec!["Index"]),
            ("En", vec![]),
        ] {
            let source = format!("{body}{suffix}");
            let hints =
                complete_in_context(&source, source.len(), Dialect::Portable, false, types).hints;
            let labels: Vec<_> = hints.iter().map(|hint| hint.insert.as_str()).collect();
            assert_eq!(labels, expected, "{suffix}");
            assert!(array_index_bounds(&source, source.len(), Dialect::Portable, types).is_some());
        }
        let source = body.replace("Flags[Plant.", "Plant.");
        assert!(
            complete_in_context(&source, source.len(), Dialect::Portable, false, types)
                .hints
                .iter()
                .any(|hint| hint.insert == "Enabled")
        );
    }
    #[test]
    fn array_index_hints_show_bounds_and_unique_integer_variables() {
        let types="TYPE TIndex:INT; TFlags:ARRAY[-2..7] OF BOOL; TRecord:STRUCT Flags:TFlags; END_STRUCT END_TYPE";
        let declarations="PROGRAM Main VAR Flags:TFlags; Record:TRecord; i:TIndex; Count:UDINT; Flag:BOOL; Pressure:REAL; END_VAR ";
        for target in ["Flags[", "Record.Flags["] {
            let source = format!("{declarations}{target}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            for value in ["-2", "7", "i", "Count"] {
                assert!(hints.iter().any(|h| h.insert == value), "{target} {value}");
            }
            for value in ["Flag", "Pressure"] {
                assert!(!hints.iter().any(|h| h.insert == value));
            }
            assert!(hints.iter().all(|h| h.detail.contains("array index -2..7")));
        }
        let source = format!("{declarations}Flags[Co");
        let result = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            types,
        );
        assert_eq!(result.hints.len(), 1);
        assert_eq!(result.hints[0].insert, "Count");
        assert_eq!(&source[result.replace], "Co");
        let source = "PROGRAM Main VAR Single:ARRAY[3..3] OF BOOL; END_VAR Single[";
        assert_eq!(
            complete_in_context(source, source.len(), Dialect::Portable, false, "")
                .hints
                .iter()
                .filter(|h| h.insert == "3")
                .count(),
            1
        );
        for suffix in ["Unknown[", "Flag[", "Flags[i+", "Flags[0,"] {
            let source = format!("{declarations}{suffix}");
            assert!(
                !complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    types
                )
                .hints
                .iter()
                .any(|h| h.detail.contains("array index")),
                "{suffix}"
            );
        }
    }
    #[test]
    fn enum_array_case_labels_filter_used_members_and_reject_bad_selectors() {
        let types="TYPE TMode:(Mode_Idle:=-5,Mode_Run:=10,Mode_Fault:=20); TModes:ARRAY[0..2] OF TMode; TRecord:STRUCT Modes:TModes; END_STRUCT END_TYPE";
        let declarations =
            "PROGRAM Main VAR Modes:TModes; Record:TRecord; i:INT; Flag:BOOL; END_VAR ";
        for selector in ["Modes[0]", "Modes[i]", "Record.Modes[2]"] {
            let source = format!("{declarations}CASE {selector} OF Mode_");
            assert_eq!(
                expected_case_datatype(&source, source.chars().count(), Dialect::Portable, types)
                    .as_deref(),
                Some("TMODE")
            );
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            for name in ["Mode_Idle", "Mode_Run", "Mode_Fault"] {
                assert!(hints.iter().any(|h| h.insert == name), "{selector}: {name}");
            }
            let source = format!("{declarations}CASE {selector} OF Mode_Idle: Flag:=FALSE;\nMode_");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert!(!hints.iter().any(|h| h.insert == "Mode_Idle"));
            assert!(hints.iter().any(|h| h.insert == "Mode_Run"));
            let source = format!("{declarations}CASE {selector} OF Mode_Idle, Mode_");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert!(!hints.iter().any(|h| h.insert == "Mode_Idle"));
            assert!(hints.iter().any(|h| h.insert == "Mode_Fault"));
        }
        for selector in [
            "Modes[3]",
            "Modes[i+1]",
            "Modes[Unknown]",
            "Modes[0]+1",
            "1+Modes[0]",
            "Call(Modes[0])",
            "Modes[0,1]",
        ] {
            let source = format!("{declarations}CASE {selector} OF Mode_");
            assert!(
                !complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    types
                )
                .hints
                .iter()
                .any(|h| h.detail.contains("enum value")),
                "{selector}"
            );
        }
    }
    #[test]
    fn enum_array_values_preserve_declared_names_and_respect_ambiguity() {
        let context="TYPE TMode:(Mode_Idle:=-5,Mode_Run:=10,Mode_Fault:=20); ModeAlias:TMode; TModes:ARRAY[0..2] OF ModeAlias; TRecord:STRUCT Modes:TModes; END_STRUCT END_TYPE";
        let declarations = "PROGRAM Main VAR Modes:TModes; Record:TRecord; i:INT; END_VAR ";
        for target in ["Modes[0]", "Modes[i]", "Record.Modes[2]"] {
            for operator in [":=", "=", "<>", "<", ">", "<=", ">="] {
                let source = format!("{declarations}{target} {operator} Mode_");
                let result = complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    context,
                );
                for name in ["Mode_Idle", "Mode_Run", "Mode_Fault"] {
                    assert!(
                        result.hints.iter().any(|hint| hint.insert == name),
                        "{target} {operator}: {name}"
                    );
                }
                assert_eq!(&source[result.replace], "Mode_");
                assert!(!result.hints.iter().any(|hint| hint.insert == "0"));
            }
        }
        for context in [
            "TYPE TMode:(Mode_Idle,Mode_Idle); TModes:ARRAY[0..2] OF TMode; END_TYPE",
            "TYPE TMode:(Mode_Idle); TMode:(Mode_Run); TModes:ARRAY[0..2] OF TMode; END_TYPE",
            "TYPE TMode:(Mode_Idle:=Unknown); TModes:ARRAY[0..2] OF TMode; END_TYPE",
        ] {
            let source = format!("{declarations}Modes[0] := Mode_");
            assert!(!complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context
            )
            .hints
            .iter()
            .any(|hint| hint.detail.contains("enum value")));
        }
        let source = "PROGRAM Main VAR Modes:TModes; Mode_Run:BOOL; END_VAR Modes[0] := Mode_";
        assert!(!complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            context
        )
        .hints
        .iter()
        .any(|hint| hint.insert == "Mode_Run" && hint.detail.contains("enum value")));
    }
    #[test]
    fn indexed_comparisons_use_element_types_and_reject_compound_operands() {
        let context="TYPE TFlags:ARRAY[-2..2] OF BOOL; TRecord:STRUCT Flags:TFlags; Names:ARRAY[0..2] OF STRING(80); END_STRUCT END_TYPE";
        let declarations="PROGRAM Main VAR Flags:TFlags; Counts:ARRAY[0..2] OF DINT; Wide:ARRAY[0..2] OF WSTRING(40); Record:TRecord; i:INT; END_VAR ";
        for (left, quote) in [
            ("Flags[0]", "TRUE"),
            ("Flags[i]", "FALSE"),
            ("Record.Flags[-2]", "TRUE"),
            ("Counts[1]", "0"),
            ("Record.Names[0]", "''"),
            ("Wide[0]", "\"\""),
        ] {
            for operator in ["=", "<>", "<", ">", "<=", ">="] {
                let source = format!("{declarations}IF {left} {operator} ");
                assert!(
                    expected_value_datatype(
                        &source,
                        source.chars().count(),
                        Dialect::Portable,
                        context
                    )
                    .is_some(),
                    "{left} {operator}"
                );
                let hints = complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    context,
                )
                .hints;
                assert!(
                    hints.iter().any(|hint| hint.insert == quote),
                    "{left} {operator}"
                );
            }
        }
        for left in [
            "Flags[3]",
            "Flags[i+1]",
            "Flags[Unknown]",
            "1 + Counts[0]",
            "Counts[0] * Counts[1]",
            "Record.Names[-1]",
            "Counts[0,1]",
        ] {
            let source = format!("{declarations}IF {left} = ");
            assert!(
                expected_value_datatype(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    context
                )
                .is_none(),
                "{left}"
            );
        }
    }
    #[test]
    fn indexed_array_assignments_offer_element_literals_without_guessing_indices() {
        let context="TYPE TLabel:STRING(80); TFlags:ARRAY[-2..2] OF BOOL; TRecord:STRUCT Flags:TFlags; Labels:ARRAY[0..2] OF STRING(80); Wide:ARRAY[0..2] OF WSTRING(40); END_STRUCT END_TYPE";
        let declarations="PROGRAM Main VAR Flags:TFlags; Record:TRecord; Names:ARRAY[0..2] OF TLabel; i:INT; END_VAR ";
        for (target, quote) in [
            ("Flags[0]", "TRUE"),
            ("Flags[-2]", "FALSE"),
            ("Flags[i]", "TRUE"),
            ("Record.Flags[2]", "TRUE"),
            ("Record.Labels[0]", "''"),
            ("Record.Wide[0]", "\"\""),
            ("Names[1]", "''"),
        ] {
            let source = format!("{declarations}{target} := ");
            let datatype = expected_value_datatype(
                &source,
                source.chars().count(),
                Dialect::Portable,
                context,
            );
            assert!(datatype.is_some(), "{target}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context,
            )
            .hints;
            assert!(hints.iter().any(|h| h.insert == quote), "{target}");
        }
        for target in [
            "Flags[3]",
            "Flags[i+1]",
            "Flags[Unknown]",
            "Flags[TRUE]",
            "Record.Labels[-1]",
            "Flags[0,1]",
        ] {
            let source = format!("{declarations}{target} := ");
            assert!(
                expected_value_datatype(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    context
                )
                .is_none(),
                "{target}"
            );
        }
        for element in ["STRING(80)", "WSTRING(40)"] {
            assert!(crate::ArrayType::parse(&format!("ARRAY[0..2] OF {element}")).is_some());
        }
        assert!(crate::ArrayType::parse("ARRAY[0..2] OF STR ING(80)").is_none());
    }
    #[test]
    fn bounded_text_aliases_and_fields_offer_the_correct_quote_literal() {
        let types="TYPE TLabel:STRING(80); TWide:WSTRING(40); Chain:TLabel; TRecord:STRUCT Name:TLabel; Wide:TWide; END_STRUCT END_TYPE";
        for (declaration, suffix, quote) in [
            ("Text:STRING(80);", "Text := ", "''"),
            ("Text:WSTRING(40);", "Text := ", "\"\""),
            ("Text:Chain;", "Text := ", "''"),
            ("Record:TRecord;", "Record.Name := ", "''"),
            ("Record:TRecord;", "Record.Wide := ", "\"\""),
        ] {
            let source = format!("PROGRAM Main VAR {declaration} END_VAR {suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert!(
                hints.iter().any(|hint| hint.insert == quote),
                "{source}: {:?}",
                hints.iter().map(|h| &h.insert).collect::<Vec<_>>()
            );
        }
        assert_eq!(literal_hints("STRING(80)", "")[0].insert, "''");
        assert_eq!(literal_hints("WSTRING(40)", "")[0].insert, "\"\"");
    }
    #[test]
    fn condition_starts_rank_bool_values_but_keep_comparison_operands() {
        for start in ["IF ", "ELSIF NOT ", "WHILE (", "UNTIL NOT (("] {
            let source = format!("PROGRAM Main VAR Count:INT; Enabled:BOOL; END_VAR {start}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                "",
            )
            .hints;
            assert_eq!(hints[0].insert, "TRUE", "{start}");
            assert_eq!(hints[1].insert, "FALSE", "{start}");
            let enabled = hints
                .iter()
                .position(|hint| hint.insert == "Enabled")
                .unwrap();
            let count = hints
                .iter()
                .position(|hint| hint.insert == "Count")
                .unwrap();
            assert!(enabled < count, "{start}");
        }
        let source = "PROGRAM Main VAR Count:INT; Enabled:BOOL; END_VAR IF (* test *) En";
        let result =
            complete_in_context(source, source.chars().count(), Dialect::Portable, false, "");
        assert_eq!(result.hints[0].insert, "Enabled");
        assert_eq!(&source[result.replace], "En");
    }
    #[test]
    fn condition_hints_do_not_escape_into_bodies_or_unknown_calls() {
        for suffix in [
            "IF TRUE THEN ",
            "WHILE TRUE DO ",
            "IF Unknown(",
            "IF Enabled; ",
        ] {
            let source = format!("PROGRAM Main VAR Count:INT; Enabled:BOOL; END_VAR {suffix}");
            let actual = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                "",
            );
            let ordinary =
                crate::complete(&source, source.chars().count(), Dialect::Portable, false);
            assert_eq!(
                actual.hints.iter().map(|h| &h.insert).collect::<Vec<_>>(),
                ordinary.hints.iter().map(|h| &h.insert).collect::<Vec<_>>(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn compound_conditions_rank_bool_values_without_hiding_bitwise_operands() {
        for suffix in [
            "IF Enabled AND ",
            "ELSIF Count > 0 OR NOT (",
            "WHILE (Enabled OR Alarm) AND (",
            "UNTIL Enabled XOR ",
            "IF Check(Count) AND ",
        ] {
            let source =
                format!("PROGRAM Main VAR Enabled:BOOL; Alarm:BOOL; Count:INT; END_VAR {suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                "",
            )
            .hints;
            assert_eq!(hints[0].insert, "TRUE", "{suffix}");
            assert!(
                hints.iter().any(|hint| hint.insert == "Enabled"),
                "{suffix}"
            );
            assert!(hints.iter().any(|hint| hint.insert == "Count"), "{suffix}");
        }
    }
    #[test]
    fn logical_operator_ranking_stays_out_of_calls_indices_and_statement_bodies() {
        for suffix in [
            "IF Check(Enabled AND ",
            "IF Values[Enabled AND ",
            "IF TRUE THEN Value := Count AND ",
            "Value := Count OR ",
            "IF Enabled; Count XOR ",
            "WHILE TRUE DO Count AND ",
        ] {
            let source = format!("PROGRAM Main VAR Enabled:BOOL; Count:INT; END_VAR {suffix}");
            let actual = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                "",
            );
            let ordinary =
                crate::complete(&source, source.chars().count(), Dialect::Portable, false);
            assert_eq!(
                actual.hints.iter().map(|h| &h.insert).collect::<Vec<_>>(),
                ordinary.hints.iter().map(|h| &h.insert).collect::<Vec<_>>(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn typed_values_offer_direct_struct_fields_and_fb_outputs() {
        let context = "TYPE State:STRUCT Enabled:BOOL; Count:INT; END_STRUCT END_TYPE FUNCTION_BLOCK Drive VAR_INPUT Enable:BOOL; END_VAR VAR_OUTPUT Running:BOOL; END_VAR VAR Private:BOOL; END_VAR END_FUNCTION_BLOCK";
        let declarations =
            "PROGRAM Main VAR b:State; motor:Drive; timer:TON; Flag:BOOL; Count:INT; END_VAR ";
        for suffix in ["Flag := ", "IF ", "IF Flag AND "] {
            let source = format!("{declarations}{suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context,
            )
            .hints;
            for expression in ["b.Enabled", "motor.Running", "timer.Q"] {
                assert!(
                    hints.iter().any(|hint| hint.insert == expression),
                    "{suffix}: {expression}"
                );
            }
            for expression in ["b.Count", "motor.Enable", "motor.Private", "timer.ET"] {
                assert!(
                    !hints.iter().any(|hint| hint.insert == expression),
                    "{suffix}: {expression}"
                );
            }
        }
        let source = format!("{declarations}Count := b");
        let result = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            context,
        );
        assert_eq!(result.hints[0].insert, "b.Count");
        assert_eq!(&source[result.replace], "b");
        let source = format!("{declarations}timer(IN := mo");
        let result = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            context,
        );
        assert_eq!(result.hints[0].insert, "motor.Running");
    }
    #[test]
    fn member_value_candidates_reject_ambiguous_receivers_and_shadowed_standard_types() {
        for declarations in [
            "VAR timer:TON; timer:TON; Flag:BOOL; END_VAR",
            "VAR timer:TON; Flag:BOOL; END_VAR TYPE TON:INT; END_TYPE",
        ] {
            let source = format!("PROGRAM Main {declarations} Flag := ");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                "",
            )
            .hints;
            assert!(!hints.iter().any(|hint| hint.insert == "timer.Q"));
        }
    }
    #[test]
    fn incomplete_nested_project_struct_access_keeps_the_original_replacement_span() {
        let context =
            "TYPE Pump:STRUCT Enabled:BOOL; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE";
        let mut source = "PROGRAM Main VAR plant:Plant; END_VAR plant.Unit.En".to_owned();
        let result = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            context,
        );
        assert_eq!(result.hints[0].insert, "Enabled");
        assert_eq!(&source[result.replace.clone()], "En");
        crate::apply_completion(&mut source, result.replace, &result.hints[0].insert);
        assert!(source.ends_with("plant.Unit.Enabled"));
    }
    #[test]
    fn nested_assignment_targets_offer_values_of_the_final_field_type() {
        let types = "TYPE Pump:STRUCT Enabled:BOOL; Name:STRING; Count:INT; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE";
        let declarations = "PROGRAM Main VAR plant:Plant; Enable:BOOL; Title:STRING; Preset:INT; Pressure:REAL; END_VAR ";
        for (suffix, first, matching, wrong) in [
            ("plant.Unit.Enabled := ", "TRUE", "Enable", "Preset"),
            ("plant.Unit.Name := ", "''", "Title", "Enable"),
            ("plant.Unit.Count := ", "0", "Preset", "Pressure"),
        ] {
            let source = format!("{declarations}{suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert_eq!(hints[0].insert, first, "{suffix}");
            assert!(hints.iter().any(|hint| hint.insert == matching), "{suffix}");
            assert!(!hints.iter().any(|hint| hint.insert == wrong), "{suffix}");
        }
    }
    #[test]
    fn nested_assignments_do_not_infer_unknown_private_or_indexed_fields() {
        let types = "TYPE Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE FUNCTION_BLOCK Pump VAR Secret:BOOL; END_VAR VAR_OUTPUT Ready:BOOL; END_VAR END_FUNCTION_BLOCK";
        for suffix in [
            "plant.Unknown.Ready := ",
            "plant.Unit.Secret := ",
            "plant[0].Unit.Ready := ",
        ] {
            let source = format!("PROGRAM Main VAR plant:Plant; END_VAR {suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert!(!hints.iter().any(|hint| hint.insert == "TRUE"), "{suffix}");
        }
    }
    #[test]
    fn expected_value_types_follow_assignment_fields_and_named_inputs_only() {
        let declarations = "PROGRAM Main VAR Flag:BOOL; timer:TON; plant:Plant; END_VAR ";
        let context =
            "TYPE Pump:STRUCT Enabled:BOOL; END_STRUCT Plant:STRUCT Unit:Pump; END_STRUCT END_TYPE";
        for (suffix, expected) in [
            ("Flag := Sh", Some("BOOL")),
            ("plant.Unit.Enabled := Sh", Some("BOOL")),
            ("timer(PT := Sh", Some("TIME")),
            ("IF Sh", None),
            ("Flag := Shared AND Sh", None),
            ("Flag := 'Sh", None),
        ] {
            let source = format!("{declarations}{suffix}");
            assert_eq!(
                expected_value_datatype(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    context
                )
                .as_deref(),
                expected,
                "{suffix}"
            );
        }
    }
    #[test]
    fn elementary_aliases_receive_literals_and_compatible_local_values() {
        let context = "TYPE EnableFlag:BOOL; FlagChain:EnableFlag; CountAlias:INT; END_TYPE";
        let declarations =
            "PROGRAM Main VAR Flag:FlagChain; Raw:BOOL; Number:CountAlias; Preset:INT; END_VAR ";
        for (suffix, literal, matching) in
            [("Flag := ", "TRUE", "Raw"), ("Number := ", "0", "Preset")]
        {
            let source = format!("{declarations}{suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context,
            )
            .hints;
            assert_eq!(hints[0].insert, literal);
            assert!(hints.iter().any(|hint| hint.insert == matching));
        }
    }
    #[test]
    fn declaration_initializers_get_typed_literals_in_var_sections_and_aliases() {
        let context = "TYPE EnableFlag:BOOL; END_TYPE";
        for (source, expected) in [
            ("PROGRAM Main VAR Flag:BOOL := ", "TRUE"),
            ("VAR_GLOBAL CONSTANT Flag:EnableFlag := ", "TRUE"),
            ("PROGRAM Main VAR Count, Limit:INT := ", "0"),
            ("PROGRAM Main VAR RETAIN Wait:TIME := ", "T#0ms"),
            ("PROGRAM Main VAR Name:STRING[80] := ", "''"),
            ("PROGRAM Main VAR Lamp AT %QX0.0:BOOL := ", "TRUE"),
        ] {
            let result = complete_in_context(
                source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context,
            );
            assert_eq!(result.hints[0].insert, expected, "{source}");
            assert!(expected_value_datatype(
                source,
                source.chars().count(),
                Dialect::Portable,
                context
            )
            .is_some());
        }
        let source = "PROGRAM Main VAR Existing:BOOL; Flag:EnableFlag := Ex";
        assert_eq!(
            complete_in_context(
                source,
                source.chars().count(),
                Dialect::Portable,
                false,
                context
            )
            .hints[0]
                .insert,
            "Existing"
        );
    }
    #[test]
    fn unsupported_declaration_initializers_do_not_guess_a_scalar_type() {
        for source in [
            "PROGRAM Main VAR Data:ARRAY[0..2] OF BOOL := ",
            "PROGRAM Main VAR Broken, :BOOL := ",
            "PROGRAM Main VAR Data:Unknown := ",
        ] {
            let result =
                complete_in_context(source, source.chars().count(), Dialect::Portable, false, "");
            assert!(
                !result.hints.iter().any(|hint| hint.insert == "TRUE"),
                "{source}"
            );
        }
    }
    #[test]
    fn enum_values_appear_in_assignments_declarations_and_named_inputs_only() {
        let types="TYPE OperatingMode:(Stopped,Manual,Automatic); END_TYPE FUNCTION_BLOCK FB_Control VAR_INPUT Mode:OperatingMode; END_VAR VAR_IN_OUT Reference:OperatingMode; END_VAR END_FUNCTION_BLOCK";
        for source in [
            "PROGRAM Main VAR Mode:OperatingMode; END_VAR Mode := Au",
            "PROGRAM Main VAR Mode:OperatingMode := Au",
            "PROGRAM Main VAR Control:FB_Control; END_VAR Control(Mode := Au",
        ] {
            let result = complete_in_context(
                source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            );
            assert_eq!(result.hints[0].insert, "Automatic", "{source}");
        }
        let source = "PROGRAM Main VAR Control:FB_Control; END_VAR Control(Reference := Au";
        assert!(!complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            types
        )
        .hints
        .iter()
        .any(|hint| hint.insert == "Automatic"));
    }
    #[test]
    fn comparisons_offer_enum_bool_and_numeric_values_for_known_left_operands() {
        let types="TYPE OperatingMode:(Stopped,Manual,Automatic); State:STRUCT Mode:OperatingMode; END_STRUCT END_TYPE";
        let declarations="PROGRAM Main VAR Mode:OperatingMode; Flag:BOOL; Count:INT; Preset:INT; state:State; END_VAR ";
        for operator in ["=", "<>", "<", "<=", ">", ">="] {
            let source = format!("{declarations}IF Mode {operator} Au");
            let result = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            );
            assert_eq!(result.hints[0].insert, "Automatic", "{operator}");
        }
        for (suffix, expected) in [
            ("IF Flag = ", "TRUE"),
            ("IF Count >= ", "0"),
            ("IF state.Mode <> Au", "Automatic"),
        ] {
            let source = format!("{declarations}{suffix}");
            assert_eq!(
                complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    types
                )
                .hints[0]
                    .insert,
                expected
            );
        }
    }
    #[test]
    fn comparison_type_lookup_does_not_infer_compound_literals_or_function_results() {
        let declarations = "PROGRAM Main VAR Count:INT; Other:INT; END_VAR ";
        for suffix in [
            "IF Count + Other = ",
            "IF (Count) = ",
            "IF GetCount() = ",
            "IF 3 = ",
            "IF Unknown = ",
            "Count => ",
        ] {
            let source = format!("{declarations}{suffix}");
            assert!(
                expected_value_datatype(&source, source.chars().count(), Dialect::Portable, "")
                    .is_none(),
                "{suffix}"
            );
        }
    }
    const TYPES: &str = "TYPE MyType: STRUCT Enabled:BOOL; Count:DINT; END_STRUCT END_TYPE";
    #[test]
    fn typed_value_suggestions_filter_local_variables_and_preserve_other_scopes() {
        let declarations="PROGRAM Other VAR Foreign:DINT; END_VAR END_PROGRAM PROGRAM Main VAR b:MyType; Good:DINT; Gap:BOOL; Flag:BOOL; OtherFlag:BOOL; END_VAR ";
        let source = format!("{declarations}b.Count := G");
        let hints = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            TYPES,
        )
        .hints;
        assert!(hints.iter().any(|hint| hint.insert == "Good"));
        assert!(!hints
            .iter()
            .any(|hint| hint.insert == "Gap" || hint.insert == "Foreign"));
        let source = format!("{declarations}b.Enabled := ");
        let hints = complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            TYPES,
        )
        .hints;
        assert_eq!(hints[0].insert, "TRUE");
        assert_eq!(hints[1].insert, "FALSE");
        assert!(hints.iter().any(|hint| hint.insert == "Flag"));
        assert!(!hints.iter().any(|hint| hint.insert == "Good"));
    }
    #[test]
    fn typed_local_suggestions_normalize_spacing_but_not_numeric_conversions() {
        let source = "PROGRAM Main VAR Text:STRING[80]; Number:DINT; Small:INT; END_VAR ";
        let hints = value_hints(
            source,
            source.chars().count(),
            Dialect::Portable,
            "STRING [ 80 ]",
            "Te",
            "",
        );
        assert_eq!(hints[0].insert, "Text");
        let hints = value_hints(
            source,
            source.chars().count(),
            Dialect::Portable,
            "DINT",
            "",
            "",
        );
        assert!(hints.iter().any(|hint| hint.insert == "Number"));
        assert!(!hints.iter().any(|hint| hint.insert == "Small"));
    }
    #[test]
    fn incomplete_body_gets_project_struct_members_without_semantic_analysis() {
        for suffix in ["b.", "b.En"] {
            let mut source = format!("PROGRAM Main VAR b:MyType; END_VAR {suffix}\nEND_PROGRAM");
            let cursor = source[..source.find(suffix).unwrap() + suffix.len()]
                .chars()
                .count();
            let completion = complete_in_context(&source, cursor, Dialect::Portable, false, TYPES);
            assert_eq!(completion.hints[0].label, "Enabled");
            crate::apply_completion(&mut source, completion.replace, &completion.hints[0].insert);
            assert!(source.contains("b.Enabled\nEND_PROGRAM"));
        }
    }
    #[test]
    fn assignment_literals_follow_bool_and_numeric_target_types() {
        for suffix in [
            "b.Enabled :=",
            "b.Enabled := ",
            "b.Enabled := F",
            "Flag := ",
        ] {
            let source = format!("PROGRAM Main VAR b:MyType; Flag:BOOL; END_VAR {suffix}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                TYPES,
            )
            .hints;
            assert_eq!(
                hints[0].label,
                if suffix.ends_with('F') {
                    "FALSE"
                } else {
                    "TRUE"
                }
            );
            if !suffix.ends_with('F') {
                assert_eq!(hints[1].label, "FALSE");
            }
        }
        let numeric = "PROGRAM Main VAR b:MyType; END_VAR b.Count := ";
        assert_eq!(
            complete_in_context(
                numeric,
                numeric.chars().count(),
                Dialect::Portable,
                false,
                TYPES
            )
            .hints[0]
                .insert,
            "0"
        );
        for suffix in [
            "(* b.Enabled :=",
            "'b.Enabled :=",
            "b.Enabled := 1",
            "b.Unknown := ",
        ] {
            let source = format!("PROGRAM Main VAR b:MyType; END_VAR {suffix}");
            assert!(
                complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    TYPES
                )
                .hints
                .is_empty(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn type_context_excludes_pou_bodies_comments_and_unfinished_types() {
        let context=format!("(* TYPE Fake:INT; END_TYPE *) {TYPES} PROGRAM Main VAR b:MyType; END_VAR b. END_PROGRAM TYPE Broken:");
        assert_eq!(
            type_declarations(&context, Dialect::Portable),
            format!("{TYPES}\n")
        );
        let source = "PROGRAM Main VAR b:MyType; END_VAR b.";
        let other = "TYPE Other:STRUCT Unrelated:BOOL; END_STRUCT END_TYPE";
        assert!(complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            other
        )
        .hints
        .is_empty());
    }
}

#[cfg(test)]
mod case_label_tests {
    use super::*;
    #[test]
    fn enum_case_labels_use_selector_type_and_stop_at_branch_body() {
        let types = "TYPE Mode:(Off,Manual,Automatic); Selected:Mode; END_TYPE";
        for tail in [
            "CASE state OF ",
            "CASE state OF Manual, ",
            "CASE state OF Au",
        ] {
            let source = format!("PROGRAM Main VAR state:Selected; END_VAR {tail}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            )
            .hints;
            assert!(
                hints.iter().any(|hint| hint.insert == "Automatic"),
                "{tail}"
            );
            assert!(!hints.iter().any(|hint| hint.insert == "TRUE"));
        }
        for tail in [
            "CASE state OF Manual: ",
            "CASE state OF Manual: state := Manual; END_CASE ",
            "CASE state + 1 OF ",
        ] {
            let source = format!("PROGRAM Main VAR state:Selected; END_VAR {tail}");
            let tokens = crate::lex(&source, Dialect::Portable);
            let before: Vec<_> = tokens
                .iter()
                .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
                .collect();
            assert!(
                case_label_datatype(&source, Dialect::Portable, types, &before).is_none(),
                "{tail}"
            );
        }
    }
}

#[cfg(test)]
mod next_case_label_tests {
    use super::*;
    fn complete(tail: &str) -> Completion {
        let source = format!("PROGRAM Main VAR state:Selected; Flag:BOOL; END_VAR CASE state OF Manual: Flag := FALSE;{tail}");
        complete_in_context(
            &source,
            source.chars().count(),
            Dialect::Portable,
            false,
            "TYPE Mode:(Off,Manual,Automatic); Selected:Mode; END_TYPE",
        )
    }
    #[test]
    fn next_branch_and_comma_labels_include_enum_values() {
        for tail in [
            "\n",
            "\n Au",
            "\n Off, Au",
            "\n IF Flag THEN Flag := TRUE; END_IF;\n Au",
            "\n CASE state OF Off: Flag:=TRUE; END_CASE;\n Au",
        ] {
            assert!(
                complete(tail).hints.iter().any(|h| h.insert == "Automatic"),
                "{tail}"
            );
        }
        assert!(complete("\n Fl").hints.iter().any(|h| h.insert == "Flag"));
    }
    #[test]
    fn branch_expressions_nested_blocks_and_else_do_not_get_label_values() {
        for tail in [
            " Au",
            "\n IF Flag THEN\n Au",
            "\n WHILE Flag DO Flag:=TRUE;\n Au",
            "\n ELSE\n Au",
            "\n Flag := Au",
            "\n (* Au",
            "\n 'Au",
            "\n END_CASE;\n Au",
        ] {
            assert!(
                !complete(tail).hints.iter().any(|h| h.insert == "Automatic"),
                "{tail}"
            );
        }
    }
}

#[cfg(test)]
mod used_case_label_tests {
    use super::*;
    fn hints(text: &str) -> Vec<Hint> {
        let cursor = text.find('|').unwrap();
        let source = text.replace('|', "");
        complete_in_context(
            &source,
            source[..cursor].chars().count(),
            Dialect::Portable,
            false,
            "TYPE Mode:(Off,Manual,Automatic); END_TYPE",
        )
        .hints
    }
    const HEADER: &str = "PROGRAM Main VAR state:Mode; Flag:BOOL; END_VAR ";
    #[test]
    fn used_labels_before_after_and_in_same_list_are_excluded() {
        for body in [
            "CASE state OF Manual, |",
            "CASE state OF Manual: Flag:=FALSE;\n |",
            "CASE state OF | Manual: Flag:=FALSE; END_CASE;",
            "CASE state OF Manual: Flag:=FALSE;\n | Automatic: Flag:=TRUE; END_CASE;",
        ] {
            let result = hints(&format!("{HEADER}{body}"));
            assert!(!result.iter().any(|h| h.insert == "Manual"), "{body}");
            assert!(result.iter().any(|h| h.insert == "Off"), "{body}");
        }
    }
    #[test]
    fn editing_label_keeps_its_own_value_available() {
        let result = hints(&format!(
            "{HEADER}CASE state OF Ma|nual: Flag:=TRUE; END_CASE;"
        ));
        assert!(result.iter().any(|h| h.insert == "Manual"));
    }
    #[test]
    fn nested_cases_expressions_and_other_cases_do_not_consume_outer_values() {
        let result = hints(&format!("{HEADER}CASE state OF Manual: state:=Automatic; CASE state OF Off: Flag:=TRUE; END_CASE;\n | END_CASE; CASE state OF Automatic: Flag:=TRUE; END_CASE;"));
        assert!(result.iter().any(|h| h.insert == "Off"));
        assert!(result.iter().any(|h| h.insert == "Automatic"));
        assert!(!result.iter().any(|h| h.insert == "Manual"));
    }
}

#[cfg(test)]
mod project_struct_alias_tests {
    use super::*;
    const TYPES:&str="TYPE Data:STRUCT Enabled:BOOL; Name:STRING; END_STRUCT Alias:Data; Chained:Alias; END_TYPE";
    #[test]
    fn separate_project_alias_types_offer_members_and_typed_values() {
        for (tail, expected) in [
            ("b.", "Enabled"),
            ("b.Enabled := ", "TRUE"),
            ("b.Name := ", "''"),
        ] {
            let source = format!("PROGRAM Main VAR b:Chained; END_VAR {tail}");
            let hints = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                TYPES,
            )
            .hints;
            assert!(hints.iter().any(|h| h.insert == expected), "{tail}");
        }
    }
    #[test]
    fn alias_struct_initializer_lists_fields_but_struct_is_not_callable() {
        let source = "PROGRAM Main VAR b:Chained := (";
        assert!(complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            TYPES
        )
        .hints
        .iter()
        .any(|h| h.insert == "Enabled := "));
        let source = "PROGRAM Main VAR b:Chained; END_VAR b(";
        assert!(!complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            TYPES
        )
        .hints
        .iter()
        .any(|h| h.insert == "Enabled := "));
    }
}

#[cfg(test)]
mod project_array_member_tests {
    use super::*;
    #[test]
    fn project_array_fields_and_assignment_values_preserve_replacement_range() {
        let types="TYPE Data:STRUCT Enabled:BOOL; END_STRUCT Alias:Data; DataArray:ARRAY[0..2] OF Alias; END_TYPE";
        for (tail, expected) in [
            ("Sensors[0].En", "Enabled"),
            ("Sensors[0].Enabled := ", "TRUE"),
        ] {
            let mut source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {tail}");
            let result = complete_in_context(
                &source,
                source.chars().count(),
                Dialect::Portable,
                false,
                types,
            );
            assert!(result.hints.iter().any(|h| h.insert == expected), "{tail}");
            if tail.ends_with("En") {
                crate::apply_completion(&mut source, result.replace, expected);
                assert!(source.ends_with("Sensors[0].Enabled"));
            }
        }
    }
}

#[cfg(test)]
mod project_variable_array_index_tests {
    use super::*;
    #[test]
    fn project_index_alias_and_struct_type_offer_fields_and_boolean_values() {
        let types = "TYPE Data:STRUCT Enabled:BOOL; END_STRUCT IndexType:INT; END_TYPE";
        for (tail, expected) in [
            ("Sensors[i].", "Enabled"),
            ("Sensors[i].Enabled := ", "TRUE"),
        ] {
            let source = format!(
                "PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; i:IndexType; END_VAR {tail}"
            );
            assert!(
                complete_in_context(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    false,
                    types
                )
                .hints
                .iter()
                .any(|h| h.insert == expected),
                "{tail}"
            );
        }
    }
}

#[cfg(test)]
mod array_comparison_operand_tests {
    use super::*;
    #[test]
    fn computed_left_operands_do_not_infer_the_final_array_field_type() {
        let types = "TYPE Data:STRUCT Count:INT; END_STRUCT END_TYPE";
        for operator in ["+", "-", "*", "/", "MOD"] {
            let source=format!("PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; END_VAR 1 {operator} Sensors[0].Count = ");
            assert!(
                expected_value_datatype(&source, source.chars().count(), Dialect::Portable, types)
                    .is_none(),
                "{operator}"
            );
        }
        let source = "PROGRAM Main VAR Sensors:ARRAY[0..2] OF Data; END_VAR Sensors[0].Count >= ";
        assert_eq!(
            expected_value_datatype(source, source.chars().count(), Dialect::Portable, types)
                .as_deref(),
            Some("INT")
        );
    }
}
