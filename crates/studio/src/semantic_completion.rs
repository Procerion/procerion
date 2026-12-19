//! Merge analyzed globals into lexical completion without crossing member/token boundaries.
use st_language::{Completion, Dialect, Hint, Kind};

#[derive(Clone, PartialEq, Eq)]
pub struct Globals {
    pub source: String,
    pub context: String,
    pub hints: Vec<Hint>,
}

pub fn candidates(report: &crate::semantic::Report) -> Vec<Hint> {
    report
        .symbols
        .iter()
        .filter(|symbol| {
            symbol.scope == "GLOBAL"
                && matches!(
                    symbol.kind.as_str(),
                    "variable" | "constant" | "function" | "functionBlock" | "type"
                )
        })
        .map(|symbol| Hint {
            label: symbol.name.clone(),
            insert: symbol.name.clone(),
            detail: format!(
                "{} · {} · analyzed global · {}:{}{}",
                symbol.kind,
                symbol.datatype,
                symbol.location.source,
                symbol.location.line,
                if symbol.signature.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", symbol.signature)
                }
            ),
        })
        .collect()
}

/// Reuse declaration candidates only for one identifier edit in a POU body.
/// All punctuation, declarations, source markers and other edits must stay identical.
pub fn compatible(before: &str, after: &str) -> bool {
    if before == after {
        return true;
    }
    let old: Vec<char> = before.chars().collect();
    let new: Vec<char> = after.chars().collect();
    let mut start = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let mut old_end = old.len();
    let mut new_end = new.len();
    while old_end > start && new_end > start && old[old_end - 1] == new[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    while start > 0 && ident(old[start - 1]) {
        start -= 1;
    }
    while old_end < old.len() && ident(old[old_end]) {
        old_end += 1;
    }
    while new_end < new.len() && ident(new[new_end]) {
        new_end += 1;
    }
    if old[..start] != new[..start]
        || old[old_end..] != new[new_end..]
        || !old[start..old_end].iter().all(|c| ident(*c))
        || !new[start..new_end].iter().all(|c| ident(*c))
    {
        return false;
    }
    let byte = st_language::char_to_byte(after, start);
    let end = st_language::char_to_byte(after, new_end);
    if old_end > start {
        let old_byte = st_language::char_to_byte(before, start);
        let old_limit = st_language::char_to_byte(before, old_end);
        if !st_language::lex(before, Dialect::Portable)
            .iter()
            .any(|token| {
                token.bytes.start == old_byte
                    && token.bytes.end == old_limit
                    && token.kind == Kind::Identifier
            })
        {
            return false;
        }
    }
    let tokens = st_language::lex(after, Dialect::Portable);
    if !tokens.iter().any(|token| {
        token.bytes.start == byte && token.bytes.end == end && token.kind == Kind::Identifier
    }) {
        return false;
    }
    let mut body = false;
    let mut pou = false;
    let mut header = None;
    for (index, token) in tokens
        .iter()
        .enumerate()
        .take_while(|(_, token)| token.bytes.start < byte)
    {
        if token.kind == Kind::Keyword {
            match after[token.bytes.clone()].to_uppercase().as_str() {
                "END_VAR" => body = pou,
                "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK" => {
                    pou = true;
                    body = false;
                    let Some(end) = crate::signature_help::header_end(after, &tokens, index) else {
                        return false;
                    };
                    header = Some(end);
                }
                "END_PROGRAM" | "END_FUNCTION" | "END_FUNCTION_BLOCK" => {
                    pou = false;
                    body = false;
                }
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "VAR_GLOBAL"
                | "VAR_EXTERNAL" | "TYPE" => body = false,
                _ => {}
            }
        }
        if pou && header == Some(token.bytes.end) {
            body = true;
            header = None;
        }
    }
    body
}

pub fn append(
    completion: &mut Completion,
    source: &str,
    cursor: usize,
    dialect: Dialect,
    explicit: bool,
    globals: &[Hint],
) {
    let cursor = st_language::char_to_byte(source, cursor);
    let start = completion.replace.start;
    if start > cursor || !source.is_char_boundary(start) {
        return;
    }
    let prefix = &source[start..cursor];
    if (!explicit && prefix.chars().count() < 2) || source[..start].trim_end().ends_with('.') {
        return;
    }
    if st_language::lex(source, dialect).iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < cursor
            && cursor <= token.bytes.end
    }) {
        return;
    }
    let prefix = prefix.to_uppercase();
    for hint in globals {
        if hint.label.to_uppercase().starts_with(&prefix)
            && !completion
                .hints
                .iter()
                .any(|local| local.label.eq_ignore_ascii_case(&hint.label))
        {
            completion.hints.push(hint.clone());
        }
    }
}

/// Read-only scalar integer candidates for a recognized source ARRAY index.
pub fn append_indices(
    completion: &mut Completion,
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
    bounds: &st_language::ArrayType,
) {
    let byte = st_language::char_to_byte(source, cursor);
    if source[..completion.replace.start].trim_end().ends_with('.') {
        return;
    }
    if completion.replace.start > byte || !source.is_char_boundary(completion.replace.start) {
        return;
    }
    let prefix = source[completion.replace.start..byte].to_ascii_uppercase();
    for (symbol, _) in integer_globals(source, cursor, dialect, symbols, context) {
        if !symbol.name.to_ascii_uppercase().starts_with(&prefix)
            || completion
                .hints
                .iter()
                .any(|hint| hint.label.eq_ignore_ascii_case(&symbol.name))
        {
            continue;
        }
        completion.hints.push(Hint {
            label: symbol.name.clone(),
            insert: symbol.name.clone(),
            detail: format!(
                "{} · array index {}..{} · analyzed index · {}:{} · value not checked",
                symbol.datatype,
                bounds.lower,
                bounds.upper,
                symbol.location.source,
                symbol.location.line
            ),
        });
    }
}

fn available_globals<'a>(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &'a [crate::semantic::Symbol],
) -> Vec<&'a crate::semantic::Symbol> {
    let locals = st_language::local_variable_info(source, cursor, dialect);
    symbols.iter().take(1000).filter(|symbol| {
        if !matches!(symbol.kind.as_str(),"variable"|"constant") || symbol.scope!="GLOBAL" || symbol.external
            || locals.iter().any(|local|local.name.eq_ignore_ascii_case(&symbol.name))
            || symbols.iter().filter(|other|other.scope=="GLOBAL" && other.name.eq_ignore_ascii_case(&symbol.name)).count()!=1 {return false;}
        let tokens=st_language::lex(&symbol.name,dialect);
        matches!(tokens.as_slice(),[token] if token.kind==Kind::Identifier && token.bytes.start==0 && token.bytes.end==symbol.name.len())
    }).collect()
}
fn integer_globals<'a>(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &'a [crate::semantic::Symbol],
    context: &str,
) -> Vec<(&'a crate::semantic::Symbol, String)> {
    let aliases = st_language::TypeAliases::new(source, context, dialect);
    available_globals(source, cursor, dialect, symbols)
        .into_iter()
        .filter_map(|symbol| {
            let datatype = aliases.elementary(&symbol.datatype)?;
            matches!(
                datatype.as_str(),
                "SINT" | "INT" | "DINT" | "LINT" | "USINT" | "UINT" | "UDINT" | "ULINT"
            )
            .then_some((symbol, datatype))
        })
        .collect()
}
fn array_globals<'a>(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &'a [crate::semantic::Symbol],
) -> Vec<(&'a crate::semantic::Symbol, String)> {
    available_globals(source, cursor, dialect, symbols)
        .into_iter()
        .filter_map(|symbol| {
            let shape = match (symbol.array_bounds, symbol.array_element.is_empty()) {
                (Some([lower, upper]), false) => st_language::ArrayType::parse(&format!(
                    "ARRAY[{lower}..{upper}] OF {}",
                    symbol.array_element
                )),
                (None, true) => crate::semantic::Symbol::array_type(symbols, &symbol.datatype),
                _ => None,
            }?;
            Some((
                symbol,
                format!(
                    "ARRAY[{}..{}] OF {}",
                    shape.lower, shape.upper, shape.element
                ),
            ))
        })
        .collect()
}
fn lookup_header_end(
    source: &str,
    tokens: &[st_language::Token],
    scope: usize,
    cursor: usize,
) -> Option<usize> {
    let start = tokens.iter().position(|token| token.bytes.end == scope)?;
    if tokens[start + 1..].iter().any(|token| {
        token.bytes.end <= cursor
            && token.kind == Kind::Keyword
            && source[token.bytes.clone()]
                .to_ascii_uppercase()
                .starts_with("VAR")
    }) {
        return None;
    }
    crate::signature_help::header_end(source, tokens, start).filter(|end| *end <= cursor)
}

// A private copy supplies analyzed global declarations for datatype lookup only.
// It is never saved, compiled, or used to return navigation/source ranges.
fn global_lookup(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) -> Option<(String, usize)> {
    let mut globals = integer_globals(source, cursor, dialect, symbols, context);
    globals.extend(array_globals(source, cursor, dialect, symbols));
    // Preserve named aggregates and admit only validated elementary scalar
    // syntax. These declarations exist only in the private lookup copy.
    let aliases = st_language::TypeAliases::new(source, context, dialect);
    for symbol in available_globals(source, cursor, dialect, symbols) {
        if globals
            .iter()
            .any(|(existing, _)| existing.name.eq_ignore_ascii_case(&symbol.name))
            || symbol.array_bounds.is_some()
            || !symbol.array_element.is_empty()
        {
            continue;
        }
        let tokens = st_language::lex(&symbol.datatype, dialect);
        if matches!(tokens.as_slice(), [token] if token.kind == Kind::Identifier
            && token.bytes == (0..symbol.datatype.len()))
        {
            globals.push((symbol, symbol.datatype.clone()));
        } else if aliases.elementary(&symbol.datatype).is_some() {
            if let Some(datatype) = aliases.resolved_name(&symbol.datatype) {
                globals.push((symbol, datatype));
            }
        }
    }
    if globals.is_empty() {
        return None;
    }
    let byte = st_language::char_to_byte(source, cursor);
    let tokens = st_language::lex(source, dialect);
    let mut scope = None;
    for token in tokens
        .iter()
        .take_while(|token| token.bytes.start < byte)
        .filter(|token| token.kind == Kind::Keyword)
    {
        match source[token.bytes.clone()].to_ascii_uppercase().as_str() {
            "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK" => scope = Some(token.bytes.end),
            "END_PROGRAM" | "END_FUNCTION" | "END_FUNCTION_BLOCK" => scope = None,
            _ => {}
        }
    }
    let scope = scope?;
    let insertion = tokens
        .iter()
        .find(|token| {
            token.bytes.start >= scope
                && token.bytes.end <= byte
                && token.kind == Kind::Keyword
                && source[token.bytes.clone()].eq_ignore_ascii_case("END_VAR")
        })
        .map(|token| token.bytes.end)
        .or_else(|| lookup_header_end(source, &tokens, scope, byte))?;
    let mut declarations = "\nVAR\n".to_owned();
    for (symbol, datatype) in globals {
        declarations.push_str(&format!("{} : {};\n", symbol.name, datatype));
    }
    declarations.push_str("END_VAR\n");
    let lookup = format!(
        "{}{}{}\n{}",
        &source[..insertion],
        declarations,
        &source[insertion..],
        context
    );
    if lookup.len() > 1_000_000 {
        return None;
    }
    Some((lookup, cursor + declarations.chars().count()))
}

pub fn global_value_type(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) -> Option<String> {
    let (lookup, shifted) = global_lookup(source, cursor, dialect, symbols, context)?;
    st_language::expected_value_datatype(&lookup, shifted, dialect, "")
}

pub fn global_case_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) -> Option<Vec<Hint>> {
    if !source[..st_language::char_to_byte(source, cursor)]
        .to_ascii_uppercase()
        .contains("CASE")
    {
        return None;
    }
    if st_language::expected_case_datatype(source, cursor, dialect, context).is_some() {
        return None;
    }
    let (lookup, shifted) = global_lookup(source, cursor, dialect, symbols, context)?;
    st_language::expected_case_datatype(&lookup, shifted, dialect, "")?;
    // Only insertion strings/details escape; private-copy source ranges are discarded.
    Some(st_language::complete_in_context(&lookup, shifted, dialect, false, "").hints)
}

pub fn global_member_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) -> Option<Vec<Hint>> {
    let completion = st_language::complete(source, cursor, dialect, false);
    let receiver = source[..completion.replace.start].trim_end();
    if !receiver.ends_with('.') {
        return None;
    }
    let (lookup, shifted) = global_lookup(source, cursor, dialect, symbols, context)?;
    // Do not expose private-copy replacement spans or declaration locations.
    Some(st_language::complete_in_context(&lookup, shifted, dialect, false, "").hints)
}

pub fn indexed_array_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) -> Option<(st_language::ArrayType, Vec<Hint>)> {
    let (lookup, shifted) = global_lookup(source, cursor, dialect, symbols, context)?;
    let bounds = st_language::array_index_bounds(&lookup, shifted, dialect, "")?;
    let locals = st_language::local_variable_info(source, cursor, dialect);
    let completion = st_language::complete(source, cursor, dialect, false);
    let member_index = source[..completion.replace.start].trim_end().ends_with('.');
    let hints = st_language::complete_in_context(&lookup, shifted, dialect, false, "")
        .hints
        .into_iter()
        .filter(|hint| {
            member_index
                || hint.insert == bounds.lower.to_string()
                || hint.insert == bounds.upper.to_string()
                || locals
                    .iter()
                    .any(|local| local.name.eq_ignore_ascii_case(&hint.insert))
        })
        .collect();
    Some((bounds, hints))
}

/// Add analyzed global variables to an already recognized variable binding.
/// Local declarations shadow globals even when their datatype does not match.
pub fn append_binding(
    completion: &mut Completion,
    source: &str,
    cursor: usize,
    dialect: Dialect,
    datatype: &str,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) {
    append_typed(
        completion,
        source,
        cursor,
        dialect,
        datatype,
        symbols,
        (true, context),
    );
}

pub fn append_values(
    completion: &mut Completion,
    source: &str,
    cursor: usize,
    dialect: Dialect,
    datatype: &str,
    symbols: &[crate::semantic::Symbol],
    context: &str,
) {
    append_typed(
        completion,
        source,
        cursor,
        dialect,
        datatype,
        symbols,
        (false, context),
    );
}

fn append_typed(
    completion: &mut Completion,
    source: &str,
    cursor: usize,
    dialect: Dialect,
    datatype: &str,
    symbols: &[crate::semantic::Symbol],
    (writable, context): (bool, &str),
) {
    let byte = st_language::char_to_byte(source, cursor);
    let tokens = st_language::lex(source, dialect);
    let before: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= completion.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let receiver = if before
        .last()
        .is_some_and(|token| &source[token.bytes.clone()] == ".")
    {
        let Some(name) = before
            .len()
            .checked_sub(2)
            .and_then(|index| before.get(index))
        else {
            return;
        };
        if name.kind != Kind::Identifier
            || before.len() >= 3 && &source[before[before.len() - 3].bytes.clone()] == "."
        {
            return;
        }
        Some(&source[name.bytes.clone()])
    } else {
        None
    };
    let prefix = source[completion.replace.start..byte].to_ascii_uppercase();
    let aliases = st_language::TypeAliases::new(source, context, dialect);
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
    let locals = st_language::local_variable_info(source, cursor, dialect);
    for symbol in symbols.iter().take(1000) {
        if !(symbol.kind == "variable" || !writable && symbol.kind == "constant")
            || symbol.scope != "GLOBAL"
            || symbol.external
            || locals
                .iter()
                .any(|local| local.name.eq_ignore_ascii_case(&symbol.name))
            || symbols
                .iter()
                .filter(|other| {
                    other.scope == "GLOBAL" && other.name.eq_ignore_ascii_case(&symbol.name)
                })
                .count()
                != 1
            || receiver.is_some_and(|receiver| !receiver.eq_ignore_ascii_case(&symbol.name))
        {
            continue;
        }
        if receiver.is_none()
            && canonical(&symbol.datatype) == expected
            && symbol.name.to_ascii_uppercase().starts_with(&prefix)
            && !completion
                .hints
                .iter()
                .any(|hint| hint.label.eq_ignore_ascii_case(&symbol.name))
        {
            completion.hints.push(Hint {
                label: symbol.name.clone(),
                insert: symbol.name.clone(),
                detail: format!(
                    "{} · analyzed variable binding · {}:{}",
                    symbol.datatype, symbol.location.source, symbol.location.line
                ),
            });
        }
        let Some(definition) = crate::semantic::Symbol::member_type(symbols, &symbol.datatype)
            .filter(|definition| definition.kind == "type" && definition.signature == "STRUCT")
        else {
            continue;
        };
        for field in definition.parameters.iter().take(256) {
            if field.direction != "STRUCT"
                || canonical(&field.datatype) != expected
                || definition
                    .parameters
                    .iter()
                    .filter(|other| other.name.eq_ignore_ascii_case(&field.name))
                    .count()
                    != 1
            {
                continue;
            }
            let expression = format!("{}.{}", symbol.name, field.name);
            let insert = if receiver.is_some() {
                field.name.clone()
            } else {
                expression.clone()
            };
            if !insert.to_ascii_uppercase().starts_with(&prefix)
                || completion
                    .hints
                    .iter()
                    .any(|hint| hint.label.eq_ignore_ascii_case(&expression))
            {
                continue;
            }
            let declaration = field.location.as_ref().unwrap_or(&definition.location);
            completion.hints.push(Hint {
                label: expression,
                insert,
                detail: format!(
                    "{} · analyzed variable binding · {}:{} · field {}:{}",
                    field.datatype,
                    symbol.location.source,
                    symbol.location.line,
                    declaration.source,
                    declaration.line
                ),
            });
            if completion.hints.len() >= 512 {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn varless_identifier_edits_reuse_globals_without_accepting_header_or_literal_changes() {
        for (header, end) in [
            ("PROGRAM Main", "END_PROGRAM"),
            ("FUNCTION_BLOCK FB_Test", "END_FUNCTION_BLOCK"),
            ("FUNCTION Test:BOOL", "END_FUNCTION"),
            ("FUNCTION Label:STRING(80)", "END_FUNCTION"),
        ] {
            let before = format!("{header}\nSharedValue\n{end}");
            assert!(
                compatible(&before, &before.replace("SharedValue", "Sh")),
                "{header}"
            );
            let empty = format!("{header}\n\n{end}");
            assert!(
                compatible(&empty, &empty.replace("\n\n", "\nSh\n")),
                "{header}"
            );
        }
        for (before, after) in [
            (
                "PROGRAM Main\nShared\nEND_PROGRAM",
                "PROGRAM Other\nShared\nEND_PROGRAM",
            ),
            (
                "FUNCTION Test:Alias END_FUNCTION",
                "FUNCTION Test:OtherAlias END_FUNCTION",
            ),
            (
                "PROGRAM Main VAR Declared:INT; END_VAR END_PROGRAM",
                "PROGRAM Main VAR Other:INT; END_VAR END_PROGRAM",
            ),
            (
                "PROGRAM Main\n'Text'\nEND_PROGRAM",
                "PROGRAM Main\n'Te'\nEND_PROGRAM",
            ),
            (
                "PROGRAM Main\n(* Shared *)\nEND_PROGRAM",
                "PROGRAM Main\n(* Sh *)\nEND_PROGRAM",
            ),
        ] {
            assert!(!compatible(before, after), "{before}");
        }
    }
    #[test]
    fn global_scalar_types_provide_literals_without_accepting_malformed_type_text() {
        let symbol = |datatype: &str| -> Vec<crate::semantic::Symbol> {
            serde_json::from_value(serde_json::json!([
                {"name":"SharedValue","kind":"variable","scope":"GLOBAL","datatype":datatype,"location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
            ])).unwrap()
        };
        for (datatype, literal) in [
            ("BOOL", "TRUE"),
            ("STRING(80)", "''"),
            ("WSTRING(40)", "\"\""),
            ("REAL", "0.0"),
        ] {
            for operator in [":=", "="] {
                let source = format!("PROGRAM Main\nSharedValue {operator} ");
                let symbols = symbol(datatype);
                let inferred =
                    global_value_type(&source, source.len(), Dialect::Portable, &symbols, "")
                        .unwrap();
                let hints = st_language::typed_value_hints(
                    &source,
                    source.len(),
                    Dialect::Portable,
                    &inferred,
                    "",
                    "",
                );
                assert!(
                    hints.iter().any(|hint| hint.insert == literal),
                    "{datatype}"
                );
            }
        }
        for datatype in [
            "STRING(0)",
            "STR ING(80)",
            "BOOL; Injected:INT",
            "ARRAY[0..2] OF BOOL; Extra:INT",
        ] {
            let source = "PROGRAM Main SharedValue := ";
            assert!(
                global_value_type(
                    source,
                    source.len(),
                    Dialect::Portable,
                    &symbol(datatype),
                    ""
                )
                .is_none(),
                "{datatype}"
            );
        }
        let source = "PROGRAM Main VAR SharedValue:INT; END_VAR SharedValue := ";
        assert!(
            global_value_type(source, source.len(), Dialect::Portable, &symbol("BOOL"), "")
                .is_none()
        );
    }
    #[test]
    fn global_enum_values_resolve_aliases_and_reject_ambiguous_targets() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"CurrentMode","kind":"variable","scope":"GLOBAL","datatype":"TModeAlias","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types = "TYPE TMode:(Mode_Idle,Mode_Run); TModeAlias:TMode; END_TYPE";
        for operator in [":=", "=", "<>", "<", "<=", ">", ">="] {
            let source = format!("PROGRAM Main\nCurrentMode {operator} Mode_R");
            let datatype =
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, types)
                    .unwrap();
            let hints = st_language::typed_value_hints(
                &source,
                source.len(),
                Dialect::Portable,
                &datatype,
                "Mode_R",
                types,
            );
            assert!(
                hints.iter().any(|hint| hint.insert == "Mode_Run"),
                "{operator}"
            );
        }
        let source = "PROGRAM Main VAR CurrentMode:BOOL; END_VAR CurrentMode := ";
        assert!(
            global_value_type(source, source.len(), Dialect::Portable, &symbols, types).is_none()
        );
        assert_eq!(
            st_language::expected_value_datatype(source, source.len(), Dialect::Portable, types)
                .as_deref(),
            Some("BOOL")
        );
        let mut duplicates = symbols.clone();
        duplicates.extend(symbols.clone());
        let source = "PROGRAM Main CurrentMode := Mode_R";
        assert!(
            global_value_type(source, source.len(), Dialect::Portable, &duplicates, types)
                .is_none()
        );
        for source in [
            "PROGRAM Main Unknown := Mode_R",
            "PROGRAM Main IF CurrentMode + 1 = Mode_R",
            "PROGRAM Main (* CurrentMode := Mode_R",
            "PROGRAM Main 'CurrentMode := Mode_R",
        ] {
            assert!(
                global_value_type(source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none(),
                "{source}"
            );
        }
    }
    #[test]
    fn global_enum_case_labels_filter_used_values_and_respect_local_shadowing() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"Mode","kind":"variable","scope":"GLOBAL","datatype":"TModeAlias","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}},
            {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":2,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types="TYPE TMode:(Mode_Idle,Mode_Run,Mode_Fault); TModeAlias:TMode; TPlant:STRUCT Mode:TModeAlias; END_STRUCT END_TYPE";
        for selector in ["Mode", "Plant.Mode"] {
            let source = format!("PROGRAM Main\nCASE {selector} OF\nMode_Idle: ;\nMode_");
            let hints =
                global_case_hints(&source, source.len(), Dialect::Portable, &symbols, types)
                    .unwrap();
            assert!(hints.iter().any(|hint| hint.insert == "Mode_Run"));
            assert!(hints.iter().any(|hint| hint.insert == "Mode_Fault"));
            assert!(!hints.iter().any(|hint| hint.insert == "Mode_Idle"));
        }
        for source in [
            "PROGRAM Main VAR Mode:BOOL; END_VAR CASE Mode OF Mode_",
            "PROGRAM Main VAR Plant:BOOL; END_VAR CASE Plant.Mode OF Mode_",
            "PROGRAM Main CASE Unknown OF Mode_",
            "PROGRAM Main CASE Mode + 1 OF Mode_",
            "PROGRAM Main (* CASE Mode OF Mode_",
        ] {
            assert!(
                global_case_hints(source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none(),
                "{source}"
            );
        }
    }
    #[test]
    fn global_named_struct_members_resolve_without_array_access() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types = "TYPE TData:STRUCT Enabled:BOOL; Name:STRING(80); END_STRUCT TPlant:STRUCT State:TData; END_STRUCT END_TYPE";
        let source = "PROGRAM Main\nPlant.State.";
        let hints =
            global_member_hints(source, source.len(), Dialect::Portable, &symbols, types).unwrap();
        assert!(hints.iter().any(|hint| hint.insert == "Enabled"));
        assert!(hints.iter().any(|hint| hint.insert == "Name"));
        for (target, datatype) in [
            ("Plant.State.Enabled := ", "BOOL"),
            ("Plant.State.Name := ", "STRING ( 80 )"),
            ("IF Plant.State.Enabled = ", "BOOL"),
        ] {
            let source = format!("PROGRAM Main\n{target}");
            assert_eq!(
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, types)
                    .as_deref(),
                Some(datatype)
            );
        }
        for source in [
            "PROGRAM Main VAR Plant:BOOL; END_VAR Plant.State.",
            "PROGRAM Main Plant.Unknown.",
            "PROGRAM Main (* Plant.State.",
            "PROGRAM Main 'Plant.State.",
        ] {
            assert!(
                global_member_hints(source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none_or(|hints| hints.is_empty()),
                "{source}"
            );
        }
    }
    #[test]
    fn global_struct_array_fields_keep_bounds_members_and_element_types() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"Plant","kind":"variable","scope":"GLOBAL","datatype":"TPlant","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types = "TYPE TData:STRUCT Enabled:BOOL; END_STRUCT TPlant:STRUCT Sensors:ARRAY[-1..3] OF TData; END_STRUCT END_TYPE";
        for header in ["PROGRAM Main", "PROGRAM Main VAR i:INT; END_VAR"] {
            let source = format!("{header}\nPlant.Sensors[");
            let (bounds, _) =
                indexed_array_hints(&source, source.len(), Dialect::Portable, &symbols, types)
                    .unwrap();
            assert_eq!((bounds.lower, bounds.upper), (-1, 3));
            let source = format!("{header}\nPlant.Sensors[0].");
            let hints =
                global_member_hints(&source, source.len(), Dialect::Portable, &symbols, types)
                    .unwrap();
            assert!(hints.iter().any(|hint| hint.insert == "Enabled"));
            let source = format!("{header}\nPlant.Sensors[0].Enabled := ");
            assert_eq!(
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, types)
                    .as_deref(),
                Some("BOOL")
            );
        }
        for source in [
            "PROGRAM Main VAR Plant:BOOL; END_VAR Plant.Sensors[",
            "PROGRAM Main Plant.Sensors[4].",
            "PROGRAM Main Plant.Sensors[Unknown].",
        ] {
            assert!(
                indexed_array_hints(source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none()
            );
            assert!(
                global_member_hints(source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none_or(|hints| hints.is_empty())
            );
        }
    }
    #[test]
    fn global_array_lookup_works_without_local_var_blocks_but_not_incomplete_headers() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"GlobalFlags","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"BOOL","array_bounds":[0,2],"location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        for header in [
            "PROGRAM Main",
            "FUNCTION_BLOCK FB_Test",
            "FUNCTION Test:BOOL",
            "FUNCTION Label:STRING(80)",
            "PROGRAM (* comment *) Main",
        ] {
            let source = format!("{header}\nGlobalFlags[0] := ");
            assert_eq!(
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, "")
                    .as_deref(),
                Some("BOOL"),
                "{header}"
            );
        }
        for header in [
            "PROGRAM Main VAR Incomplete:BOOL;",
            "FUNCTION Test:ARRAY[0..2] OF BOOL",
            "FUNCTION Test:STRING(0)",
            "",
            "PROGRAM Main END_PROGRAM",
        ] {
            let source = format!("{header}\nGlobalFlags[0] := ");
            assert!(
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, "").is_none(),
                "{header}"
            );
        }
    }
    #[test]
    fn global_array_shapes_are_per_symbol_and_reject_partial_or_shadowed_metadata() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"First","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"BOOL","array_bounds":[0,2],"location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}},
            {"name":"Second","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"BOOL","array_bounds":[-2,7],"location":{"source":"GVL","line":2,"column":1,"message":"","code_line":""}},
            {"name":"Broken","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"BOOL","location":{"source":"GVL","line":3,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        for (name, lower, upper) in [("First", 0, 2), ("Second", -2, 7)] {
            let source = format!("PROGRAM Main VAR i:INT; END_VAR {name}[");
            let (bounds, hints) =
                indexed_array_hints(&source, source.len(), Dialect::Portable, &symbols, "")
                    .unwrap();
            assert_eq!((bounds.lower, bounds.upper), (lower, upper));
            assert!(hints.iter().any(|hint| hint.insert == "i"));
        }
        for source in [
            "PROGRAM Main VAR END_VAR Broken[",
            "PROGRAM Main VAR First:BOOL; END_VAR First[",
        ] {
            assert!(
                indexed_array_hints(source, source.len(), Dialect::Portable, &symbols, "")
                    .is_none()
            );
        }
    }
    #[test]
    fn analyzed_global_indices_resolve_member_names_without_exposing_private_offsets() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types="TYPE TData:STRUCT Enabled:BOOL; Name:STRING(80); END_STRUCT TSensors:ARRAY[0..2] OF TData; TPlant:STRUCT Sensors:TSensors; END_STRUCT END_TYPE";
        for path in ["Sensors[GlobalIndex].", "Plant.Sensors[GlobalIndex]."] {
            let source = format!(
                "(* Måling 😀 *) PROGRAM Main VAR Sensors:TSensors; Plant:TPlant; END_VAR {path}"
            );
            let hints = global_member_hints(
                &source,
                source.chars().count(),
                Dialect::Portable,
                &symbols,
                types,
            )
            .unwrap();
            assert!(hints.iter().any(|hint| hint.insert == "Enabled"));
            assert!(hints.iter().any(|hint| hint.insert == "Name"));
        }
        for path in [
            "Sensors[GlobalIndex+1].",
            "Sensors[Unknown].",
            "Sensors[3].",
        ] {
            let source = format!("PROGRAM Main VAR Sensors:TSensors; END_VAR {path}");
            assert!(
                global_member_hints(&source, source.len(), Dialect::Portable, &symbols, types)
                    .is_none_or(|hints| hints.is_empty())
            );
        }
        let source =
            "PROGRAM Main VAR Sensors:TSensors; GlobalIndex:BOOL; END_VAR Sensors[GlobalIndex].";
        assert!(
            global_member_hints(source, source.len(), Dialect::Portable, &symbols, types).is_none()
        );
    }
    #[test]
    fn analyzed_case_index_hints_filter_used_members_without_source_range_leaks() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types =
            "TYPE TMode:(Mode_Idle,Mode_Run,Mode_Fault); TModes:ARRAY[0..2] OF TMode; END_TYPE";
        let source="(* Måling 😀 *) PROGRAM Main VAR Modes:TModes; END_VAR CASE Modes[GlobalIndex] OF Mode_Idle: Modes[0]:=Mode_Idle;\nMode_";
        let hints = global_case_hints(
            source,
            source.chars().count(),
            Dialect::Portable,
            &symbols,
            types,
        )
        .unwrap();
        assert!(!hints.iter().any(|hint| hint.insert == "Mode_Idle"));
        assert!(hints.iter().any(|hint| hint.insert == "Mode_Run"));
        let shadowed = source.replace("Modes:TModes;", "Modes:TModes; GlobalIndex:BOOL;");
        assert!(global_case_hints(
            &shadowed,
            shadowed.chars().count(),
            Dialect::Portable,
            &symbols,
            types
        )
        .is_none());
    }
    #[test]
    fn analyzed_index_context_types_values_and_preserves_local_shadowing() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"GlobalIndex","kind":"variable","scope":"GLOBAL","datatype":"TIndex","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let types = "TYPE TIndex:INT; END_TYPE";
        for local in ["", "GlobalIndex:BOOL;"] {
            let source=format!("PROGRAM Main VAR Flags:ARRAY[0..7] OF BOOL; {local} END_VAR Flags[GlobalIndex] := ");
            let inferred =
                global_value_type(&source, source.len(), Dialect::Portable, &symbols, types);
            assert_eq!(
                inferred.as_deref(),
                if local.is_empty() { Some("BOOL") } else { None }
            );
        }
    }
    #[test]
    fn index_candidates_filter_types_shadowing_duplicates_and_keep_constants() {
        let symbols:Vec<crate::semantic::Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"IndexValue","kind":"variable","scope":"GLOBAL","datatype":"TIndex","location":{"source":"GVL","line":1,"column":1,"message":"","code_line":""}},
            {"name":"IndexLimit","kind":"constant","scope":"GLOBAL","datatype":"UDINT","location":{"source":"GVL","line":2,"column":1,"message":"","code_line":""}},
            {"name":"IndexFlag","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","line":3,"column":1,"message":"","code_line":""}},
            {"name":"IndexReal","kind":"variable","scope":"GLOBAL","datatype":"REAL","location":{"source":"GVL","line":4,"column":1,"message":"","code_line":""}},
            {"name":"IndexFunction","kind":"function","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","line":5,"column":1,"message":"","code_line":""}},
            {"name":"IndexDuplicate","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","line":6,"column":1,"message":"","code_line":""}},
            {"name":"indexduplicate","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","line":7,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let bounds = st_language::ArrayType::parse("ARRAY[0..7] OF BOOL").unwrap();
        for local in ["", "IndexValue:BOOL;"] {
            let source =
                format!("PROGRAM Main VAR Flags:ARRAY[0..7] OF BOOL; {local} END_VAR Flags[In");
            let mut completion = st_language::complete_in_context(
                &source,
                source.len(),
                Dialect::Portable,
                false,
                "",
            );
            append_indices(
                &mut completion,
                &source,
                source.len(),
                Dialect::Portable,
                &symbols,
                "TYPE TIndex:INT; END_TYPE",
                &bounds,
            );
            let globals: Vec<_> = completion
                .hints
                .iter()
                .filter(|hint| hint.detail.contains("analyzed index"))
                .map(|hint| hint.insert.as_str())
                .collect();
            assert!(globals.contains(&"IndexLimit"));
            assert_eq!(globals.contains(&"IndexValue"), local.is_empty());
            assert!(!globals.iter().any(|name| [
                "IndexFlag",
                "IndexReal",
                "IndexFunction",
                "IndexDuplicate",
                "indexduplicate"
            ]
            .contains(name)));
            assert!(completion
                .hints
                .iter()
                .filter(|hint| hint.detail.contains("analyzed index"))
                .all(|hint| hint.detail.contains("array index 0..7")));
        }
    }
    #[test]
    fn alias_matching_keeps_source_definitions_separate_from_project_context() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"SharedReady","kind":"variable","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let source =
            "TYPE EnableFlag:BOOL; END_TYPE PROGRAM Main VAR Flag:EnableFlag; END_VAR Flag := Sh";
        let mut completion =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        completion.hints.clear();
        append_values(
            &mut completion,
            source,
            source.chars().count(),
            Dialect::Portable,
            "EnableFlag",
            &symbols,
            "TYPE EnableFlag:INT; END_TYPE",
        );
        assert_eq!(completion.hints[0].insert, "SharedReady");
    }
    #[test]
    fn global_constants_are_value_candidates_but_never_writable_binding_targets() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"SharedTrue","kind":"constant","scope":"GLOBAL","datatype":"BOOL","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"SharedNumber","kind":"constant","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":4,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let source = "PROGRAM Main VAR Flag:BOOL; END_VAR Flag := Sh";
        let mut values =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        values.hints.clear();
        append_values(
            &mut values,
            source,
            source.chars().count(),
            Dialect::Portable,
            "BOOL",
            &symbols,
            "",
        );
        assert_eq!(values.hints.len(), 1);
        assert_eq!(values.hints[0].insert, "SharedTrue");
        let mut targets =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        targets.hints.clear();
        append_binding(
            &mut targets,
            source,
            source.chars().count(),
            Dialect::Portable,
            "BOOL",
            &symbols,
            "",
        );
        assert!(targets.hints.is_empty());
    }
    #[test]
    fn global_struct_binding_fields_filter_type_preserve_receiver_and_respect_shadowing() {
        let symbols: Vec<crate::semantic::Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"PlantState","kind":"variable","scope":"GLOBAL","datatype":"State","location":{"source":"GVL","object":1,"line":3,"column":1,"message":"","code_line":""}},
            {"name":"FixedState","kind":"constant","scope":"GLOBAL","datatype":"State","location":{"source":"GVL","object":1,"line":4,"column":1,"message":"","code_line":""}},
            {"name":"State","kind":"type","scope":"GLOBAL","datatype":"type","signature":"STRUCT","parameters":[{"name":"Ready","datatype":"BOOL","direction":"STRUCT","location":{"source":"Types","object":2,"line":9,"column":1,"message":"","code_line":""}},{"name":"Count","datatype":"INT","direction":"STRUCT"}],"location":{"source":"Types","object":2,"line":8,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        for (suffix, expected) in [
            ("", "PlantState.Ready"),
            ("Pl", "PlantState.Ready"),
            ("plantstate.Re", "Ready"),
        ] {
            let source = format!("PROGRAM Main VAR timer:TON; END_VAR timer(Q => {suffix}");
            let mut completion =
                st_language::complete(&source, source.chars().count(), Dialect::Portable, false);
            completion.hints.clear();
            append_binding(
                &mut completion,
                &source,
                source.chars().count(),
                Dialect::Portable,
                "BOOL",
                &symbols,
                "",
            );
            assert_eq!(completion.hints.len(), 1, "{suffix}");
            assert_eq!(completion.hints[0].insert, expected);
            assert!(completion.hints[0].detail.contains("GVL:3"));
            assert!(completion.hints[0].detail.contains("Types:9"));
        }
        let source = "PROGRAM Main VAR timer:TON; PlantState:INT; END_VAR timer(Q => ";
        let mut completion =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        completion.hints.clear();
        append_binding(
            &mut completion,
            source,
            source.chars().count(),
            Dialect::Portable,
            "BOOL",
            &symbols,
            "",
        );
        assert!(completion.hints.is_empty());
    }
    #[test]
    fn candidates_include_public_source_declarations_but_not_pou_locals_or_programs() {
        let mut symbols = Vec::new();
        for (name, kind, scope, datatype) in [
            ("SHARED", "variable", "GLOBAL", "BOOL"),
            ("SCALE", "function", "GLOBAL", "REAL"),
            ("DRIVE", "functionBlock", "GLOBAL", "functionBlock"),
            ("TCOUNT", "type", "GLOBAL", "INT"),
            ("MAIN", "program", "GLOBAL", "program"),
            ("PRIVATE", "variable", "DRIVE", "BOOL"),
        ] {
            symbols.push(
                serde_json::json!({"name":name,"kind":kind,"scope":scope,"datatype":datatype,
                "signature":if name == "SCALE" { "SCALE(VALUE : REAL [VAR_INPUT]) : REAL" } else { "" },
                "location":{"source":"Library","object":2,"line":3,"column":1,
                    "message":"Declaration","code_line":"source"}}),
            );
        }
        let report = serde_json::from_value(serde_json::json!({"engine":"test","total":0,
            "diagnostics":[],"symbols":symbols}))
        .unwrap();
        let hints = candidates(&report);
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["SHARED", "SCALE", "DRIVE", "TCOUNT"]
        );
        assert!(hints[1].detail.contains("function · REAL"));
        assert!(hints[1].detail.contains("Library:3"));
        assert!(hints[1]
            .detail
            .contains("SCALE(VALUE : REAL [VAR_INPUT]) : REAL"));
        let mut result = st_language::complete("Sc", 2, Dialect::Portable, false);
        append(&mut result, "Sc", 2, Dialect::Portable, false, &hints);
        let hint = result
            .hints
            .iter()
            .find(|hint| hint.label == "SCALE")
            .unwrap();
        assert_eq!(hint.insert, "SCALE");
    }

    #[test]
    fn reuse_accepts_only_one_identifier_edit_in_executable_body() {
        let source = "VAR_GLOBAL Shared:BOOL; END_VAR\nPROGRAM Main\nVAR Local:BOOL; END_VAR\nLocal := Shared;\n\nEND_PROGRAM";
        assert!(compatible(source, source));
        assert!(compatible(
            source,
            &source.replace("Local := Shared", "Local := Sh")
        ));
        assert!(compatible(
            source,
            &source.replace("\n\nEND_PROGRAM", "\nSh\nEND_PROGRAM")
        ));
        assert!(!compatible(
            source,
            &source.replace("Shared:BOOL", "Other:BOOL")
        ));
        assert!(!compatible(
            source,
            &source.replace("Local:BOOL", "Local:INT")
        ));
        assert!(!compatible(
            source,
            &source.replace("PROGRAM Main", "PROGRAM Other")
        ));
        assert!(!compatible(
            source,
            &source.replace("Local := Shared;", "Local := NOT Shared;")
        ));
        assert!(!compatible(source, &source.replace("END_PROGRAM", "Sh")));
        assert!(!compatible(
            source,
            &source.replace("Shared;", "Shared.Other;")
        ));
        assert!(!compatible(
            "VAR_GLOBAL Name:BOOL; END_VAR\n",
            "VAR_GLOBAL Name:BOOL; END_VAR\nSh"
        ));
        let comment = source.replace("Local := Shared;", "(* Shared *)");
        assert!(!compatible(
            &comment,
            &comment.replace("(* Shared *)", "(* Sh *)")
        ));
        let literal = source.replace("Local := Shared;", "Local := 'Shared';");
        assert!(!compatible(&literal, &literal.replace("'Shared'", "'Sh'")));
    }

    fn complete(source: &str, explicit: bool) -> Completion {
        let mut result =
            st_language::complete(source, source.chars().count(), Dialect::Portable, explicit);
        append(
            &mut result,
            source,
            source.chars().count(),
            Dialect::Portable,
            explicit,
            &[Hint {
                label: "Shared".into(),
                detail: "BOOL · Globals".into(),
                insert: "Shared".into(),
            }],
        );
        result
    }
    #[test]
    fn globals_follow_prefix_and_leave_local_shadowing_intact() {
        assert!(complete("Sh", false)
            .hints
            .iter()
            .any(|h| h.label == "Shared"));
        assert!(!complete("S", false)
            .hints
            .iter()
            .any(|h| h.label == "Shared"));
        assert!(complete("S", true)
            .hints
            .iter()
            .any(|h| h.label == "Shared"));
        let result = complete("PROGRAM Main VAR Shared:INT; END_VAR Sh", false);
        let rows: Vec<_> = result
            .hints
            .iter()
            .filter(|h| h.label.eq_ignore_ascii_case("Shared"))
            .collect();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].detail.contains("INT"));
    }
    #[test]
    fn globals_are_not_offered_in_comments_strings_numbers_or_members() {
        for source in ["(* Sh", "'Sh", "12", "Drive.Sh", "Drive. Sh", "// Sh"] {
            assert!(
                !complete(source, true)
                    .hints
                    .iter()
                    .any(|h| h.label == "Shared"),
                "{source}"
            );
        }
    }
}
