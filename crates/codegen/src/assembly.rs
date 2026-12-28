//! The build source Studio hands to the compiler (moved from Studio's source_bundle and
//! build_diagnostics in Studio 0.999.263): every part in its own marked section, so a
//! compiler message can be traced back to its object and line, and the methods and properties
//! of a function block, an interface or a class put inside it where STruC++ wants them.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use crate::lex::{lex, Dialect, Kind};

/// The marker that starts the text of `name` (object `object` of the project, if any).
pub fn marker(name: &str, object: Option<usize>) -> String {
    let value = serde_json::json!({"source":name,"object":object})
        .to_string()
        .replace('*', r"\u002a");
    format!("(* @procerion-source {value} *)\n")
}

/// A marker for an object whose text goes on from line `line` (1 is the first): the rest of a
/// function block after the methods put inside it (0.999.168).
pub fn marker_at(name: &str, object: Option<usize>, line: usize) -> String {
    let value = serde_json::json!({"source":name,"object":object,"line":line})
        .to_string()
        .replace('*', r"\u002a");
    format!("(* @procerion-source {value} *)\n")
}

/// The marker that ends a part.
pub const END: &str = "\n(* @procerion-end-source *)\n";

/// Where the members of a part go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// After a function block's header and VAR sections, before its body.
    AfterDeclarations,
    /// Before the last keyword (`END_INTERFACE`, `END_CLASS`).
    Before(&'static str),
}

/// A method or property of a part.
#[derive(Clone, Debug)]
pub struct Member<'a> {
    pub name: &'a str,
    pub object: usize,
    pub text: &'a str,
}

/// One object of the project in the build source.
#[derive(Clone, Debug)]
pub struct Part<'a> {
    pub name: &'a str,
    pub object: usize,
    pub text: std::borrow::Cow<'a, str>,
    pub place: Place,
    pub members: Vec<Member<'a>>,
}

/// The parts (data types, global variables, function blocks …) and then the entry programs
/// as (name, object, text), each marked.
pub fn assemble(parts: &[Part], entries: &[(String, Option<usize>, String)]) -> String {
    let mut source = String::new();
    for part in parts {
        source.push_str(&marker(part.name, Some(part.object)));
        push_with_members(&mut source, part);
        source.push_str(END);
    }
    for (position, (name, object, entry)) in entries.iter().enumerate() {
        if position > 0 {
            source.push('\n');
        }
        source.push_str(&marker(name, *object));
        source.push_str(entry);
        source.push_str(END);
    }
    source
}

/// The part's text, with its members put in after its declarations and before its body, or
/// before its END_INTERFACE (0.999.168) or END_CLASS (0.999.181), each in its own marked
/// section; after them a marker takes the line count back to the part's own text.
pub fn push_with_members(source: &mut String, part: &Part) {
    let text: &str = &part.text;
    let place = |text: &str| match part.place {
        Place::Before(keyword) => end_keyword(text, keyword),
        Place::AfterDeclarations => after_declarations(text),
    };
    let Some(at) = part.members.first().and_then(|_| place(text)) else {
        source.push_str(text);
        return;
    };
    source.push_str(&text[..at]);
    if !text[..at].ends_with('\n') {
        source.push('\n');
    }
    for member in &part.members {
        source.push_str(&marker(member.name, Some(member.object)));
        source.push_str(member.text);
        if !member.text.ends_with('\n') {
            source.push('\n');
        }
    }
    let line = text[..at].matches('\n').count() + 1;
    source.push_str(&marker_at(part.name, Some(part.object), line));
    source.push_str(&text[at..]);
}

/// Where a function block's body starts: after its header (name, EXTENDS, IMPLEMENTS) and its
/// VAR sections.
pub fn after_declarations(text: &str) -> Option<usize> {
    let tokens: Vec<_> = lex(text, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Comment | Kind::Whitespace))
        .collect();
    let word = |i: usize| tokens.get(i).map(|t| text[t.bytes.clone()].to_ascii_uppercase()).unwrap_or_default();
    let mut i = tokens.iter().position(|t| text[t.bytes.clone()].eq_ignore_ascii_case("FUNCTION_BLOCK"))? + 1;
    while matches!(word(i).as_str(), "ABSTRACT" | "FINAL" | "PUBLIC" | "INTERNAL") {
        i += 1;
    }
    let mut end = tokens.get(i)?.bytes.end;
    i += 1;
    loop {
        match word(i).as_str() {
            "EXTENDS" | "IMPLEMENTS" => {
                i += 1;
                end = tokens.get(i)?.bytes.end;
                i += 1;
                while word(i) == "," {
                    end = tokens.get(i + 1)?.bytes.end;
                    i += 2;
                }
            }
            section if section.starts_with("VAR") => {
                while word(i) != "END_VAR" {
                    i += 1;
                    tokens.get(i)?;
                }
                end = tokens[i].bytes.end;
                i += 1;
            }
            _ => break,
        }
    }
    // After the rest of that line.
    Some(text[end..].find('\n').map_or(text.len(), |n| end + n + 1))
}

/// Where the last `keyword` outside comments and strings starts.
pub fn end_keyword(text: &str, keyword: &str) -> Option<usize> {
    lex(text, Dialect::Portable)
        .into_iter()
        .filter(|token| matches!(token.kind, Kind::Keyword | Kind::Identifier))
        .filter(|token| text[token.bytes.clone()].eq_ignore_ascii_case(keyword))
        .map(|token| token.bytes.start)
        .next_back()
}
