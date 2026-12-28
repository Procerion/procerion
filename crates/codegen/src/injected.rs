//! Declarations Studio puts into a program for the user (moved from Studio in Studio
//! 0.999.262): the control variables of recipes and data sources at a build, and the variables
//! of the KNX setup and the I/O address table that "Insert into Main" adds to Main.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use crate::lex::{lex, Dialect, Kind};
use std::collections::HashSet;

/// Where PROGRAM `program`'s declarations end in `source` (after its last leading
/// `VAR … END_VAR`), for code Studio puts in on the same line; none when it is not there.
pub fn declarations_end(source: &str, program: &str) -> Option<usize> {
    let tokens: Vec<_> = lex(source, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let text = |i: usize| &source[tokens[i].bytes.clone()];
    let start = (0..tokens.len().saturating_sub(1)).find(|&i| {
        text(i).eq_ignore_ascii_case("PROGRAM") && text(i + 1).eq_ignore_ascii_case(program)
    })?;
    let mut at = tokens[start + 1].bytes.end;
    let mut i = start + 2;
    while i < tokens.len() && text(i).to_ascii_uppercase().starts_with("VAR") {
        let end = (i..tokens.len()).find(|&j| text(j).eq_ignore_ascii_case("END_VAR"))?;
        at = tokens[end].bytes.end;
        i = end + 1;
    }
    Some(at)
}

/// `source` with `text` right after PROGRAM `program`'s declarations, on that same line, so the
/// line numbers stay; none when the program is not there.
pub fn after_declarations(source: &str, program: &str, text: &str) -> Option<String> {
    let at = declarations_end(source, program)?;
    Some(format!("{} {text}{}", &source[..at], &source[at..]))
}

/// `(name, type)` pairs as one line: `VAR a : INT; b : DINT; END_VAR`; none without any.
pub fn var_line(variables: &[(String, &str)]) -> Option<String> {
    let names: Vec<String> = variables.iter().map(|(name, kind)| format!("{name} : {kind};")).collect();
    (!names.is_empty()).then(|| format!("VAR {} END_VAR", names.join(" ")))
}

/// The identifier part of generated control variables (Studio 0.999.241): letters, digits and
/// underscores, æøå written out, at most 40 characters; empty when nothing is left.
pub fn identifier(name: &str) -> String {
    let mut text = String::new();
    for c in name.trim().chars() {
        match c {
            'a'..='z' | 'A'..='Z' | '0'..='9' => text.push(c),
            'æ' => text.push_str("ae"),
            'Æ' => text.push_str("Ae"),
            'ø' | 'ö' => text.push('o'),
            'Ø' | 'Ö' => text.push('O'),
            'å' | 'ä' => text.push('a'),
            'Å' | 'Ä' => text.push('A'),
            'ü' => text.push('u'),
            'Ü' => text.push('U'),
            _ => {
                if !text.is_empty() && !text.ends_with('_') {
                    text.push('_');
                }
            }
        }
    }
    let text: String = text.trim_end_matches('_').chars().take(40).collect();
    text.trim_end_matches('_').to_owned()
}

/// A recipe definition's INT control variables: load, save, loaded and status.
pub fn recipe_controls(definition: &str) -> [String; 4] {
    let id = identifier(definition);
    ["Load", "Save", "Loaded", "Status"].map(|part| format!("Recipe_{id}_{part}"))
}

/// A web data source's control variables: status (INT), age (DINT) and fetch (BOOL).
pub fn data_controls(source: &str) -> [String; 3] {
    let id = identifier(source);
    ["Status", "Age", "Fetch"].map(|part| format!("Data_{id}_{part}"))
}

/// An MQTT broker's control variables: status (INT) and age (DINT).
pub fn mqtt_controls(broker: &str) -> [String; 2] {
    let id = identifier(broker);
    ["Status", "Age"].map(|part| format!("Mqtt_{id}_{part}"))
}

/// Upper-case names declared with `name :` (or `name AT`) in `source`, comments and strings
/// ignored.
pub fn declared_names(source: &str) -> HashSet<String> {
    let tokens: Vec<_> = lex(source, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    tokens
        .windows(2)
        .filter(|w| {
            w[0].kind == Kind::Identifier
                && (&source[w[1].bytes.clone()] == ":" || source[w[1].bytes.clone()].eq_ignore_ascii_case("AT"))
        })
        .map(|w| source[w[0].bytes.clone()].to_ascii_uppercase())
        .collect()
}

/// Main's source with the `(name, declaration line)` pairs it does not declare yet added: in
/// the program's first `VAR` block, or a new one after the `PROGRAM` line, with the range of
/// the inserted text. `None` when all are declared.
pub fn insert_into_main(
    main: &str,
    declarations: &[(String, String)],
) -> Result<Option<(String, std::ops::Range<usize>)>, String> {
    let declared = declared_names(main);
    let eol = if main.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<String> = declarations
        .iter()
        .filter(|(name, _)| !declared.contains(&name.to_ascii_uppercase()))
        .map(|(_, line)| format!("    {line}{eol}"))
        .collect();
    if lines.is_empty() {
        return Ok(None);
    }
    let tokens: Vec<_> = lex(main, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    let keyword = |i: usize, word: &str| {
        tokens
            .get(i)
            .is_some_and(|t| t.kind == Kind::Keyword && main[t.bytes.clone()].eq_ignore_ascii_case(word))
    };
    let program = (0..tokens.len())
        .find(|&i| keyword(i, "PROGRAM"))
        .ok_or(procerion_i18n::tr("Main har ingen PROGRAM-deklarasjon."))?;
    let line_end = |at: usize| main[at..].find('\n').map(|n| at + n + 1).unwrap_or(main.len());
    let (at, text) = match (program..tokens.len()).find(|&i| keyword(i, "VAR")) {
        Some(var) => (line_end(tokens[var].bytes.end), lines.concat()),
        None => {
            let name = tokens.get(program + 1).ok_or(procerion_i18n::tr("Main har ikke noe navn."))?;
            (line_end(name.bytes.end), format!("VAR{eol}{}END_VAR{eol}", lines.concat()))
        }
    };
    let mut after = main.to_string();
    if at == main.len() && !main.ends_with('\n') {
        after.push_str(eol);
    }
    let at = at.min(after.len());
    after.insert_str(at, &text);
    Ok(Some((after, at..at + text.len())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_variables_go_in_after_the_declarations_on_the_same_line() {
        let source = "PROGRAM Main\nVAR\n    A : INT;\nEND_VAR\nA := 1;\nEND_PROGRAM\n";
        let text = var_line(&[(recipe_controls("Øl på fat")[0].clone(), "INT")]).unwrap();
        assert_eq!(text, "VAR Recipe_Ol_pa_fat_Load : INT; END_VAR");
        let after = after_declarations(source, "main", &text).unwrap();
        assert_eq!(after.lines().count(), source.lines().count());
        assert!(after.contains("END_VAR VAR Recipe_Ol_pa_fat_Load : INT; END_VAR\nA := 1;"));
        assert!(after_declarations(source, "Other", &text).is_none());
    }

    #[test]
    fn missing_declarations_go_into_mains_first_var_block() {
        let main = "PROGRAM Main\nVAR\n    Old : BOOL;\nEND_VAR\nEND_PROGRAM";
        let (after, range) = insert_into_main(main, &[("Old".into(), "Old : BOOL;".into()), ("Knx_Lamp".into(), "Knx_Lamp : BOOL;".into())])
            .unwrap()
            .unwrap();
        assert_eq!(&after[range], "    Knx_Lamp : BOOL;\n");
        assert!(declared_names(&after).contains("KNX_LAMP"));
        assert!(insert_into_main(&after, &[("Knx_Lamp".into(), "Knx_Lamp : BOOL;".into())]).unwrap().is_none());
    }
}
