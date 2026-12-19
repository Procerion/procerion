//! Direct STRUCT initializers and source-defined FB named arguments.
use crate::{Dialect, Hint, Kind};
struct Port {
    name: String,
    datatype: String,
    section: String,
    standard: bool,
}
fn ports(source: &str, datatype: &str, dialect: Dialect) -> Option<Vec<Port>> {
    let tokens = crate::lex(source, dialect);
    let (_, fields) = crate::members::resolve_type(source, &tokens, datatype)?;
    Some(
        fields?
            .into_iter()
            .map(|field| Port {
                name: source[field.bytes].into(),
                datatype: field.detail,
                section: field.section,
                standard: false,
            })
            .collect(),
    )
}
fn standard_parameters(
    source: &str,
    context: &str,
    datatype: &str,
    dialect: Dialect,
) -> Option<Vec<Port>> {
    if context.len() > 1_000_000 {
        return None;
    }
    let combined = format!("{source}\n{context}");
    let tokens = crate::lex(&combined, dialect);
    let (ty, fields) = crate::members::resolve_type(&combined, &tokens, datatype)?;
    if fields.is_some() {
        return None;
    }
    Some(
        crate::members::standard_ports(&ty)?
            .iter()
            .map(|(name, datatype, direction)| Port {
                name: (*name).into(),
                datatype: (*datatype).into(),
                section: if *direction == "input" {
                    "VAR_INPUT"
                } else {
                    "VAR_OUTPUT"
                }
                .into(),
                standard: true,
            })
            .collect(),
    )
}
fn binding_targets(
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
    let locals = crate::local_variable_info(source, cursor, dialect);
    let tokens = crate::lex(source, dialect);
    let writable: Vec<_> = locals
        .iter()
        .filter(|local| {
            if locals
                .iter()
                .filter(|other| other.name.eq_ignore_ascii_case(&local.name))
                .count()
                != 1
            {
                return false;
            }
            let declaration = crate::char_to_byte(source, local.declaration.start);
            let mut constant = false;
            for token in tokens
                .iter()
                .take_while(|token| token.bytes.end <= declaration)
            {
                if token.kind != Kind::Keyword {
                    continue;
                }
                let word = source[token.bytes.clone()].to_ascii_uppercase();
                match word.as_str() {
                    "VAR" | "VAR_INPUT" | "VAR_OUTPUT" | "VAR_IN_OUT" | "VAR_TEMP" | "END_VAR" => {
                        constant = false
                    }
                    "CONSTANT" => constant = true,
                    _ => {}
                }
            }
            !constant
        })
        .collect();
    let prefix = prefix.to_ascii_uppercase();
    let mut hints: Vec<_> = writable
        .iter()
        .filter(|local| {
            canonical(&local.declared_type) == expected
                && local.name.to_ascii_uppercase().starts_with(&prefix)
        })
        .map(|local| Hint {
            label: local.name.clone(),
            insert: local.name.clone(),
            detail: format!(
                "{} · variable binding · {} · local declaration",
                local.declared_type, local.section
            ),
        })
        .collect();
    if context.len() <= 1_000_000 {
        let combined = format!("{source}\n{context}");
        let tokens = crate::lex(&combined, dialect);
        let mut cache = std::collections::BTreeMap::new();
        for local in writable.iter().take(128) {
            let fields = cache
                .entry(canonical(&local.declared_type))
                .or_insert_with(|| {
                    crate::members::resolve_type(&combined, &tokens, &local.declared_type)
                        .and_then(|(_, fields)| fields)
                        .unwrap_or_default()
                });
            for field in fields
                .iter()
                .filter(|field| field.section == "STRUCT")
                .take(128)
            {
                let expression = format!("{}.{}", local.name, &combined[field.bytes.clone()]);
                if canonical(&field.detail) == expected
                    && expression.to_ascii_uppercase().starts_with(&prefix)
                {
                    hints.push(Hint {
                        label: expression.clone(),
                        insert: expression,
                        detail: format!("{} · variable binding · STRUCT field", field.detail),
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
    hints
}

pub(super) fn hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    context: &str,
    replace: &std::ops::Range<usize>,
) -> Option<Vec<Hint>> {
    hints_inner(source, cursor, dialect, context, replace, false, &mut None)
}

pub struct VariableBindings {
    pub datatype: Option<String>,
    pub hints: Vec<Hint>,
}

pub fn variable_binding_hints(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    context: &str,
    replace: &std::ops::Range<usize>,
) -> Option<VariableBindings> {
    let mut datatype = None;
    let hints = hints_inner(
        source,
        cursor,
        dialect,
        context,
        replace,
        true,
        &mut datatype,
    )?;
    Some(VariableBindings { datatype, hints })
}

pub(super) fn expected_datatype(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    context: &str,
    replace: &std::ops::Range<usize>,
) -> Option<String> {
    let mut datatype = None;
    hints_inner(
        source,
        cursor,
        dialect,
        context,
        replace,
        false,
        &mut datatype,
    )?;
    datatype
}

fn hints_inner(
    source: &str,
    cursor: usize,
    dialect: Dialect,
    context: &str,
    replace: &std::ops::Range<usize>,
    bindings_only: bool,
    binding_type: &mut Option<String>,
) -> Option<Vec<Hint>> {
    let byte = crate::char_to_byte(source, cursor);
    let tokens = crate::lex(source, dialect);
    let tokens: Vec<_> = tokens
        .iter()
        .filter(|token| {
            token.bytes.end <= replace.start
                && !matches!(token.kind, Kind::Whitespace | Kind::Comment)
        })
        .collect();
    let text = |index: usize| &source[tokens[index].bytes.clone()];
    let mut stack = Vec::new();
    for (index, _) in tokens.iter().enumerate() {
        match text(index) {
            "(" => stack.push(index),
            ")" => {
                stack.pop();
            }
            _ => {}
        }
    }
    let open = *stack.last()?;
    let initializer = open >= 5
        && text(open - 2) == ":"
        && text(open - 1) == "="
        && text(open - 4) == ":"
        && tokens[open - 3].kind == Kind::Identifier
        && tokens[open - 5].kind == Kind::Identifier;
    let datatype = if initializer {
        text(open - 3).to_owned()
    } else {
        let receiver = open.checked_sub(1)?;
        if tokens[receiver].kind != Kind::Identifier {
            return None;
        }
        if receiver
            .checked_sub(1)
            .is_some_and(|before| text(before) == ".")
        {
            let target_cursor = source[..tokens[receiver].bytes.end].chars().count();
            crate::members::member_datatype(source, target_cursor, dialect).or_else(|| {
                (context.len() <= 1_000_000)
                    .then(|| {
                        crate::members::member_datatype(
                            &format!("{source}\n{context}"),
                            target_cursor,
                            dialect,
                        )
                    })
                    .flatten()
            })?
        } else {
            let locals = crate::local_variable_info(source, cursor, dialect);
            let locals: Vec<_> = locals
                .iter()
                .filter(|local| local.name.eq_ignore_ascii_case(text(receiver)))
                .collect();
            if locals.len() != 1 {
                return None;
            }
            locals[0].declared_type.clone()
        }
    };
    let ports = ports(source, &datatype, dialect)
        .or_else(|| {
            (context.len() <= 1_000_000)
                .then(|| ports(context, &datatype, dialect))
                .flatten()
        })
        .or_else(|| standard_parameters(source, context, &datatype, dialect))?;
    // A STRUCT is data, not an executable FB instance.
    if ports
        .iter()
        .any(|port| (port.section == "STRUCT") != initializer)
    {
        return None;
    }
    let mut start = open + 1;
    let mut nesting = 0usize;
    let mut used = Vec::<String>::new();
    let mut position = 0usize;
    for index in open + 1..tokens.len() {
        match text(index) {
            "(" | "[" => nesting += 1,
            ")" | "]" => nesting = nesting.saturating_sub(1),
            "," if nesting == 0 => {
                if start + 2 < index
                    && matches!((text(start + 1), text(start + 2)), (":", "=") | ("=", ">"))
                {
                    used.push(text(start).into());
                } else if let Some(port) = ports.get(position) {
                    used.push(port.name.clone());
                }
                position += 1;
                start = index + 1;
            }
            _ => {}
        }
    }
    let prefix = &source[replace.start..byte];
    if start + 3 <= tokens.len() && text(start + 1) == "=" && text(start + 2) == ">" {
        let receiver = match &tokens[start + 3..] {
            [] => String::new(),
            [name, dot] if name.kind == Kind::Identifier && &source[dot.bytes.clone()] == "." => {
                format!("{}.", &source[name.bytes.clone()])
            }
            _ => return None,
        };
        let port = ports
            .iter()
            .find(|port| port.name.eq_ignore_ascii_case(text(start)))?;
        return Some(if !initializer && port.section == "VAR_OUTPUT" {
            *binding_type = Some(port.datatype.clone());
            let mut hints = binding_targets(
                source,
                cursor,
                dialect,
                &port.datatype,
                &format!("{receiver}{prefix}"),
                context,
            );
            for hint in &mut hints {
                // Replacement starts after the dot; retain the already typed receiver.
                hint.insert = hint.insert[receiver.len()..].to_owned();
            }
            hints
        } else {
            Vec::new()
        });
    }
    if start + 3 <= tokens.len() && text(start + 1) == ":" && text(start + 2) == "=" {
        let port = ports
            .iter()
            .find(|port| port.name.eq_ignore_ascii_case(text(start)))?;
        if !initializer && port.section == "VAR_IN_OUT" {
            *binding_type = Some(port.datatype.clone());
            let receiver = match &tokens[start + 3..] {
                [] => String::new(),
                [name, dot]
                    if name.kind == Kind::Identifier && &source[dot.bytes.clone()] == "." =>
                {
                    format!("{}.", &source[name.bytes.clone()])
                }
                _ => return None,
            };
            let mut hints = binding_targets(
                source,
                cursor,
                dialect,
                &port.datatype,
                &format!("{receiver}{prefix}"),
                context,
            );
            for hint in &mut hints {
                hint.insert = hint.insert[receiver.len()..].to_owned();
            }
            return Some(hints);
        }
    }
    if bindings_only {
        return None;
    }
    if start + 3 == tokens.len() && text(start + 1) == ":" && text(start + 2) == "=" {
        let port = ports
            .iter()
            .find(|port| port.name.eq_ignore_ascii_case(text(start)))?;
        *binding_type = Some(port.datatype.clone());
        return Some(crate::context_completion::value_hints(
            source,
            cursor,
            dialect,
            &port.datatype,
            prefix,
            context,
        ));
    }
    if start != tokens.len() {
        return None;
    }
    Some(
        ports
            .iter()
            .filter(|port| {
                !used
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&port.name))
                    && port
                        .name
                        .to_ascii_uppercase()
                        .starts_with(&prefix.to_ascii_uppercase())
            })
            .map(|port| {
                let operator = if !initializer && port.section == "VAR_OUTPUT" {
                    "=>"
                } else {
                    ":="
                };
                Hint {
                    label: format!("{} {operator}", port.name),
                    insert: format!("{} {operator} ", port.name),
                    detail: format!(
                        "{} · {} · {} · {datatype}",
                        port.datatype,
                        port.section,
                        if port.standard {
                            "standard-library hint; availability not verified"
                        } else {
                            "named source field"
                        }
                    ),
                }
            })
            .collect(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn complete(source: &str, context: &str) -> crate::Completion {
        crate::complete_in_context(
            source,
            source.chars().count(),
            Dialect::Portable,
            false,
            context,
        )
    }
    const TYPES: &str = "TYPE MyType: STRUCT Enabled:BOOL; Name:STRING; END_STRUCT END_TYPE";
    const FB:&str="FUNCTION_BLOCK Drive VAR_INPUT Enabled:BOOL; Name:STRING; END_VAR VAR_OUTPUT Done:BOOL; END_VAR VAR Hidden:BOOL; END_VAR END_FUNCTION_BLOCK";
    #[test]
    fn inout_enum_alias_accepts_an_underlying_enum_variable_but_not_a_member_literal() {
        let types="TYPE OperatingMode:(Stopped,Automatic); SelectedMode:OperatingMode; END_TYPE FUNCTION_BLOCK FB_Control VAR_IN_OUT Value:SelectedMode; END_VAR END_FUNCTION_BLOCK";
        let source =
            "PROGRAM Main VAR Control:FB_Control; Raw:OperatingMode; END_VAR Control(Value := ";
        let result = complete(source, types);
        assert_eq!(result.hints.len(), 1);
        assert_eq!(result.hints[0].insert, "Raw");
    }
    #[test]
    fn inout_alias_parameters_accept_underlying_typed_variables_without_literals() {
        let context="TYPE EnableFlag:BOOL; END_TYPE FUNCTION_BLOCK Ref VAR_IN_OUT Value:EnableFlag; END_VAR END_FUNCTION_BLOCK";
        let source = "PROGRAM Main VAR fb:Ref; Raw:BOOL; Count:INT; END_VAR fb(Value := ";
        let hints = complete(source, context).hints;
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].insert, "Raw");
    }
    #[test]
    fn inout_parameters_offer_variable_targets_instead_of_literals_or_constants() {
        let context="FUNCTION_BLOCK Ref VAR_IN_OUT Value:BOOL; END_VAR VAR_INPUT Enabled:BOOL; END_VAR END_FUNCTION_BLOCK TYPE State:STRUCT Ready:BOOL; Count:INT; END_STRUCT END_TYPE";
        let declarations="PROGRAM Main VAR fb:Ref; Flag:BOOL; state:State; Count:INT; END_VAR VAR CONSTANT Fixed:BOOL:=TRUE; Locked:BOOL:=FALSE; END_VAR ";
        let hints = complete(&format!("{declarations}fb(Value := "), context).hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["Flag", "state.Ready"]
        );
        assert!(complete(&format!("{declarations}fb(Value := TR"), context)
            .hints
            .is_empty());
        assert_eq!(
            complete(&format!("{declarations}fb(Value := state."), context).hints[0].insert,
            "Ready"
        );
        assert_eq!(
            complete(&format!("{declarations}fb(Enabled := "), context).hints[0].insert,
            "TRUE"
        );
    }
    #[test]
    fn nested_inout_calls_preserve_the_expected_numeric_type() {
        let context="FUNCTION_BLOCK Ref VAR_IN_OUT Value:DINT; END_VAR END_FUNCTION_BLOCK TYPE Plant:STRUCT Controller:Ref; END_STRUCT END_TYPE";
        let source="PROGRAM Main VAR plant:Plant; Preset:DINT; Pressure:REAL; END_VAR plant.Controller(Value := Pr";
        let hints = complete(source, context).hints;
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].insert, "Preset");
    }
    #[test]
    fn output_field_path_completion_filters_types_and_replaces_only_the_member() {
        let context =
            "TYPE State:STRUCT Ready:BOOL; Reading:INT; Elapsed:TIME; END_STRUCT END_TYPE";
        for suffix in ["state.", "state.Re", "STATE (* note *) . Re"] {
            let mut source =
                format!("PROGRAM Main VAR timer:TON; state:State; END_VAR timer(Q => {suffix}");
            let result = complete(&source, context);
            assert_eq!(result.hints.len(), 1, "{suffix}");
            assert_eq!(result.hints[0].insert, "Ready");
            crate::apply_completion(&mut source, result.replace, &result.hints[0].insert);
            assert!(!source.contains("state.state"));
            assert!(
                source.ends_with(".Ready") || source.ends_with(". Ready"),
                "{source}"
            );
        }
        let source = "PROGRAM Main VAR timer:TON; state:State; END_VAR timer(ET => state.";
        assert_eq!(complete(source, context).hints[0].insert, "Elapsed");
    }
    #[test]
    fn output_field_paths_do_not_reintroduce_constants_or_unmatched_fields() {
        let context = "TYPE State:STRUCT Ready:BOOL; END_STRUCT END_TYPE";
        for suffix in ["fixed.", "state.Missing", "state.TR"] {
            let source=format!("PROGRAM Main VAR timer:TON; state:State; END_VAR VAR CONSTANT fixed:State; END_VAR timer(Q => {suffix}");
            assert!(complete(&source, context).hints.is_empty(), "{suffix}");
        }
    }
    #[test]
    fn output_targets_include_matching_struct_fields_but_not_constant_roots_or_fb_ports() {
        let context="TYPE State:STRUCT Ready:BOOL; Elapsed:TIME; END_STRUCT END_TYPE FUNCTION_BLOCK Drive VAR_OUTPUT Running:BOOL; END_VAR END_FUNCTION_BLOCK";
        let source="PROGRAM Main VAR timer:TON; state:State; motor:Drive; END_VAR VAR CONSTANT Fixed:State; Locked:State; END_VAR timer(Q => ";
        let hints = complete(source, context).hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["state.Ready"]
        );
        let source = "PROGRAM Main VAR timer:TON; state:State; END_VAR timer(ET => st";
        let result = complete(source, context);
        assert_eq!(result.hints[0].insert, "state.Elapsed");
        assert_eq!(&source[result.replace], "st");
    }
    #[test]
    fn output_bindings_offer_matching_locals_without_literals_or_constants() {
        let declarations = "PROGRAM Main VAR timer:TON; Ready:BOOL; Reading:INT; END_VAR VAR CONSTANT Readonly:BOOL:=TRUE; Locked:BOOL:=FALSE; END_VAR ";
        let hints = complete(&format!("{declarations}timer(Q => R"), "").hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["Ready"]
        );
        let hints = complete(&format!("{declarations}timer(Q => "), "").hints;
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].insert, "Ready");
        assert!(complete(&format!("{declarations}timer(Q => TR"), "")
            .hints
            .is_empty());
        assert!(complete(&format!("{declarations}timer(IN => "), "")
            .hints
            .is_empty());
    }
    #[test]
    fn nested_output_binding_resolves_type_and_excludes_other_scopes() {
        let context = "TYPE Plant:STRUCT Timer:TON; END_STRUCT END_TYPE";
        let source="PROGRAM Other VAR Foreign:BOOL; END_VAR END_PROGRAM PROGRAM Main VAR plant:Plant; Ready:BOOL; Elapsed:TIME; END_VAR plant.Timer(ET => ";
        let hints = complete(source, context).hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["Elapsed"]
        );
    }
    #[test]
    fn nested_fb_calls_offer_unused_named_parameters_and_typed_values() {
        let context = "TYPE Plant:STRUCT Controller:Drive; Timer:TON; END_STRUCT END_TYPE FUNCTION_BLOCK Drive VAR_INPUT Enabled:BOOL; Name:STRING; END_VAR VAR_OUTPUT Running:BOOL; END_VAR END_FUNCTION_BLOCK";
        let declarations = "PROGRAM Main VAR plant:Plant; Title:STRING; END_VAR ";
        let hints = complete(&format!("{declarations}plant.Controller("), context).hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.insert.as_str())
                .collect::<Vec<_>>(),
            vec!["Enabled := ", "Name := ", "Running => "]
        );
        let hints = complete(
            &format!("{declarations}plant.Controller(Enabled := TRUE, "),
            context,
        )
        .hints;
        assert!(!hints.iter().any(|hint| hint.insert == "Enabled := "));
        assert_eq!(hints[0].insert, "Name := ");
        let hints = complete(
            &format!("{declarations}plant.Controller(Name := Ti"),
            context,
        )
        .hints;
        assert_eq!(hints[0].insert, "Title");
        assert_eq!(
            complete(&format!("{declarations}plant.Timer(IN := "), context).hints[0].insert,
            "TRUE"
        );
    }
    #[test]
    fn nested_calls_do_not_offer_parameters_for_structs_or_private_members() {
        let context = "TYPE Plant:STRUCT Data:State; Controller:Drive; END_STRUCT State:STRUCT Enabled:BOOL; END_STRUCT END_TYPE FUNCTION_BLOCK Drive VAR Secret:TON; END_VAR END_FUNCTION_BLOCK";
        let declarations = "PROGRAM Main VAR plant:Plant; END_VAR ";
        for suffix in [
            "plant.Data(",
            "plant.Missing(",
            "plant.Controller.Secret(",
            "plant[0].Controller(",
        ] {
            assert!(
                complete(&format!("{declarations}{suffix}"), context)
                    .hints
                    .is_empty(),
                "{suffix}"
            );
        }
    }
    #[test]
    fn named_values_offer_matching_bool_time_string_and_numeric_variables() {
        let source="PROGRAM Main VAR timer:TON; count:CTU; Enable:BOOL; Delay:TIME; Preset:INT; Pressure:REAL; Title:STRING; b:MyType; END_VAR ";
        for (suffix, expected) in [
            ("timer(IN := En", "Enable"),
            ("timer(PT := De", "Delay"),
            ("count(PV := Pr", "Preset"),
            ("b.Name := Ti", "Title"),
        ] {
            let text = format!("{source}{suffix}");
            let hints = complete(&text, TYPES).hints;
            assert!(hints.iter().any(|hint| hint.insert == expected), "{suffix}");
            assert!(
                !hints.iter().any(|hint| hint.insert == "Pressure"),
                "{suffix}"
            );
        }
        let initializer = "PROGRAM Main VAR Title:STRING; b:MyType := (Name := Ti";
        assert!(complete(initializer, TYPES)
            .hints
            .iter()
            .any(|hint| hint.insert == "Title"));
    }
    #[test]
    fn standard_fb_calls_offer_parameters_and_typed_values_without_analysis() {
        let source = "PROGRAM Main VAR timer:TON; count:CTU; both:CTUD; END_VAR ";
        let hints = complete(&format!("{source}timer("), "").hints;
        assert_eq!(
            hints
                .iter()
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["IN :=", "PT :=", "Q =>", "ET =>"]
        );
        assert!(hints[0].detail.contains("standard-library hint"));
        assert_eq!(
            complete(&format!("{source}timer(IN := "), "").hints[0].insert,
            "TRUE"
        );
        assert_eq!(
            complete(&format!("{source}timer(IN := TRUE, PT := "), "").hints[0].insert,
            "T#0ms"
        );
        assert_eq!(
            complete(&format!("{source}count(PV := "), "").hints[0].insert,
            "0"
        );
        assert!(complete(&format!("{source}both("), "")
            .hints
            .iter()
            .any(|hint| hint.label == "QU =>"));
    }
    #[test]
    fn user_definitions_shadow_standard_named_parameters() {
        let source = "PROGRAM Main VAR b:TON; END_VAR b(";
        assert!(complete(source, "TYPE TON:INT; END_TYPE").hints.is_empty());
        let hints = complete(
            source,
            "FUNCTION_BLOCK TON VAR_INPUT Custom:BOOL; END_VAR END_FUNCTION_BLOCK",
        )
        .hints;
        assert_eq!(hints.len(), 1);
        assert_eq!(hints[0].insert, "Custom := ");
    }
    #[test]
    fn initializer_lists_unused_fields_and_filters_partial_name() {
        let source = "PROGRAM Main VAR b:MyType := (";
        let completion = complete(source, TYPES);
        assert_eq!(
            completion
                .hints
                .iter()
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Enabled :=", "Name :="]
        );
        let source = format!("{source}Enabled := TRUE, Na");
        let completion = complete(&source, TYPES);
        assert_eq!(completion.hints.len(), 1);
        assert_eq!(completion.hints[0].label, "Name :=");
        let mut edited = source;
        crate::apply_completion(&mut edited, completion.replace, &completion.hints[0].insert);
        assert!(edited.ends_with("TRUE, Name := "));
    }
    #[test]
    fn initializer_values_follow_field_type() {
        let source = "PROGRAM Main VAR b:MyType := (Enabled := ";
        let completion = complete(source, TYPES);
        assert_eq!(
            completion
                .hints
                .iter()
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["TRUE", "FALSE"]
        );
        assert_eq!(
            complete("PROGRAM Main VAR b:MyType := (Name := ", TYPES).hints[0].insert,
            "''"
        );
        assert_eq!(
            complete("PROGRAM Main VAR b:MyType; END_VAR b.Name := ", TYPES).hints[0].insert,
            "''"
        );
    }
    #[test]
    fn fb_calls_get_public_parameters_values_and_remaining_names_without_analysis() {
        let source = "PROGRAM Main VAR b:Drive; END_VAR b(";
        let completion = complete(source, FB);
        assert_eq!(
            completion
                .hints
                .iter()
                .map(|hint| hint.label.as_str())
                .collect::<Vec<_>>(),
            vec!["Enabled :=", "Name :=", "Done =>"]
        );
        assert_eq!(
            complete(&format!("{source}Enabled := F"), FB).hints[0].insert,
            "FALSE"
        );
        let completion = complete(&format!("{source}Enabled := Other(TRUE,FALSE), "), FB);
        assert!(!completion
            .hints
            .iter()
            .any(|hint| hint.label.starts_with("Enabled")));
        assert!(completion.hints.iter().any(|hint| hint.label == "Name :="));
        assert_eq!(
            complete(&format!("{source}Name := "), FB).hints[0].insert,
            "''"
        );
    }
    #[test]
    fn struct_calls_comments_and_nonbool_fields_do_not_invent_arguments() {
        assert!(complete("PROGRAM Main VAR b:MyType; END_VAR b(", TYPES)
            .hints
            .is_empty());
        assert!(complete("PROGRAM Main VAR b:Drive; END_VAR (* b(", FB)
            .hints
            .is_empty());
        assert!(
            complete("PROGRAM Main VAR b:Drive; END_VAR b(Name := 'text", FB)
                .hints
                .is_empty()
        );
    }
}
