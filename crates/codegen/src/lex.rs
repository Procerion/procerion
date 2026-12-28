//! The lexer of IEC 61131-3 Structured Text, shared by the generators and Studio's language
//! services (moved from st-language in Studio 0.999.259).
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use std::ops::Range;

pub const KEYWORDS: &[&str] = &[
    "PROGRAM",
    "END_PROGRAM",
    "FUNCTION",
    "END_FUNCTION",
    "FUNCTION_BLOCK",
    "END_FUNCTION_BLOCK",
    "VAR",
    "VAR_INPUT",
    "VAR_OUTPUT",
    "VAR_IN_OUT",
    "VAR_TEMP",
    "VAR_GLOBAL",
    "VAR_EXTERNAL",
    "VAR_CONFIG",
    "INITIAL_STEP",
    "END_STEP",
    "TRANSITION",
    "END_TRANSITION",
    "END_ACTION",
    "VAR_ACCESS",
    "END_VAR",
    "CONSTANT",
    "RETAIN",
    "NON_RETAIN",
    "IF",
    "THEN",
    "ELSIF",
    "ELSE",
    "END_IF",
    "CASE",
    "OF",
    "END_CASE",
    "FOR",
    "TO",
    "BY",
    "DO",
    "END_FOR",
    "WHILE",
    "END_WHILE",
    "REPEAT",
    "UNTIL",
    "END_REPEAT",
    "EXIT",
    "RETURN",
    "AND",
    "OR",
    "XOR",
    "NOT",
    "MOD",
    "TYPE",
    "END_TYPE",
    "ARRAY",
    "STRUCT",
    "END_STRUCT",
    "UNION",
    "END_UNION",
    "AT",
    "CONFIGURATION",
    "END_CONFIGURATION",
    "RESOURCE",
    "END_RESOURCE",
    "TASK",
    "WITH",
    "ON",
    "R_EDGE",
    "F_EDGE",
    // Object-oriented ST (IEC 61131-3 6.6.5-6.6.7; Studio 0.999.168). GET and SET stay names.
    "METHOD",
    "END_METHOD",
    "PROPERTY",
    "END_PROPERTY",
    "END_GET",
    "END_SET",
    "INTERFACE",
    "END_INTERFACE",
    // CLASS (IEC 61131-3 6.6.5; Studio 0.999.180, rewritten to FUNCTION_BLOCK before STruC++).
    "CLASS",
    "END_CLASS",
    // Namespaces (IEC 61131-3 6.9; Studio 0.999.186, flattened before STruC++).
    "NAMESPACE",
    "END_NAMESPACE",
    "USING",
    "IMPLEMENTS",
    "EXTENDS",
    "THIS",
    "SUPER",
    "ABSTRACT",
    "FINAL",
    "OVERRIDE",
    "PUBLIC",
    "PRIVATE",
    "PROTECTED",
    "INTERNAL",
];
pub const TYPES: &[&str] = &[
    "BOOL",
    "BYTE",
    "WORD",
    "DWORD",
    "LWORD",
    "SINT",
    "INT",
    "DINT",
    "LINT",
    "USINT",
    "UINT",
    "UDINT",
    "ULINT",
    "REAL",
    "LREAL",
    "TIME",
    "LTIME",
    "DATE",
    "LDATE",
    "TIME_OF_DAY",
    "LTIME_OF_DAY",
    "TOD",
    "LTOD",
    "DATE_AND_TIME",
    "LDATE_AND_TIME",
    "DT",
    "LDT",
    "STRING",
    "WSTRING",
    "USTRING",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Dialect {
    #[default]
    Portable,
    Codesys,
}
impl Dialect {
    pub fn label(self) -> &'static str {
        match self {
            Self::Portable => "Portabel ST-basis",
            Self::Codesys => "ST + utvalgte ExST-operatorer",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    Type,
    Identifier,
    Number,
    String,
    Comment,
    Operator,
    Whitespace,
    Extension,
}
#[derive(Clone, Debug)]
pub struct Token {
    pub bytes: Range<usize>,
    pub kind: Kind,
}
fn ident(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}
fn contains(words: &[&str], word: &str) -> bool {
    words.iter().any(|w| w.eq_ignore_ascii_case(word))
}

// All spans are byte ranges on UTF-8 boundaries. Editor cursors use character offsets.
pub fn lex(source: &str, dialect: Dialect) -> Vec<Token> {
    let mut result = Vec::new();
    let mut i = 0;
    while i < source.len() {
        let start = i;
        let c = source[i..].chars().next().unwrap();
        let kind;
        if source[i..].starts_with("//") {
            i += source[i..].find('\n').unwrap_or(source.len() - i);
            kind = Kind::Comment;
        } else if source[i..].starts_with("(*") {
            i += 2;
            let mut depth = 1;
            while i < source.len() && depth > 0 {
                if source[i..].starts_with("(*") {
                    depth += 1;
                    i += 2;
                } else if source[i..].starts_with("*)") {
                    depth -= 1;
                    i += 2;
                } else {
                    i += source[i..].chars().next().unwrap().len_utf8();
                }
            }
            kind = Kind::Comment;
        } else if source[i..].starts_with("/*") {
            // IEC 61131-3 table 3, not nested; the build rewrites it for STruC++ (0.999.179).
            i += source[i + 2..].find("*/").map_or(source.len() - i, |end| end + 4);
            kind = Kind::Comment;
        } else if c == '{' {
            // A pragma, e.g. STruC++'s {external …} with C++ inside: to the matching brace,
            // nested braces and quoted text included, as STruC++ reads it.
            i += 1;
            let mut depth = 1;
            while i < source.len() && depth > 0 {
                let next = source[i..].chars().next().unwrap();
                i += next.len_utf8();
                match next {
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    '"' | '\'' => {
                        while i < source.len() {
                            let quoted = source[i..].chars().next().unwrap();
                            i += quoted.len_utf8();
                            if quoted == '\\' && i < source.len() {
                                i += source[i..].chars().next().unwrap().len_utf8();
                            } else if quoted == next || quoted == '\n' {
                                break;
                            }
                        }
                    }
                    _ => {}
                }
            }
            kind = Kind::Comment;
        } else if c == '\'' || c == '"' {
            i += 1;
            while i < source.len() {
                let next = source[i..].chars().next().unwrap();
                i += next.len_utf8();
                if next == '$' {
                    if i < source.len() {
                        i += source[i..].chars().next().unwrap().len_utf8();
                    }
                } else if next == c {
                    break;
                }
            }
            kind = Kind::String;
        } else if c.is_whitespace() {
            i += c.len_utf8();
            while i < source.len() && source[i..].chars().next().unwrap().is_whitespace() {
                i += source[i..].chars().next().unwrap().len_utf8();
            }
            kind = Kind::Whitespace;
        } else if ident(c) {
            i += c.len_utf8();
            while i < source.len() && ident(source[i..].chars().next().unwrap()) {
                i += source[i..].chars().next().unwrap().len_utf8();
            }
            let word = &source[start..i];
            if i < source.len() && source.as_bytes()[i] == b'#' {
                // Typed and based literals, including T#100ms and DATE#2026-10-27.
                i += 1;
                while i < source.len() {
                    let next = source[i..].chars().next().unwrap();
                    if !(ident(next) || matches!(next, '#' | '.' | ':' | '-' | '+')) {
                        break;
                    }
                    if matches!(next, '-' | '+')
                        && !word.eq_ignore_ascii_case("DATE")
                        && !word.eq_ignore_ascii_case("D")
                        && !word.eq_ignore_ascii_case("DT")
                        && !word.eq_ignore_ascii_case("DATE_AND_TIME")
                        && i > start
                        && !matches!(source.as_bytes()[i - 1], b'#' | b'e' | b'E')
                    {
                        break;
                    }
                    i += next.len_utf8();
                }
                kind = Kind::Number;
            } else if c.is_ascii_digit() {
                while i < source.len() {
                    let b = source.as_bytes()[i];
                    if (b == b'.' && !source[i..].starts_with(".."))
                        || b.is_ascii_alphanumeric()
                        || b == b'_'
                        || (matches!(b, b'+' | b'-')
                            && matches!(source.as_bytes()[i - 1], b'e' | b'E'))
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
                kind = Kind::Number;
            } else if word.eq_ignore_ascii_case("TRUE") || word.eq_ignore_ascii_case("FALSE") {
                kind = Kind::Number;
            } else if contains(TYPES, word) {
                kind = Kind::Type;
            } else if contains(KEYWORDS, word) {
                kind = Kind::Keyword;
            } else if dialect == Dialect::Codesys && contains(&["AND_THEN", "OR_ELSE"], word) {
                kind = Kind::Extension;
            } else {
                kind = Kind::Identifier;
            }
        } else {
            i += c.len_utf8();
            kind = Kind::Operator;
        }
        result.push(Token {
            bytes: start..i,
            kind,
        });
    }
    result
}
