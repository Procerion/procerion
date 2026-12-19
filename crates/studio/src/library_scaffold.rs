//! Copy-only ST scaffolds from compiler-resolved FB parameters.
use crate::semantic::Parameter;
use std::collections::BTreeSet;
fn identifier(name: &str, limit: usize) -> Result<(), String> {
    if name.len() > limit || name.trim() != name || crate::add_device::valid_name(name, &[]).is_err()
        || !matches!(st_language::lex(name, st_language::Dialect::Codesys).as_slice(), [token] if token.kind == st_language::Kind::Identifier) {
        return Err(format!("Use a non-keyword ASCII identifier of 1–{limit} characters."));
    }
    Ok(())
}
pub(super) fn suggested_instance(type_name: &str) -> String {
    format!("Lib_{}_1", type_name.strip_prefix("FB_").unwrap_or(type_name).chars().take(38).collect::<String>())
}
pub(super) fn declaration(type_name: &str, instance: &str) -> Result<String, String> {
    identifier(type_name, 128)?;identifier(instance, 48)?;
    if type_name.eq_ignore_ascii_case(instance) { return Err("Instance name must differ from its FB type name.".into()); }
    Ok(format!("{instance} : {type_name};\n"))
}
fn variable(instance: &str, parameter: &str, used: &mut BTreeSet<String>) -> String {
    let base = format!("{instance}_{parameter}").chars().take(64).collect::<String>();
    if used.insert(base.to_ascii_uppercase()) { return base; }
    for suffix in 1.. {
        let candidate = format!("{}_{suffix}", base.chars().take(48).collect::<String>());
        if used.insert(candidate.to_ascii_uppercase()) { return candidate; }
    }
    unreachable!()
}
pub(super) fn scaffold(type_name: &str, instance: &str, parameters: &[Parameter]) -> Result<String, String> {
    let declaration = declaration(type_name, instance)?;
    if parameters.len() > 512 { return Err("Interface is too large for a copy scaffold.".into()); }
    let mut names = BTreeSet::new();let mut variables = BTreeSet::from([instance.to_ascii_uppercase()]);
    let mut declarations = Vec::new();let mut optional = Vec::new();let mut bindings = Vec::new();let mut outputs = Vec::new();
    for parameter in parameters {
        identifier(&parameter.name, 128)?;
        if !names.insert(parameter.name.to_ascii_uppercase()) { return Err("Compiler interface contains duplicate parameter names.".into()); }
        let datatype = parameter.datatype.trim();
        if datatype.is_empty() || datatype.len() > 256 || datatype.contains([';', '\n', '\r', '\0']) || datatype.contains("(*") || datatype.contains("*)") || datatype.contains(":=") {
            return Err("This datatype cannot be copied into a declaration scaffold. Inspect and bind it manually.".into());
        }
        if datatype.to_ascii_uppercase().starts_with("__INLINE_") {
            return Err("Compiler returned an anonymous internal datatype. Use a named DUT for this parameter before copying a scaffold.".into());
        }
        match parameter.direction.as_str() {
            "VAR_INPUT" => optional.push(format!("    (* {} := your_value,   type: {} *)", parameter.name, datatype)),
            "VAR_OUTPUT" | "VAR_IN_OUT" => {
                let local = variable(instance, &parameter.name, &mut variables);
                declarations.push(format!("    {local} : {datatype};"));
                if parameter.direction == "VAR_IN_OUT" { bindings.push(format!("    {} := {local}", parameter.name)); }
                else { outputs.push(format!("{local} := {instance}.{};", parameter.name)); }
            }
            _ => return Err(format!("Unsupported parameter direction: {}", parameter.direction)),
        }
    }
    let mut source = format!("VAR\n    {declaration}");
    if !declarations.is_empty() { source.push_str(&declarations.join("\n"));source.push('\n'); }
    source.push_str("END_VAR\n\n(* Input defaults are retained. Bind optional inputs as required.\n   Initialize in/out variables before use. Merge declarations into your VAR section. *)\n");
    if optional.is_empty() && bindings.is_empty() { source.push_str(&format!("{instance}();\n")); }
    else {
        source.push_str(&format!("{instance}(\n"));
        for input in optional { source.push_str(&input);source.push('\n'); }
        source.push_str(&bindings.join(",\n"));
        if !bindings.is_empty() { source.push('\n'); }
        source.push_str(");\n");
    }
    if !outputs.is_empty() { source.push('\n');source.push_str(&outputs.join("\n"));source.push('\n'); }
    Ok(source)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn parameter(name: &str, datatype: &str, direction: &str) -> Parameter { Parameter { name:name.into(), datatype:datatype.into(), direction:direction.into(), location:None } }
    #[test]
    fn scaffold_retains_input_defaults_and_binds_inout_and_outputs() {
        let source = scaffold("FB_EXAMPLE", "Lib_Example", &[
            parameter("Enable", "BOOL", "VAR_INPUT"), parameter("Shared", "ARRAY[1..3] OF REAL", "VAR_IN_OUT"), parameter("Value", "REAL", "VAR_OUTPUT")]).unwrap();
        assert!(source.contains("Lib_Example : FB_EXAMPLE;"));
        assert!(source.contains("(* Enable := your_value,   type: BOOL *)"));
        assert!(!source.contains("Lib_Example_Enable :"));
        assert!(source.contains("Shared := Lib_Example_Shared"));
        assert!(source.contains("Lib_Example_Shared : ARRAY[1..3] OF REAL;"));
        assert!(source.contains("Lib_Example_Value := Lib_Example.Value;"));
    }
    #[test]
    fn rejects_invalid_names_ambiguous_parameters_and_statement_types() {
        assert!(declaration("FB_EXAMPLE", "END_VAR").is_err());
        assert!(declaration("FB_EXAMPLE", "FB_EXAMPLE").is_err());
        assert!(declaration("FB_EXAMPLE", "bad name").is_err());
        assert!(scaffold("FB_EXAMPLE", "Example", &[parameter("A", "REAL", "VAR_INPUT"),parameter("a", "REAL", "VAR_OUTPUT")]).is_err());
        assert!(scaffold("FB_EXAMPLE", "Example", &[parameter("A", "REAL;END_VAR", "VAR_OUTPUT")]).is_err());
        assert!(scaffold("FB_EXAMPLE", "Example", &[parameter("A", "REAL", "VAR_EXTERNAL")]).is_err());
        assert!(scaffold("FB_EXAMPLE", "Example", &[parameter("Shared", "__INLINE_ARRAY_REAL", "VAR_IN_OUT")]).is_err());
    }
    #[test]
    fn long_parameter_names_remain_distinct_after_local_name_truncation() {
        let prefix = "Long".repeat(20);
        let source = scaffold("FB_EXAMPLE", "Example", &[parameter(&(prefix.clone()+"A"), "REAL", "VAR_OUTPUT"),parameter(&(prefix+"B"), "REAL", "VAR_OUTPUT")]).unwrap();
        let declarations:Vec<_> = source.lines().filter(|line| line.contains(" : REAL;")).collect();
        assert_eq!(declarations.len(), 2);assert_ne!(declarations[0], declarations[1]);
        for declaration in declarations { assert!(declaration.trim().split(" : ").next().unwrap().len() <= 64); }
    }
}
