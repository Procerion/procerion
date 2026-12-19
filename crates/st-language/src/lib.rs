//! Platform-independent lexical ST services; not a parser or a type checker.
mod array_type;
pub use array_type::ArrayType;
mod context_completion;
mod enum_completion;
mod type_aliases;
pub use type_aliases::TypeAliases;
mod named_completion;
pub use context_completion::{
    array_index_bounds, complete_in_context, expected_case_datatype, expected_value_datatype,
    type_declarations, typed_value_hints,
};
pub use named_completion::variable_binding_hints;
use std::ops::Range;
pub use procerion_codegen::lex::{lex, Dialect, Kind, Token, KEYWORDS, TYPES};
pub mod declarations;
pub mod operators;
mod members;
pub use members::member_path_start;
mod source_types;
pub mod structure;

pub const SNIPPETS: &[(&str, &str)] = &[
    ("IF … THEN", "IF condition THEN\n    \nEND_IF;"),
    (
        "IF … THEN … ELSE",
        "IF condition THEN\n    \nELSE\n    \nEND_IF;",
    ),
    (
        "REPEAT … UNTIL",
        "REPEAT\n    \nUNTIL condition\nEND_REPEAT;",
    ),
    ("FOR … DO", "FOR index := 0 TO 10 DO\n    \nEND_FOR;"),
    (
        "CASE … OF",
        "CASE value OF\n    0: ;\nELSE\n    ;\nEND_CASE;",
    ),
    ("WHILE … DO", "WHILE condition DO\n    \nEND_WHILE;"),
];

const FUNCTIONS: &[(&str, &str)] = &[
    ("ABS", "ABS(IN) — absoluttverdi"),
    ("MIN", "MIN(IN1, IN2, …) — minste verdi"),
    ("MAX", "MAX(IN1, IN2, …) — største verdi"),
    ("LIMIT", "LIMIT(MN, IN, MX) — begrens verdi"),
    ("SEL", "SEL(G, IN0, IN1) — velg verdi"),
];
const BLOCKS: &[(&str, &str)] = &[
    (
        "TON",
        "TON · IN: BOOL, PT: TIME → Q: BOOL, ET: TIME · krever bibliotek",
    ),
    (
        "TOF",
        "TOF · IN: BOOL, PT: TIME → Q: BOOL, ET: TIME · krever bibliotek",
    ),
    (
        "TP",
        "TP · IN: BOOL, PT: TIME → Q: BOOL, ET: TIME · krever bibliotek",
    ),
    ("R_TRIG", "R_TRIG · CLK: BOOL → Q: BOOL · krever bibliotek"),
    ("F_TRIG", "F_TRIG · CLK: BOOL → Q: BOOL · krever bibliotek"),
    (
        "CTU",
        "CTU · CU, R: BOOL; PV: INT → Q: BOOL; CV: INT · requires library",
    ),
    (
        "CTD",
        "CTD · CD, LD: BOOL; PV: INT → Q: BOOL; CV: INT · requires library",
    ),
];

fn ident(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}
fn contains(words: &[&str], word: &str) -> bool {
    words.iter().any(|w| w.eq_ignore_ascii_case(word))
}

fn string_terminated(text: &str) -> bool {
    let mut chars = text.chars();
    let quote = chars.next().unwrap();
    while let Some(c) = chars.next() {
        if c == '$' {
            chars.next();
        } else if c == quote {
            return true;
        }
    }
    false
}


#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    pub label: String,
    pub detail: String,
    pub insert: String,
}
pub struct Completion {
    pub replace: Range<usize>,
    pub hints: Vec<Hint>,
}
pub fn char_to_byte(source: &str, character: usize) -> usize {
    source
        .char_indices()
        .nth(character)
        .map_or(source.len(), |(i, _)| i)
}

pub fn complete(source: &str, cursor_chars: usize, dialect: Dialect, explicit: bool) -> Completion {
    let cursor = char_to_byte(source, cursor_chars);
    let tokens = lex(source, dialect);
    let suppressed = tokens.iter().any(|t| {
        matches!(t.kind, Kind::Comment | Kind::String | Kind::Number)
            && t.bytes.start < cursor
            && (cursor < t.bytes.end
                || (cursor == t.bytes.end
                    && match t.kind {
                        Kind::Comment => !source[t.bytes.clone()].ends_with("*)"),
                        Kind::String => !string_terminated(&source[t.bytes.clone()]),
                        _ => true,
                    }))
    });
    let mut start = cursor;
    for (offset, c) in source[..cursor].char_indices().rev() {
        if ident(c) {
            start = offset;
        } else {
            break;
        }
    }
    let mut end = cursor;
    for c in source[cursor..].chars() {
        if ident(c) {
            end += c.len_utf8();
        } else {
            break;
        }
    }
    let prefix = &source[start..cursor];
    let mut completion = Completion {
        replace: start..end,
        hints: Vec::new(),
    };
    if suppressed {
        return completion;
    }
    if let Some(hints) = members::complete(source, &tokens, cursor, start, prefix) {
        completion.hints = hints;
        return completion;
    }
    if !explicit && prefix.chars().count() < 2 {
        return completion;
    }
    let mut add = |label: &str, detail: &str, insert: &str| {
        if label.to_uppercase().starts_with(&prefix.to_uppercase()) {
            completion.hints.push(Hint {
                label: label.into(),
                detail: detail.into(),
                insert: insert.into(),
            });
        }
    };
    for (name, ty) in local_symbols(source, &tokens, cursor) {
        add(&name, &format!("Lokal deklarasjon · {ty}"), &name);
    }
    for item in source_types::names(source, &tokens) {
        let (name, kind) = (item.name, item.kind);
        add(
            name,
            &format!("{kind} · local source type; not type-checked"),
            name,
        );
    }
    for word in KEYWORDS {
        add(word, "ST-nøkkelord", word);
    }
    for word in TYPES {
        add(word, "ST-datatype · målprofil må bekrefte støtte", word);
    }
    for word in ["TRUE", "FALSE"] {
        add(word, "Boolsk literal", word);
    }
    for (name, signature) in FUNCTIONS {
        add(name, signature, name);
    }
    for (name, signature) in BLOCKS {
        add(name, signature, name);
    }
    for &(name, body) in SNIPPETS {
        add(
            name,
            "Kodeblokk · første felt markeres etter innsetting",
            body,
        );
    }
    if dialect == Dialect::Codesys {
        for word in ["AND_THEN", "OR_ELSE"] {
            add(word, "CODESYS ExST · kortsluttende boolsk operator", word);
        }
    }
    // Local names win over built-in labels. Keep stable ordering for keyboard selection.
    let mut seen = std::collections::HashSet::new();
    completion
        .hints
        .retain(|h| seen.insert(h.label.to_uppercase()));
    completion
}

struct LocalDeclaration {
    bytes: Range<usize>,
    detail: String,
    section: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalInfo {
    pub name: String,
    pub declared_type: String,
    pub section: String,
    pub declaration: Range<usize>,
    pub line: usize,
}
/// Resolve source-local variables, directly declared FB ports, or direct type uses.
pub fn symbol_info(source: &str, cursor_chars: usize, dialect: Dialect) -> Option<LocalInfo> {
    if let Some(info) = source_types::info(source, cursor_chars, dialect) {
        return info;
    }
    local_info(source, cursor_chars, dialect)
        .or_else(|| members::info(source, cursor_chars, dialect))
}
pub fn definition(source: &str, cursor_chars: usize, dialect: Dialect) -> Option<Range<usize>> {
    if let Some(target) = source_types::definition(source, cursor_chars, dialect) {
        return target;
    }
    symbol_info(source, cursor_chars, dialect).map(|info| info.declaration)
}
/// Declared source information only; does not prove type or library availability.
pub fn local_info(source: &str, cursor_chars: usize, dialect: Dialect) -> Option<LocalInfo> {
    let declaration = local_definition(source, cursor_chars, dialect)?;
    let start = char_to_byte(source, declaration.start);
    let tokens = lex(source, dialect);
    let symbol = local_declarations(source, &tokens, char_to_byte(source, cursor_chars))
        .into_iter()
        .find(|symbol| symbol.bytes.start == start)?;
    Some(LocalInfo {
        name: source[symbol.bytes].into(),
        declared_type: symbol.detail,
        section: symbol.section,
        declaration,
        line: source[..start].bytes().filter(|&b| b == b'\n').count() + 1,
    })
}
/// Declared variables in the cursor's local POU scope, without runtime values.
pub fn local_variable_info(source: &str, cursor_chars: usize, dialect: Dialect) -> Vec<LocalInfo> {
    let tokens = lex(source, dialect);
    local_declarations(source, &tokens, char_to_byte(source, cursor_chars))
        .into_iter()
        .map(|symbol| LocalInfo {
            name: source[symbol.bytes.clone()].into(),
            declared_type: symbol.detail,
            section: symbol.section,
            line: source[..symbol.bytes.start]
                .bytes()
                .filter(|&b| b == b'\n')
                .count()
                + 1,
            declaration: source[..symbol.bytes.start].chars().count()
                ..source[..symbol.bytes.end].chars().count(),
        })
        .collect()
}
fn local_symbols(source: &str, tokens: &[Token], cursor: usize) -> Vec<(String, String)> {
    local_declarations(source, tokens, cursor)
        .into_iter()
        .map(|symbol| (source[symbol.bytes].into(), symbol.detail))
        .collect()
}

/// Resolve a simple local variable in the current POU; member/type resolution is not provided.
/// Input and output positions are character offsets suitable for editor cursors.
pub fn local_definition(
    source: &str,
    cursor_chars: usize,
    dialect: Dialect,
) -> Option<Range<usize>> {
    if cursor_chars > source.chars().count() {
        return None;
    }
    let cursor = char_to_byte(source, cursor_chars);
    let tokens = lex(source, dialect);
    let token = tokens
        .iter()
        .find(|t| t.bytes.contains(&cursor))
        .filter(|t| t.kind == Kind::Identifier)
        .or_else(|| {
            tokens
                .iter()
                .find(|t| t.bytes.end == cursor && t.kind == Kind::Identifier)
        })?;
    if tokens
        .iter()
        .rev()
        .find(|previous| {
            previous.bytes.end <= token.bytes.start
                && !matches!(previous.kind, Kind::Whitespace | Kind::Comment)
        })
        .is_some_and(|previous| &source[previous.bytes.clone()] == ".")
    {
        return None;
    }
    let name = &source[token.bytes.clone()];
    let matches: Vec<_> = local_declarations(source, &tokens, cursor)
        .into_iter()
        .filter(|symbol| source[symbol.bytes.clone()].eq_ignore_ascii_case(name))
        .collect();
    if matches.len() != 1 {
        return None;
    }
    let bytes = &matches[0].bytes;
    Some(source[..bytes.start].chars().count()..source[..bytes.end].chars().count())
}

/// Source-local variable, instance-port, or direct type-use references.
pub fn references(source: &str, cursor_chars: usize, dialect: Dialect) -> Vec<Range<usize>> {
    if let Some(ranges) = source_types::references(source, cursor_chars, dialect) {
        return ranges;
    }
    let local = local_references(source, cursor_chars, dialect);
    if local.is_empty() {
        members::references(source, cursor_chars, dialect)
    } else {
        local
    }
}

/// Lexical references to a resolved local variable, including its declaration.
pub fn local_references(source: &str, cursor_chars: usize, dialect: Dialect) -> Vec<Range<usize>> {
    let Some(declaration) = local_definition(source, cursor_chars, dialect) else {
        return Vec::new();
    };
    let start = char_to_byte(source, declaration.start);
    let end = char_to_byte(source, declaration.end);
    let name = &source[start..end];
    let cursor = char_to_byte(source, cursor_chars);
    let tokens = lex(source, dialect);
    let boundary = |token: &Token| {
        token.kind == Kind::Keyword
            && contains(
                &[
                    "PROGRAM",
                    "FUNCTION",
                    "FUNCTION_BLOCK",
                    "CLASS",
                    "END_PROGRAM",
                    "END_FUNCTION",
                    "END_FUNCTION_BLOCK",
                    "END_CLASS",
                ],
                &source[token.bytes.clone()],
            )
    };
    let scope_start = tokens
        .iter()
        .filter(|t| boundary(t) && t.bytes.start <= cursor)
        .map(|t| t.bytes.start)
        .next_back()
        .unwrap_or(0);
    let scope_end = tokens
        .iter()
        .find(|t| boundary(t) && t.bytes.start > cursor)
        .map(|t| t.bytes.start)
        .unwrap_or(source.len());
    let mut result = Vec::new();
    let mut offset = 0;
    let mut previous_dot = false;
    let mut struct_depth = 0usize;
    for token in tokens {
        let text = &source[token.bytes.clone()];
        let length = text.chars().count();
        if token.kind == Kind::Keyword && text.eq_ignore_ascii_case("STRUCT") {
            struct_depth += 1;
        }
        if token.kind == Kind::Keyword && text.eq_ignore_ascii_case("END_STRUCT") {
            struct_depth = struct_depth.saturating_sub(1);
        }
        if token.bytes.start >= scope_start
            && token.bytes.start < scope_end
            && token.kind == Kind::Identifier
            && struct_depth == 0
            && !previous_dot
            && text.eq_ignore_ascii_case(name)
        {
            result.push(offset..offset + length);
        }
        if !matches!(token.kind, Kind::Comment | Kind::Whitespace) {
            previous_dot = text == ".";
        }
        offset += length;
    }
    result
}

fn local_declarations(source: &str, tokens: &[Token], cursor: usize) -> Vec<LocalDeclaration> {
    let significant: Vec<_> = tokens
        .iter()
        .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    let text = |i: usize| &source[significant[i].bytes.clone()];
    let mut scope = 0;
    for (i, token) in significant.iter().enumerate() {
        if token.bytes.start > cursor {
            break;
        }
        if contains(
            &[
                "PROGRAM",
                "FUNCTION",
                "FUNCTION_BLOCK",
                "CLASS",
                "END_PROGRAM",
                "END_FUNCTION",
                "END_FUNCTION_BLOCK",
                "END_CLASS",
            ],
            text(i),
        ) {
            scope = i;
        }
    }
    let mut result = Vec::new();
    let mut in_var = false;
    let mut section = String::new();
    let mut struct_depth = 0usize;
    let mut statement = scope;
    for i in scope..significant.len() {
        let word = text(i);
        if in_var && word.eq_ignore_ascii_case("STRUCT") {
            struct_depth += 1;
        }
        if in_var && word.eq_ignore_ascii_case("END_STRUCT") {
            struct_depth = struct_depth.saturating_sub(1);
        }
        if i > scope
            && contains(
                &[
                    "PROGRAM",
                    "FUNCTION",
                    "FUNCTION_BLOCK",
                    "CLASS",
                    "END_PROGRAM",
                    "END_FUNCTION",
                    "END_FUNCTION_BLOCK",
                    "END_CLASS",
                ],
                word,
            )
        {
            break;
        }
        if contains(
            &["VAR", "VAR_INPUT", "VAR_OUTPUT", "VAR_IN_OUT", "VAR_TEMP"],
            word,
        ) {
            in_var = true;
            section = word.to_ascii_uppercase();
            struct_depth = 0;
            statement = i + 1;
        } else if word.eq_ignore_ascii_case("END_VAR") {
            in_var = false;
        } else if in_var && struct_depth == 0 && word == ";" {
            if let Some(colon) = (statement..i).find(|j| text(*j) == ":") {
                // Skip located declarations until address syntax is modelled properly.
                if !(statement..colon).any(|j| text(j).eq_ignore_ascii_case("AT")) {
                    let type_end = (colon + 1..i).find(|j| text(*j) == ":").unwrap_or(i);
                    let ty = if colon + 1 < i && text(colon + 1).eq_ignore_ascii_case("STRUCT") {
                        "STRUCT".into()
                    } else {
                        (colon + 1..type_end)
                            .map(text)
                            .collect::<Vec<_>>()
                            .join(" ")
                    };
                    for token in significant.iter().take(colon).skip(statement) {
                        if token.kind == Kind::Identifier {
                            result.push(LocalDeclaration {
                                bytes: token.bytes.clone(),
                                detail: ty.clone(),
                                section: section.clone(),
                            });
                        }
                    }
                }
            }
            statement = i + 1;
        }
    }
    result
}

pub fn apply_completion(source: &mut String, range: Range<usize>, insert: &str) -> usize {
    let cursor_chars = source[..range.start].chars().count() + insert.chars().count();
    source.replace_range(range, insert);
    cursor_chars
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A pragma is one comment token, C++ with braces and quotes inside included (the sync
    /// library's {external …} blocks, Studio 0.999.167).
    #[test]
    fn a_pragma_with_cpp_inside_is_one_token() {
        let source = "X := 1;\n{external\n  if (a) { s = \"}\"; c = '{'; }\n}\nY := 2;";
        let tokens = lex(source, Dialect::Portable);
        let pragma: Vec<_> = tokens.iter().filter(|t| t.kind == Kind::Comment).collect();
        assert_eq!(pragma.len(), 1);
        assert_eq!(&source[pragma[0].bytes.clone()], "{external\n  if (a) { s = \"}\"; c = '{'; }\n}");
        assert!(tokens.iter().any(|t| &source[t.bytes.clone()] == "Y"), "the code after it is read");
        assert!(!tokens.iter().any(|t| t.kind == Kind::Keyword && source[t.bytes.clone()].eq_ignore_ascii_case("IF")));
    }
    /// A /* */ comment is one comment token, also when it runs to the end (Studio 0.999.179).
    #[test]
    fn a_c_style_comment_is_one_token() {
        let source = "X := 1; /* IF\n (* *) */ Y := 2; /* open";
        let tokens = lex(source, Dialect::Portable);
        let comments: Vec<_> = tokens.iter().filter(|t| t.kind == Kind::Comment).map(|t| &source[t.bytes.clone()]).collect();
        assert_eq!(comments, ["/* IF\n (* *) */", "/* open"]);
        assert!(tokens.iter().any(|t| &source[t.bytes.clone()] == "Y"));
    }
    #[test]
    fn local_info_reports_declared_type_section_and_location_without_initializer() {
        let source = "FUNCTION_BLOCK Drive\r\nVAR_INPUT Enable : BOOL := FALSE; END_VAR\r\nVAR Delay : TON; END_VAR\r\nEnable := TRUE; END_FUNCTION_BLOCK";
        let cursor = source.find("Enable :=").unwrap();
        let info = local_info(source, cursor, Dialect::Portable).unwrap();
        assert_eq!(info.name, "Enable");
        assert_eq!(info.declared_type, "BOOL");
        assert_eq!(info.section, "VAR_INPUT");
        assert_eq!(info.line, 2);
        let delay = local_info(source, source.find("Delay :").unwrap(), Dialect::Portable).unwrap();
        assert_eq!(delay.declared_type, "TON");
        assert_eq!(delay.section, "VAR");
    }
    #[test]
    fn local_references_exclude_other_scopes_comments_strings_and_members() {
        let source = "PROGRAM A VAR Lamp : BOOL; END_VAR Lamp := TRUE; END_PROGRAM\r\nPROGRAM B VAR Lamp : BOOL; END_VAR\r\nLamp := NOT lamp; (* Lamp *) Text := 'Lamp'; Device.Lamp := TRUE; END_PROGRAM";
        let at = source.rfind("NOT lamp").unwrap() + 4;
        let references = local_references(source, source[..at].chars().count(), Dialect::Portable);
        assert_eq!(references.len(), 3);
        for range in references {
            let name: String = source.chars().skip(range.start).take(range.len()).collect();
            assert!(name.eq_ignore_ascii_case("Lamp"));
            assert!(range.start > source.find("PROGRAM B").unwrap());
        }
        assert!(local_references(source, source.chars().count(), Dialect::Portable).is_empty());
    }
    #[test]
    fn inline_structure_fields_are_not_resolved_as_local_variables() {
        let source = "PROGRAM P VAR Value : STRUCT Field : BOOL; Other : INT; END_STRUCT; END_VAR Field := TRUE; END_PROGRAM";
        let cursor = source.find("Field :=").unwrap();
        assert!(local_definition(source, cursor, Dialect::Portable).is_none());
        assert!(!complete(source, cursor + 2, Dialect::Portable, true)
            .hints
            .iter()
            .any(|h| h.label == "Field"));
    }
    #[test]
    fn local_definition_respects_scope_case_and_utf8_offsets() {
        let source = "PROGRAM Other VAR Lamp : INT; END_VAR END_PROGRAM\r\nPROGRAM Main\r\nVAR Øvelse, Lamp : BOOL; END_VAR\r\nlAmP := Øvelse; END_PROGRAM";
        let at = source.find("lAmP :=").unwrap();
        let found =
            local_definition(source, source[..at].chars().count() + 4, Dialect::Portable).unwrap();
        assert_eq!(
            source
                .chars()
                .skip(found.start)
                .take(found.len())
                .collect::<String>(),
            "Lamp"
        );
        assert_eq!(
            found.start,
            source[..source.find("Lamp : BOOL").unwrap()]
                .chars()
                .count()
        );
        let at = source.rfind("Øvelse;").unwrap();
        let found =
            local_definition(source, source[..at].chars().count(), Dialect::Portable).unwrap();
        assert_eq!(found.len(), 6);
    }
    #[test]
    fn local_definition_rejects_comments_strings_members_and_ambiguous_names() {
        for (source, needle) in [
            ("PROGRAM P VAR X : BOOL; END_VAR // X\nEND_PROGRAM", "// X"),
            (
                "PROGRAM P VAR X : BOOL; END_VAR X := 'X'; END_PROGRAM",
                "'X'",
            ),
            (
                "PROGRAM P VAR X : BOOL; END_VAR Timer.X := TRUE; END_PROGRAM",
                "Timer.X",
            ),
            (
                "PROGRAM P VAR X : BOOL; x : BOOL; END_VAR X := TRUE; END_PROGRAM",
                "END_VAR X",
            ),
        ] {
            let cursor =
                source.find(needle).unwrap() + needle.len() - usize::from(needle.ends_with("'"));
            assert!(
                local_definition(source, cursor, Dialect::Portable).is_none(),
                "{source}"
            );
        }
        assert!(local_definition("X", 99, Dialect::Portable).is_none());
    }
    #[test]
    fn spans_preserve_utf8_and_handle_nested_comments_and_escapes() {
        let s = "(* æ (* IF *) ø *)\nNavn := 'it$'s'; // IF\nT#100ms + 16#FF + 1.2e-3";
        let t = lex(s, Dialect::Portable);
        assert_eq!(t.iter().map(|t| &s[t.bytes.clone()]).collect::<String>(), s);
        assert_eq!(&s[t[0].bytes.clone()], "(* æ (* IF *) ø *)");
        assert!(t
            .iter()
            .any(|t| t.kind == Kind::String && &s[t.bytes.clone()] == "'it$'s'"));
        for literal in ["T#100ms", "16#FF", "1.2e-3"] {
            assert!(t
                .iter()
                .any(|t| t.kind == Kind::Number && &s[t.bytes.clone()] == literal));
        }
    }
    #[test]
    fn profiles_do_not_leak_extensions() {
        assert!(complete("OR_", 3, Dialect::Portable, false)
            .hints
            .is_empty());
        assert_eq!(
            complete("OR_", 3, Dialect::Codesys, false).hints[0].label,
            "OR_ELSE"
        );
    }
    #[test]
    fn comments_strings_and_members_suppress_hints() {
        for s in ["(* IF", "// IF", "'IF", "'it$'", "Timer.IN", "T#100ms"] {
            assert!(
                complete(s, s.chars().count(), Dialect::Portable, true)
                    .hints
                    .is_empty(),
                "{s}"
            );
        }
    }
    #[test]
    fn local_declarations_respect_pou_and_ignore_comments() {
        let s = "PROGRAM Other VAR Leak : INT; END_VAR END_PROGRAM\nPROGRAM Main\nVAR (* Fake: BOOL; *) Lamp, Latch : BOOL; Delay : TON; END_VAR\nLa";
        let c = complete(s, s.chars().count(), Dialect::Portable, false);
        assert_eq!(
            c.hints.iter().map(|h| h.label.as_str()).collect::<Vec<_>>(),
            vec!["Lamp", "Latch"]
        );
        assert!(complete(s, s.chars().count(), Dialect::Portable, true)
            .hints
            .iter()
            .all(|h| h.label != "Leak" && h.label != "Fake"));
    }
    #[test]
    fn completion_replaces_whole_identifier_and_uses_character_cursor() {
        let mut s = "// ø\nLaMp".to_string();
        let c = complete(&s, 7, Dialect::Portable, true);
        let pos = apply_completion(&mut s, c.replace, "Lamp");
        assert_eq!(s, "// ø\nLamp");
        assert_eq!(pos, 9);
    }
}
