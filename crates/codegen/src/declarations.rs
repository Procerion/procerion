//! The variables a generated program's VAR and VAR_EXTERNAL sections declare, by name and type
//! (Studio's bindings, moved here in Studio 0.999.259); the compiler checks the ST types.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use std::collections::BTreeMap;
pub fn variables(source: &str) -> Result<BTreeMap<String, String>, String> {
    let tokens: Vec<_> = crate::lex::lex(source, crate::lex::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                crate::lex::Kind::Comment | crate::lex::Kind::Whitespace
            )
        })
        .map(|t| &source[t.bytes])
        .collect();
    if tokens.is_empty() {
        return Ok(BTreeMap::new());
    }
    let mut result = BTreeMap::new();
    let mut used = std::collections::BTreeSet::new();
    let mut offset = 0;
    while offset < tokens.len() {
        let external = tokens[offset].eq_ignore_ascii_case("VAR_EXTERNAL");
        if !external && !tokens[offset].eq_ignore_ascii_case("VAR") {
            return Err(procerion_i18n::tr(
                "FBD bindings require VAR or VAR_EXTERNAL declaration sections.",
            )
            .into());
        }
        let end = tokens[offset + 1..]
            .iter()
            .position(|token| token.eq_ignore_ascii_case("END_VAR"))
            .map(|index| offset + 1 + index)
            .ok_or(procerion_i18n::tr("Missing END_VAR in FBD declarations."))?;
        let inner = &tokens[offset + 1..end];
        if !inner.is_empty() && inner.last() != Some(&";") {
            return Err(procerion_i18n::tr("Missing semicolon in declarations.").into());
        }
        for declaration in inner.split(|t| *t == ";").filter(|c| !c.is_empty()) {
            if external && declaration.windows(2).any(|tokens| tokens == [":", "="]) {
                return Err(procerion_i18n::tr(
                    "VAR_EXTERNAL declarations cannot have initial values.",
                )
                .into());
            }
            let colon = declaration
                .iter()
                .position(|t| *t == ":")
                .ok_or(procerion_i18n::tr("Missing ':' in declaration."))?;
            // The whole type up to an initial value (`ARRAY [ 0 .. 7 ] OF BYTE`); one token
            // for the elementary types.
            let type_end = declaration
                .windows(2)
                .position(|tokens| tokens == [":", "="])
                .unwrap_or(declaration.len());
            let kind = declaration[colon + 1..type_end.max(colon + 1)].join(" ");
            if kind.is_empty() {
                return Err(procerion_i18n::tr("Missing declaration type.").into());
            }
            for name in declaration[..colon].split(|t| *t == ",") {
                // A located variable (`Sensor AT %IW0 : INT`) is bound by its name (0.999.209).
                let name = match name {
                    [single] => [*single],
                    [single, at, address, ..]
                        if !external
                            && at.eq_ignore_ascii_case("AT")
                            && address.starts_with('%') =>
                    {
                        [*single]
                    }
                    _ => return Err(procerion_i18n::tr("Expected a variable name.").into()),
                };
                crate::check_name(name[0])?;
                if name[0].to_uppercase().starts_with('N')
                    && (name[0].contains("_B") || name[0].contains("_Feedback"))
                {
                    return Err(procerion_i18n::tr("Names beginning with N and containing '_' are reserved for generated FBD variables.").into());
                }
                if !used.insert(name[0].to_uppercase()) {
                    return Err(procerion_i18n::format(
                        "Duplicate variable: {}",
                        &[(name[0])],
                    ));
                }
                result.insert(name[0].to_owned(), kind.to_uppercase());
            }
        }
        offset = end + 1;
    }
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_external_sections_share_binding_names_without_allowing_initializers() {
        let vars = variables("VAR Local:BOOL:=TRUE; END_VAR VAR_EXTERNAL SharedIn,SharedOut:BOOL; Count:INT; END_VAR").unwrap();
        assert_eq!(vars["SharedIn"], "BOOL");
        assert_eq!(vars["SharedOut"], "BOOL");
        assert_eq!(vars["Count"], "INT");
        assert_eq!(vars.len(), 4);
        assert!(
            variables("VAR External:BOOL; END_VAR VAR_EXTERNAL external:BOOL; END_VAR").is_err()
        );
        assert!(variables("VAR_EXTERNAL SharedIn:BOOL:=TRUE; END_VAR").is_err());
        assert!(variables("VAR_EXTERNAL SharedIn:BOOL;").is_err());
        assert!(variables("VAR_GLOBAL SharedIn:BOOL; END_VAR").is_err());
    }

    #[test]
    fn declarations_ignore_comments_and_reject_duplicates() {
        let vars =
            variables("VAR (* fake : BOOL; *) Enable, Lamp : BOOL := TRUE; Count : INT; END_VAR")
                .unwrap();
        assert_eq!(vars.len(), 3);
        assert_eq!(vars["Lamp"], "BOOL");
        assert!(variables("VAR Lamp : BOOL; lamp : BOOL; END_VAR").is_err());
        assert!(variables("VAR Lamp : BOOL END_VAR").is_err());
        // Located variables are bound by name; VAR_EXTERNAL has no address.
        let vars = variables("VAR Sensor AT %IW0 : INT; Lamp AT %QX4.0 : BOOL; END_VAR").unwrap();
        assert_eq!(vars["Sensor"], "INT");
        assert_eq!(vars["Lamp"], "BOOL");
        assert!(variables("VAR_EXTERNAL Sensor AT %IW0 : INT; END_VAR").is_err());
        assert!(variables("VAR Sensor AT : INT; END_VAR").is_err());
    }
}
