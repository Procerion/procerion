//! Lexical call position paired with analyzed user-function signatures.
use crate::semantic::Symbol;
use st_language::{Dialect, Kind};

#[derive(Clone, PartialEq, Eq)]
pub struct Calls {
    pub source_declarations: String,
    pub context_declarations: String,
    pub functions: Vec<Symbol>,
}
impl Calls {
    pub fn new(source: &str, context: &str, functions: Vec<Symbol>) -> Option<Self> {
        Some(Self {
            source_declarations: declarations(source)?,
            context_declarations: declarations(context)?,
            functions,
        })
    }
}

// Bounded header recognition is shared with private source-only type lookup.
pub(super) fn header_end(
    source: &str,
    tokens: &[st_language::Token],
    start: usize,
) -> Option<usize> {
    let keyword = &source[tokens.get(start)?.bytes.clone()];
    if !matches!(
        keyword.to_ascii_uppercase().as_str(),
        "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK"
    ) {
        return None;
    }
    let header: Vec<_> = tokens[start + 1..]
        .iter()
        .filter(|token| !matches!(token.kind, Kind::Whitespace | Kind::Comment))
        .take(6)
        .collect();
    let name = header.first()?;
    if name.kind != Kind::Identifier {
        return None;
    }
    if !keyword.eq_ignore_ascii_case("FUNCTION") {
        return Some(name.bytes.end);
    }
    if &source[header.get(1)?.bytes.clone()] != ":" {
        return None;
    }
    let datatype = header.get(2)?;
    if !matches!(datatype.kind, Kind::Identifier | Kind::Type) {
        return None;
    }
    if header
        .get(3)
        .is_some_and(|token| &source[token.bytes.clone()] == "(")
    {
        if !matches!(
            source[datatype.bytes.clone()].to_ascii_uppercase().as_str(),
            "STRING" | "WSTRING"
        ) {
            return None;
        }
        let length = header.get(4)?;
        let close = header.get(5)?;
        if length.kind != Kind::Number
            || source[length.bytes.clone()]
                .parse::<u16>()
                .ok()
                .is_none_or(|value| value == 0)
            || &source[close.bytes.clone()] != ")"
        {
            return None;
        }
        return Some(close.bytes.end);
    }
    if header
        .get(3)
        .is_some_and(|token| matches!(&source[token.bytes.clone()], "[" | "."))
    {
        return None;
    }
    Some(datatype.bytes.end)
}

/// Preserve declaration tokens and source identities; omit only executable POU bodies.
/// This is a cache guard, not a parser or validation of the edited program.
pub fn declarations(source: &str) -> Option<String> {
    let mut result = String::new();
    let mut pou = false;
    let mut body = false;
    let mut header = None;
    let tokens = st_language::lex(source, Dialect::Portable);
    for (index, token) in tokens.iter().enumerate() {
        let text = &source[token.bytes.clone()];
        if token.kind == Kind::Whitespace {
            continue;
        }
        if token.kind == Kind::Keyword {
            match text.to_uppercase().as_str() {
                "PROGRAM" | "FUNCTION" | "FUNCTION_BLOCK" => {
                    if pou {
                        return None;
                    }
                    pou = true;
                    body = false;
                    header = Some(header_end(source, &tokens, index)?);
                }
                "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "VAR_EXTERNAL" => {
                    body = false
                }
                "VAR_GLOBAL" | "TYPE" if body => return None,
                "END_VAR" => {
                    result.push_str(&format!("{}:{text}", text.len()));
                    body = pou;
                    continue;
                }
                "END_PROGRAM" | "END_FUNCTION" | "END_FUNCTION_BLOCK" => {
                    if !pou {
                        return None;
                    }
                    pou = false;
                    body = false;
                }
                _ => {}
            }
        }
        if !body {
            result.push_str(&format!("{}:{text}", text.len()));
        }
        if pou && header == Some(token.bytes.end) {
            body = true;
            header = None;
        }
    }
    if pou {
        None
    } else {
        Some(result)
    }
}

pub struct Help {
    pub signature: String,
    pub parameter: Option<String>,
    pub arguments: Vec<st_language::Hint>,
}

fn member_block<'a>(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &'a [Symbol],
    replace: &std::ops::Range<usize>,
) -> Option<&'a Symbol> {
    let byte = st_language::char_to_byte(source, cursor);
    let tokens = st_language::lex(source, dialect);
    if tokens.iter().any(|t| {
        matches!(t.kind, Kind::Comment | Kind::String | Kind::Number)
            && t.bytes.start < byte
            && byte <= t.bytes.end
    }) {
        return None;
    }
    let before: Vec<_> = tokens
        .iter()
        .filter(|t| {
            t.bytes.end <= replace.start && !matches!(t.kind, Kind::Comment | Kind::Whitespace)
        })
        .collect();
    let text = |token: &st_language::Token| &source[token.bytes.clone()];
    if before.last().is_none_or(|token| text(token) != ".") {
        return None;
    }
    let locals = st_language::local_variable_info(source, cursor, dialect);
    let variable_type = |name: &str| -> Option<&str> {
        let matches: Vec<_> = locals
            .iter()
            .filter(|local| local.name.eq_ignore_ascii_case(name))
            .collect();
        match matches.as_slice() {
            [local] => Some(local.declared_type.as_str()),
            [] => {
                let globals: Vec<_> = symbols
                    .iter()
                    .filter(|s| {
                        matches!(s.kind.as_str(), "variable" | "constant")
                            && s.scope == "GLOBAL"
                            && s.name.eq_ignore_ascii_case(name)
                    })
                    .collect();
                match globals.as_slice() {
                    [global] => Some(global.datatype.as_str()),
                    _ => None,
                }
            }
            _ => None,
        }
    };
    let mut path = Vec::new();
    let mut index = before.len() - 1;
    loop {
        let mut receiver_index = index.checked_sub(1)?;
        let indexed = if text(before[receiver_index]) == "]" {
            let close = receiver_index;
            let open = before[..close]
                .iter()
                .rposition(|token| text(token) == "[")?;
            receiver_index = open.checked_sub(1)?;
            let parts = &before[open + 1..close];
            let literal = match parts {
                [variable] if variable.kind == Kind::Identifier => {
                    if !Symbol::integer_type(symbols, variable_type(text(variable))?) {
                        return None;
                    }
                    None
                }
                [number] if number.kind == Kind::Number => Some(text(number).parse::<i64>().ok()?),
                [sign, number]
                    if matches!(text(sign), "+" | "-") && number.kind == Kind::Number =>
                {
                    Some(
                        format!("{}{}", text(sign), text(number))
                            .parse::<i64>()
                            .ok()?,
                    )
                }
                _ => return None,
            };
            Some(literal)
        } else {
            None
        };
        let receiver = before[receiver_index];
        if receiver.kind != Kind::Identifier || path.len() >= 16 {
            return None;
        }
        path.push((text(receiver), indexed));
        index = receiver_index;
        if index > 0 && text(before[index - 1]) == "." {
            index -= 1;
        } else {
            break;
        }
    }
    path.reverse();
    let mut datatype = variable_type(path[0].0)?.to_owned();
    let mut block = None;
    for step in 0..path.len() {
        let element;
        let current = if let Some(literal) = path[step].1 {
            let array = Symbol::array_type(symbols, &datatype)?;
            element = array.element_at(literal)?.to_owned();
            Symbol::member_type(symbols, &element)?
        } else {
            Symbol::member_type(symbols, &datatype)?
        };
        if let Some((member, _)) = path.get(step + 1) {
            let fields: Vec<_> = current
                .parameters
                .iter()
                .filter(|field| field.name.eq_ignore_ascii_case(member))
                .collect();
            datatype = match fields.as_slice() {
                [field] => field.datatype.clone(),
                _ => return None,
            };
        }
        block = Some(current);
    }
    let block = block?;
    Some(block)
}

/// Resolve a member on the left of := or a comparison using guarded analyzed interfaces.
pub fn member_value_type(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[Symbol],
) -> Option<String> {
    let byte = st_language::char_to_byte(source, cursor);
    let completion = st_language::complete(source, cursor, dialect, true);
    let all = st_language::lex(source, dialect);
    if all.iter().any(|token| {
        matches!(token.kind, Kind::Comment | Kind::String | Kind::Number)
            && token.bytes.start < byte
            && byte <= token.bytes.end
    }) {
        return None;
    }
    let before: Vec<_> = all
        .iter()
        .filter(|token| {
            token.bytes.end <= completion.replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let text = |index: usize| &source[before[index].bytes.clone()];
    let mut operator = before.len().checked_sub(1)?;
    let last = text(operator);
    let previous = operator.checked_sub(1).map(text);
    let assignment = matches!((previous, last), (Some(":"), "="));
    if assignment {
        operator -= 1;
    } else if matches!((previous, last), (Some("="), "=" | ">")) {
        return None;
    } else if matches!((previous, last), (Some("<"), ">" | "=") | (Some(">"), "=")) {
        operator -= 1;
    } else if !matches!(last, "=" | "<>" | "<" | "<=" | ">" | ">=") {
        return None;
    }
    let target_index = operator.checked_sub(1)?;
    let target = before[target_index];
    if target.kind != Kind::Identifier {
        return None;
    }
    if !assignment {
        let root = st_language::member_path_start(source, &before, target_index)?;
        if root.checked_sub(1).is_some_and(|index| {
            matches!(
                text(index).to_ascii_uppercase().as_str(),
                "+" | "-" | "*" | "/" | "MOD"
            )
        }) {
            return None;
        }
    }
    let target_cursor = source[..target.bytes.end].chars().count();
    member_info(source, target_cursor, dialect, symbols).map(|symbol| symbol.datatype)
}

pub fn members(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[Symbol],
    replace: std::ops::Range<usize>,
) -> Option<Vec<st_language::Hint>> {
    let block = member_block(source, cursor, dialect, symbols, &replace)?;
    let byte = st_language::char_to_byte(source, cursor);
    let prefix = source.get(replace.start..byte)?.to_uppercase();
    Some(
        block
            .parameters
            .iter()
            .filter(|parameter| parameter.name.to_uppercase().starts_with(&prefix))
            .map(|parameter| st_language::Hint {
                label: parameter.name.clone(),
                insert: parameter.name.clone(),
                detail: format!(
                    "{} · {} · analyzed member · {}",
                    parameter.datatype, parameter.direction, block.name
                ),
            })
            .collect(),
    )
}

pub fn member_info(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    symbols: &[Symbol],
) -> Option<Symbol> {
    let completion = st_language::complete(source, cursor, dialect, true);
    let block = member_block(source, cursor, dialect, symbols, &completion.replace)?;
    let name = &source[completion.replace];
    let parameter = block
        .parameters
        .iter()
        .find(|parameter| parameter.name.eq_ignore_ascii_case(name))?;
    Some(Symbol::member(block, parameter))
}

pub fn at(source: &str, cursor: usize, dialect: Dialect, functions: &[Symbol]) -> Option<Help> {
    let cursor = st_language::char_to_byte(source, cursor);
    let tokens = st_language::lex(source, dialect);
    if tokens
        .iter()
        .any(|t| t.kind == Kind::Comment && t.bytes.start < cursor && cursor <= t.bytes.end)
    {
        return None;
    }
    let tokens: Vec<_> = tokens
        .iter()
        .filter(|t| t.bytes.start < cursor && !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let locals =
        st_language::local_variable_info(source, source[..cursor].chars().count(), dialect);
    let resolve = |name: &str| {
        let block = |datatype: &str| {
            functions.iter().find(|symbol| {
                symbol.kind == "functionBlock" && symbol.name.eq_ignore_ascii_case(datatype.trim())
            })
        };
        if let Some(local) = locals
            .iter()
            .find(|local| local.name.eq_ignore_ascii_case(name))
        {
            return block(&local.declared_type);
        }
        if let Some(global) = functions.iter().find(|symbol| {
            symbol.kind == "variable"
                && symbol.scope == "GLOBAL"
                && symbol.name.eq_ignore_ascii_case(name)
        }) {
            return block(&global.datatype);
        }
        functions
            .iter()
            .find(|symbol| symbol.kind == "function" && symbol.name.eq_ignore_ascii_case(name))
    };
    let mut stack = Vec::new();
    let mut brackets = 0usize;
    for (index, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Operator {
            continue;
        }
        match text(index) {
            "[" => brackets += 1,
            "]" => brackets = brackets.saturating_sub(1),
            "(" => {
                let function = index.checked_sub(1).and_then(|previous| {
                    if tokens[previous].kind != Kind::Identifier {
                        return None;
                    }
                    if previous
                        .checked_sub(1)
                        .is_some_and(|before| text(before) == ".")
                    {
                        let receiver_cursor = source[..tokens[previous].bytes.end].chars().count();
                        let member = member_info(source, receiver_cursor, dialect, functions)?;
                        let blocks: Vec<_> = functions
                            .iter()
                            .filter(|symbol| {
                                symbol.kind == "functionBlock"
                                    && symbol.name.eq_ignore_ascii_case(member.datatype.trim())
                            })
                            .collect();
                        match blocks.as_slice() {
                            [block] => Some(*block),
                            _ => None,
                        }
                    } else {
                        resolve(text(previous))
                    }
                });
                let mut name_start = index.saturating_sub(1);
                let mut components = 1;
                while name_start >= 2
                    && text(name_start - 1) == "."
                    && tokens[name_start - 2].kind == Kind::Identifier
                    && components < 16
                {
                    name_start -= 2;
                    components += 1;
                }
                let called_name = (name_start..index).map(text).collect::<String>();
                stack.push((
                    function,
                    0usize,
                    brackets,
                    index + 1,
                    called_name,
                    Vec::<String>::new(),
                ));
            }
            ")" => {
                stack.pop();
            }
            "," => {
                if let Some((function, argument, depth, start, _, used)) = stack.last_mut() {
                    if *depth == brackets {
                        let named = *start + 2 < index
                            && matches!(
                                (text(*start + 1), text(*start + 2)),
                                (":", "=") | ("=", ">")
                            );
                        if named {
                            used.push(text(*start).to_owned());
                        } else if let Some(parameter) =
                            function.and_then(|f| f.parameters.get(*argument))
                        {
                            used.push(parameter.name.clone());
                        }
                        *argument += 1;
                        *start = index + 1;
                    }
                }
            }
            _ => {}
        }
    }
    let (function, argument, _, start, called_name, used) = stack.last()?;
    let function = (*function)?;
    let named = if *start + 2 < tokens.len()
        && matches!(
            (text(*start + 1), text(*start + 2)),
            (":", "=") | ("=", ">")
        ) {
        Some(text(*start))
    } else {
        None
    };
    let parameter = if let Some(name) = named {
        function
            .parameters
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
    } else {
        function.parameters.get(*argument)
    };
    Some(Help {
        arguments: if tokens.len() == *start
            || (tokens.len() == *start + 1 && tokens[*start].kind == Kind::Identifier)
        {
            function
                .parameters
                .iter()
                .filter(|p| !used.iter().any(|name| name.eq_ignore_ascii_case(&p.name)))
                .map(|p| {
                    let operator = if p.direction == "VAR_OUTPUT" {
                        "=>"
                    } else {
                        ":="
                    };
                    st_language::Hint {
                        label: format!("{} {operator}", p.name),
                        insert: format!("{} {operator} ", p.name),
                        detail: format!(
                            "{} · {} · analyzed argument · {}",
                            p.datatype, p.direction, function.name
                        ),
                    }
                })
                .collect()
        } else {
            Vec::new()
        },
        signature: if called_name.eq_ignore_ascii_case(&function.name) {
            function.signature.clone()
        } else {
            format!("{called_name} · {}", function.signature)
        },
        parameter: parameter.map(|p| format!("{} : {} [{}]", p.name, p.datatype, p.direction)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn function(name: &str) -> Symbol {
        serde_json::from_value(serde_json::json!({"name":name,"kind":"function","scope":"GLOBAL",
            "datatype":"INT","signature":format!("{name}(A:INT, B:INT):INT"),
            "parameters":[{"name":"A","datatype":"INT","direction":"VAR_INPUT"},
                {"name":"B","datatype":"INT","direction":"VAR_INPUT"}],
            "location":{"source":"Helpers","object":1,"line":1,"column":1,"message":"","code_line":""}})).unwrap()
    }
    #[test]
    fn declaration_snapshots_ignore_varless_bodies_but_preserve_headers_and_var_blocks() {
        for (header, end) in [
            ("PROGRAM Main", "END_PROGRAM"),
            ("FUNCTION_BLOCK FB_Test", "END_FUNCTION_BLOCK"),
            ("FUNCTION Test:BOOL", "END_FUNCTION"),
            ("FUNCTION Label:STRING(80)", "END_FUNCTION"),
        ] {
            let before = format!("{header}\n{end}");
            let after = format!("{header}\nGlobalFlags[0]:=TRUE;\n{end}");
            assert_eq!(declarations(&before), declarations(&after), "{header}");
            assert!(declarations(&before).is_some());
        }
        assert_ne!(
            declarations("FUNCTION Test:BOOL END_FUNCTION"),
            declarations("FUNCTION Test:INT END_FUNCTION")
        );
        assert_ne!(
            declarations("PROGRAM Main END_PROGRAM"),
            declarations("PROGRAM Other END_PROGRAM")
        );
        assert_ne!(
            declarations("PROGRAM Main VAR Index:INT; END_VAR END_PROGRAM"),
            declarations("PROGRAM Main VAR Index:BOOL; END_VAR END_PROGRAM")
        );
    }
    #[test]
    fn nested_fb_signature_help_tracks_named_arguments_and_full_receiver() {
        let mut plant = function("Plant");
        plant.kind = "type".into();
        plant.signature = "STRUCT".into();
        plant.parameters.truncate(1);
        plant.parameters[0].name = "Controller".into();
        plant.parameters[0].datatype = "Drive".into();
        plant.parameters[0].direction = "STRUCT".into();
        let mut drive = function("Drive");
        drive.kind = "functionBlock".into();
        drive.parameters[1].direction = "VAR_OUTPUT".into();
        let symbols = vec![plant, drive];
        let declarations = "PROGRAM Main VAR plant:Plant; END_VAR ";
        for (suffix, expected) in [
            ("plant.Controller(", "A"),
            ("plant.Controller(A := 1, B => ", "B"),
        ] {
            let source = format!("{declarations}{suffix}");
            let help = at(&source, source.chars().count(), Dialect::Portable, &symbols).unwrap();
            assert!(help.signature.starts_with("plant.Controller · Drive("));
            assert!(help.parameter.unwrap().starts_with(expected));
        }
        let source = format!("{declarations}plant.Controller(A := 1, ");
        let help = at(&source, source.chars().count(), Dialect::Portable, &symbols).unwrap();
        assert_eq!(help.arguments.len(), 1);
        assert_eq!(help.arguments[0].insert, "B => ");
    }
    #[test]
    fn nested_signature_help_rejects_unknown_scalar_private_and_indexed_receivers() {
        let mut plant = function("Plant");
        plant.kind = "type".into();
        plant.signature = "STRUCT".into();
        plant.parameters.truncate(1);
        plant.parameters[0].name = "Value".into();
        plant.parameters[0].datatype = "INT".into();
        let symbols = vec![plant];
        for suffix in ["plant.Missing(", "plant.Value(", "plant[0].Value("] {
            let source = format!("PROGRAM Main VAR plant:Plant; END_VAR {suffix}");
            assert!(
                at(&source, source.chars().count(), Dialect::Portable, &symbols).is_none(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn analyzed_nested_members_preserve_the_final_type_and_source_location() {
        let symbols: Vec<Symbol> = serde_json::from_value(serde_json::json!([
            {"name":"Plant","kind":"type","scope":"GLOBAL","datatype":"type","signature":"STRUCT","parameters":[{"name":"Unit","datatype":"Pump","direction":"STRUCT"}],"location":{"source":"Types","object":1,"line":1,"column":1,"message":"","code_line":""}},
            {"name":"Pump","kind":"type","scope":"GLOBAL","datatype":"type","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT","location":{"source":"Types","object":1,"line":4,"column":5,"message":"","code_line":""}}],"location":{"source":"Types","object":1,"line":2,"column":1,"message":"","code_line":""}}
        ])).unwrap();
        let source = "PROGRAM Main VAR plant:Plant; END_VAR plant.Unit.Enabled";
        let info =
            member_info(source, source.chars().count(), Dialect::Portable, &symbols).unwrap();
        assert_eq!(info.datatype, "BOOL");
        assert_eq!(info.scope, "Pump");
        assert_eq!(info.member_location.unwrap().line, 4);
        let source = "PROGRAM Main VAR plant:Plant; END_VAR plant.Missing.Enabled";
        assert!(member_info(source, source.chars().count(), Dialect::Portable, &symbols).is_none());
    }
    #[test]
    fn analyzed_structure_fields_resolve_local_instance_type_and_prefix() {
        let mut datatype = function("MyType");
        datatype.kind = "type".into();
        datatype.signature = "STRUCT".into();
        datatype.parameters.truncate(1);
        datatype.parameters[0].name = "ENABLED".into();
        datatype.parameters[0].datatype = "BOOL".into();
        datatype.parameters[0].direction = "STRUCT".into();
        let symbols = vec![datatype];
        let mut source = "PROGRAM Main VAR b:MyType; END_VAR b.en".to_owned();
        let completion =
            st_language::complete(&source, source.chars().count(), Dialect::Portable, false);
        let rows = members(
            &source,
            source.chars().count(),
            Dialect::Portable,
            &symbols,
            completion.replace.clone(),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].insert, "ENABLED");
        assert!(rows[0].detail.contains("BOOL"));
        st_language::apply_completion(&mut source, completion.replace, &rows[0].insert);
        assert!(source.ends_with("b.ENABLED"));
        let shadow = source.replace("b:MyType", "b:BOOL");
        let completion =
            st_language::complete(&shadow, shadow.chars().count(), Dialect::Portable, true);
        assert!(members(
            &shadow,
            shadow.chars().count(),
            Dialect::Portable,
            &symbols,
            completion.replace
        )
        .is_none());
    }
    #[test]
    fn analyzed_members_filter_prefix_and_preserve_receiver_and_scope() {
        let mut block = function("Drive");
        block.kind = "functionBlock".into();
        block.parameters[1].name = "BETA".into();
        let mut global = function("Motor");
        global.kind = "variable".into();
        global.datatype = "Drive".into();
        let symbols = vec![block, global];
        let source = "(* \u{f8} *)\nPROGRAM Main VAR Motor:Drive; END_VAR Motor.BeTa";
        let cursor = source[..source.find("BeTa").unwrap() + 2].chars().count();
        let completion = st_language::complete(source, cursor, Dialect::Portable, false);
        let rows = members(
            source,
            cursor,
            Dialect::Portable,
            &symbols,
            completion.replace.clone(),
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].insert, "BETA");
        assert!(rows[0].detail.contains("INT"));
        let mut edited = source.to_owned();
        st_language::apply_completion(&mut edited, completion.replace, &rows[0].insert);
        assert!(edited.ends_with("Motor.BETA"));
        let info = member_info(source, cursor, Dialect::Portable, &symbols).unwrap();
        assert_eq!(info.name, "BETA");
        assert_eq!(info.kind, "member");
        assert_eq!(info.scope, "Drive");
        assert_eq!(info.datatype, "INT");
        assert_eq!(info.signature, "VAR_INPUT");
        assert!(member_info(
            &source.replace("BeTa", "Hidden"),
            cursor,
            Dialect::Portable,
            &symbols
        )
        .is_none());
        for source in [
            "PROGRAM Main VAR Other:BOOL; END_VAR Motor.",
            "PROGRAM Main VAR Motor:Drive; END_VAR Motor.",
        ] {
            let completion = st_language::complete(source, source.len(), Dialect::Portable, true);
            assert_eq!(
                members(
                    source,
                    source.len(),
                    Dialect::Portable,
                    &symbols,
                    completion.replace
                )
                .unwrap()
                .len(),
                2
            );
        }
        for source in [
            "PROGRAM Main VAR Motor:INT; END_VAR Motor.",
            "Motor.Child.",
            "(* Motor.",
            "'Motor.",
        ] {
            let completion = st_language::complete(source, source.len(), Dialect::Portable, true);
            assert!(
                members(
                    source,
                    source.len(),
                    Dialect::Portable,
                    &symbols,
                    completion.replace
                )
                .is_none(),
                "{source}"
            );
        }
    }

    #[test]
    fn named_argument_candidates_skip_used_arguments_and_expression_positions() {
        let functions = vec![function("Mix"), function("Inner")];
        for source in ["Mix(a := Inner(1,2), ", "Mix(1, "] {
            let help = at(source, source.len(), Dialect::Portable, &functions).unwrap();
            assert_eq!(help.arguments.len(), 1);
            assert_eq!(help.arguments[0].label, "B :=");
            assert_eq!(help.arguments[0].insert, "B := ");
        }
        for source in [
            "Mix(A := Value + ",
            "Mix(Values[1, ",
            "Mix('text",
            "Mix(A := 1, B := ",
        ] {
            assert!(
                at(source, source.len(), Dialect::Portable, &functions)
                    .unwrap()
                    .arguments
                    .is_empty(),
                "{source}"
            );
        }
        let mut function = function("Block");
        function.parameters[1].direction = "VAR_OUTPUT".into();
        let help = at("Block(", 6, Dialect::Portable, &[function]).unwrap();
        assert_eq!(help.arguments[1].label, "B =>");
        assert_eq!(help.arguments[1].insert, "B => ");
    }

    #[test]
    fn block_instances_resolve_local_and_global_types_with_local_shadowing() {
        let mut block = function("Drive");
        block.kind = "functionBlock".into();
        block.signature = "DRIVE(Enable:BOOL, Ready:BOOL)".into();
        block.parameters[0].name = "ENABLE".into();
        block.parameters[0].datatype = "BOOL".into();
        block.parameters[1].name = "READY".into();
        block.parameters[1].datatype = "BOOL".into();
        block.parameters[1].direction = "VAR_OUTPUT".into();
        let mut global = function("Motor");
        global.kind = "variable".into();
        global.datatype = "DRIVE".into();
        let symbols = vec![block, global];
        for source in [
            "PROGRAM Main VAR Motor:Drive; END_VAR Motor(Enable := ",
            "PROGRAM Main VAR Local:BOOL; END_VAR Motor(Enable := ",
        ] {
            let help = at(source, source.len(), Dialect::Portable, &symbols).unwrap();
            assert!(help.signature.starts_with("Motor · DRIVE("));
            assert!(help.parameter.unwrap().starts_with("ENABLE : BOOL"));
        }
        let source = "PROGRAM Main VAR Motor:Drive; END_VAR Motor(Ready => ";
        assert!(at(source, source.len(), Dialect::Portable, &symbols)
            .unwrap()
            .parameter
            .unwrap()
            .contains("VAR_OUTPUT"));
        for source in [
            "PROGRAM Main VAR Motor:INT; END_VAR Motor(",
            "PROGRAM Main VAR Motors:ARRAY[1..2] OF Drive; END_VAR Motors(",
            "Drive(",
        ] {
            assert!(
                at(source, source.len(), Dialect::Portable, &symbols).is_none(),
                "{source}"
            );
        }
    }

    #[test]
    fn signature_cache_allows_unfinished_calls_but_rejects_changed_declarations() {
        let source = "PROGRAM Main\nVAR Result:INT; END_VAR\nResult:=Mix(1,2);\nEND_PROGRAM";
        let context = format!("(* object 1 *)\nFUNCTION Mix:INT VAR_INPUT A,B:INT; END_VAR Mix:=A+B; END_FUNCTION\n{source}");
        let calls = Calls::new(source, &context, vec![function("Mix")]).unwrap();
        let edited = source.replace("Mix(1,2);", "Mix(1, ");
        assert_eq!(declarations(&edited).unwrap(), calls.source_declarations);
        assert_eq!(
            declarations(&context.replace(source, &edited)).unwrap(),
            calls.context_declarations
        );
        let cursor = edited.find("Mix(1, ").unwrap() + "Mix(1, ".len();
        let help = at(&edited, cursor, Dialect::Portable, &calls.functions).unwrap();
        assert!(help.parameter.unwrap().starts_with("B :"));
        for changed in [
            context.replace("A,B:INT", "A,B:REAL"),
            context.replace("Result:INT", "Result:BOOL"),
            context.replace("PROGRAM Main", "PROGRAM Other"),
            context.replace("object 1", "object 2"),
        ] {
            assert_ne!(
                declarations(&changed).as_ref(),
                Some(&calls.context_declarations)
            );
        }
        assert!(declarations(&source.replace("END_PROGRAM", "")).is_none());
        assert!(
            declarations(&source.replace("Result:=", "FUNCTION Intruder:INT Result:=")).is_none()
        );
    }

    #[test]
    fn nested_calls_arrays_and_strings_do_not_shift_outer_argument() {
        let functions = vec![function("Mix"), function("Inner")];
        for source in ["Mix(Inner(1,2), ", "Mix(Values[1,2], ", "Mix('a,b', "] {
            let help = at(
                source,
                source.chars().count(),
                Dialect::Portable,
                &functions,
            )
            .unwrap();
            assert!(help.signature.starts_with("Mix("));
            assert!(help.parameter.unwrap().starts_with("B :"));
        }
        let source = "Mix(Inner(1, ";
        assert!(at(source, source.len(), Dialect::Portable, &functions)
            .unwrap()
            .signature
            .starts_with("Inner("));
    }
    #[test]
    fn named_parameters_comments_members_and_shadowing_are_handled_conservatively() {
        let functions = vec![function("Mix")];
        let source = "Mix(B := ";
        assert!(at(source, source.len(), Dialect::Portable, &functions)
            .unwrap()
            .parameter
            .unwrap()
            .starts_with("B :"));
        for source in [
            "Device.Mix(",
            "Mix( (* note",
            "Mix(1,2)",
            "PROGRAM Main VAR Mix:INT; END_VAR Mix(",
        ] {
            assert!(
                at(source, source.len(), Dialect::Portable, &functions).is_none(),
                "{source}"
            );
        }
    }
}

#[cfg(test)]
mod alias_member_tests {
    use super::*;
    #[test]
    fn analyzed_alias_members_keep_original_field_identity() {
        let symbols:Vec<Symbol>=serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT","location":{"source":"Types","object":0,"line":2,"column":5,"message":"","code_line":"Enabled:BOOL;"}}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":"TYPE Data:"}},
            {"name":"Alias","kind":"type","scope":"GLOBAL","datatype":"Alias","alias_of":"Data","location":{"source":"Types","object":0,"line":5,"column":1,"message":"","code_line":"Alias:Data;"}}
        ])).unwrap();
        let source = "PROGRAM Main VAR b:Alias; END_VAR b.Enabled";
        let info =
            member_info(source, source.chars().count(), Dialect::Portable, &symbols).unwrap();
        assert_eq!(info.scope, "Data");
        assert_eq!(info.datatype, "BOOL");
        assert_eq!(info.member_location.unwrap().line, 2);
    }
}

#[cfg(test)]
mod global_index_tests {
    use super::*;
    fn symbols() -> Vec<Symbol> {
        serde_json::from_value(serde_json::json!([
            {"name":"Data","kind":"type","scope":"GLOBAL","datatype":"Data","signature":"STRUCT","parameters":[{"name":"Enabled","datatype":"BOOL","direction":"STRUCT"},{"name":"Name","datatype":"STRING","direction":"STRUCT"}],"location":{"source":"Types","object":0,"line":1,"column":6,"message":"","code_line":""}},
            {"name":"DataArray","kind":"type","scope":"GLOBAL","datatype":"DataArray","array_element":"Data","array_bounds":[0,2],"location":{"source":"Types","object":0,"line":2,"column":1,"message":"","code_line":""}},
            {"name":"CurrentIndex","kind":"variable","scope":"GLOBAL","datatype":"INT","location":{"source":"GVL","object":1,"line":1,"column":1,"message":"","code_line":""}},
            {"name":"SharedSensors","kind":"variable","scope":"GLOBAL","datatype":"__INLINE_ARRAY","array_element":"Data","array_bounds":[0,2],"location":{"source":"GVL","object":1,"line":2,"column":1,"message":"","code_line":""}}
        ])).unwrap()
    }
    #[test]
    fn analyzed_array_comparisons_follow_member_type_but_not_computed_expressions() {
        for operator in ["=", "<>", "<", "<=", ">", ">="] {
            let source=format!("PROGRAM Main VAR Sensors:DataArray; END_VAR IF Sensors[CurrentIndex].Enabled {operator} ");
            assert_eq!(
                member_value_type(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    &symbols()
                )
                .as_deref(),
                Some("BOOL")
            );
        }
        for suffix in [
            "1 + Sensors[CurrentIndex].Enabled = ",
            "1 * SharedSensors[CurrentIndex].Enabled = ",
            "Sensors[CurrentIndex].Enabled == ",
            "Sensors[CurrentIndex].Enabled => ",
        ] {
            let source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {suffix}");
            assert!(
                member_value_type(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    &symbols()
                )
                .is_none(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn indexed_assignment_types_require_a_known_member_and_assignment_context() {
        for (suffix, expected) in [
            ("Sensors[CurrentIndex].Enabled := ", "BOOL"),
            ("Sensors[CurrentIndex].Name := ", "STRING"),
            ("SharedSensors[CurrentIndex].Enabled := T", "BOOL"),
        ] {
            let source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {suffix}");
            assert_eq!(
                member_value_type(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    &symbols()
                )
                .as_deref(),
                Some(expected)
            );
        }
        for suffix in [
            "Sensors[CurrentIndex].Missing := ",
            "Sensors[Unknown].Enabled := ",
            "Sensors[3].Enabled := ",
            "Sensors[CurrentIndex].Enabled => ",
            "(* Sensors[CurrentIndex].Enabled := ",
            "'Sensors[CurrentIndex].Enabled := ",
            "Sensors[CurrentIndex].Enabled := 1",
        ] {
            let source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {suffix}");
            assert!(
                member_value_type(
                    &source,
                    source.chars().count(),
                    Dialect::Portable,
                    &symbols()
                )
                .is_none(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn global_integer_indices_and_global_inline_arrays_offer_analyzed_fields() {
        for tail in ["Sensors[CurrentIndex].", "SharedSensors[CurrentIndex]."] {
            let source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {tail}");
            let completion =
                st_language::complete(&source, source.chars().count(), Dialect::Portable, false);
            let hints = members(
                &source,
                source.chars().count(),
                Dialect::Portable,
                &symbols(),
                completion.replace,
            )
            .unwrap();
            assert_eq!(hints[0].insert, "Enabled");
        }
    }
    #[test]
    fn local_non_integer_shadowing_ambiguous_indices_and_bounds_fail_closed() {
        for tail in [
            "Sensors[Unknown].",
            "Sensors[3].",
            "Sensors[CurrentIndex+1].",
        ] {
            let source = format!("PROGRAM Main VAR Sensors:DataArray; END_VAR {tail}");
            let completion =
                st_language::complete(&source, source.chars().count(), Dialect::Portable, false);
            assert!(members(
                &source,
                source.chars().count(),
                Dialect::Portable,
                &symbols(),
                completion.replace
            )
            .is_none());
        }
        let source =
            "PROGRAM Main VAR Sensors:DataArray; CurrentIndex:BOOL; END_VAR Sensors[CurrentIndex].";
        let completion =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        assert!(members(
            source,
            source.chars().count(),
            Dialect::Portable,
            &symbols(),
            completion.replace
        )
        .is_none());
        let mut ambiguous = symbols();
        ambiguous.push(ambiguous[2].clone());
        let source = "PROGRAM Main VAR Sensors:DataArray; END_VAR Sensors[CurrentIndex].";
        let completion =
            st_language::complete(source, source.chars().count(), Dialect::Portable, false);
        assert!(members(
            source,
            source.chars().count(),
            Dialect::Portable,
            &ambiguous,
            completion.replace
        )
        .is_none());
    }
}
