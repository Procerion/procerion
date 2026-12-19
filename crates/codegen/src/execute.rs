//! Guard the first Execute subset before embedding statements in a generated POU.
//!
//! SPDX-License-Identifier: MIT (moved from Studio in Studio 0.999.260)
pub fn validate(source: &str) -> Result<(), String> {
    if source.trim().is_empty() {
        return Err("Execute: enter ST statements.".into());
    }
    if source.len() > 16_384 {
        return Err("Execute: ST code exceeds 16 KiB.".into());
    }
    if source.contains("@procerion-") {
        return Err("Execute: reserved source marker.".into());
    }
    let guarded = format!("{source}\n__PROC_EXEC_SENTINEL");
    let tokens = crate::lex::lex(&guarded, crate::lex::Dialect::Portable);
    if !tokens.last().is_some_and(|token| {
        token.kind == crate::lex::Kind::Identifier
            && &guarded[token.bytes.clone()] == "__PROC_EXEC_SENTINEL"
    }) {
        return Err("Execute: unterminated comment or string.".into());
    }
    let mut depth = 0usize;
    for token in crate::lex::lex(source, crate::lex::Dialect::Portable) {
        let word = &source[token.bytes];
        if token.kind == crate::lex::Kind::Keyword {
            match word.to_ascii_uppercase().as_str() {
                "IF" => depth += 1,
                "END_IF" if depth > 0 => depth -= 1,
                "ELSE" | "ELSIF" if depth > 0 => {},
                "THEN" | "AND" | "OR" | "XOR" | "NOT" | "MOD" => {},
                _ => return Err(format!("Execute: '{word}' is outside the supported statement subset (assignments, calls and IF).")),
            }
        }
        // A pragma is lexed as a comment from 0.999.167; a lone brace is still an operator.
        if (token.kind == crate::lex::Kind::Comment && word.starts_with('{'))
            || (token.kind == crate::lex::Kind::Operator && matches!(word, "{" | "}"))
        {
            return Err("Execute: compiler pragmas are not supported.".into());
        }
    }
    if depth != 0 {
        return Err("Execute: missing END_IF;".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn statements_cannot_escape_the_generated_enable_wrapper() {
        assert!(super::validate("IF Enable THEN Count := Count + 1; END_IF;").is_ok());
        assert!(super::validate("Message := 'END_PROGRAM'; (* END_IF *)").is_ok());
        for source in [
            "",
            "END_IF;",
            "END_PROGRAM",
            "VAR X: INT; END_VAR",
            "IF X THEN",
            "(* open",
            "Message := 'open",
            "RETURN;",
            "{external}",
        ] {
            assert!(super::validate(source).is_err(), "{source}");
        }
    }
}
