//! Documentation from exact analyzed declarations, never from a name-only match.
use crate::build_diagnostics::Diagnostic;
use std::{collections::BTreeMap, sync::Arc};
#[derive(Debug)]
pub struct Details {
    pub declaration: String,
    pub documentation: String,
}
type LocationKey = (String, Option<usize>, usize, usize, String);
pub struct Index<'a> {
    segments: Vec<(String, Option<usize>, &'a str)>,
    cache: BTreeMap<LocationKey, Option<Arc<Details>>>,
}
impl<'a> Index<'a> {
    pub fn new(context: &'a str) -> Self {
        let mut segments = Vec::new();
        let mut active: Option<(String, Option<usize>, usize)> = None;
        let mut offset = 0;
        for line in context.split_inclusive('\n') {
            let text = line.trim_end_matches(['\r', '\n']);
            let marker = text
                .strip_prefix("(* @procerion-source ")
                .and_then(|text| text.strip_suffix(" *)"))
                .and_then(|json| serde_json::from_str::<serde_json::Value>(json).ok());
            if marker.is_some() || text == "(* @procerion-end-source *)" {
                if let Some((name, object, start)) = active.take() {
                    segments.push((name, object, &context[start..offset]));
                }
                if let Some(value) = marker {
                    if let Some(name) = value["source"].as_str() {
                        active = Some((
                            name.to_owned(),
                            value["object"]
                                .as_u64()
                                .and_then(|n| usize::try_from(n).ok()),
                            offset + line.len(),
                        ));
                    }
                }
            }
            offset += line.len();
        }
        if let Some((name, object, start)) = active {
            segments.push((name, object, &context[start..]));
        }
        Self {
            segments,
            cache: BTreeMap::new(),
        }
    }
    pub fn source_for(&self, location: &Diagnostic) -> Option<&'a str> {
        self.segments
            .iter()
            .find(|(name, object, _)| name == &location.source && object == &location.object)
            .map(|(_, _, source)| *source)
    }
    pub fn get(&mut self, location: &Diagnostic) -> Option<Arc<Details>> {
        let key = (
            location.source.clone(),
            location.object,
            location.line,
            location.column,
            location.code_line.clone(),
        );
        if let Some(value) = self.cache.get(&key) {
            return value.clone();
        }
        let result = self
            .segments
            .iter()
            .find(|(name, object, _)| name == &location.source && object == &location.object)
            .and_then(|(_, _, source)| {
                describe(source, location.line, location.column, &location.code_line)
            })
            .map(Arc::new);
        self.cache.insert(key, result.clone());
        result
    }
}
fn clean(comment: &str) -> String {
    let text = if let Some(text) = comment.strip_prefix("//") {
        text.trim_start_matches('/')
    } else {
        comment
            .strip_prefix("(*")
            .and_then(|text| text.strip_suffix("*)"))
            .unwrap_or(comment)
    };
    text.lines()
        .map(|line| line.trim().trim_start_matches('*').trim())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}
pub fn describe(source: &str, line: usize, column: usize, code_line: &str) -> Option<Details> {
    let declaration = source.lines().nth(line.checked_sub(1)?)?;
    if declaration.trim() != code_line.trim() {
        return None;
    }
    let start = source
        .split_inclusive('\n')
        .take(line - 1)
        .map(str::len)
        .sum::<usize>();
    let byte = start
        + declaration
            .char_indices()
            .nth(column.checked_sub(1)?)
            .map(|(byte, _)| byte)?;
    let tokens = st_language::lex(source, st_language::Dialect::Codesys);
    let mut comments = Vec::new();
    for token in tokens.iter().filter(|token| token.bytes.end <= byte).rev() {
        if token.kind == st_language::Kind::Whitespace {
            if source[token.bytes.clone()].matches('\n').count() > 1 {
                break;
            }
            continue;
        }
        if token.kind != st_language::Kind::Comment {
            break;
        }
        let line_start = source[..token.bytes.start].rfind('\n').map_or(0, |n| n + 1);
        if !source[line_start..token.bytes.start].trim().is_empty() {
            break;
        }
        comments.push(clean(&source[token.bytes.clone()]));
        if comments.len() >= 20 {
            break;
        }
    }
    comments.reverse();
    // Lexing keeps comment-like text in string literals out of documentation.
    for token in tokens.iter().filter(|token| {
        token.kind == st_language::Kind::Comment
            && token.bytes.start >= byte
            && token.bytes.start < start + declaration.len()
    }) {
        comments.push(clean(&source[token.bytes.clone()]));
    }
    Some(Details {
        declaration: declaration.trim().chars().take(500).collect(),
        documentation: comments
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .take(4000)
            .collect(),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn documentation_handles_block_comments_inline_comments_unicode_and_crlf() {
        let source="VAR\r\n(** Målt trykk.\r\n * Enhet: bar.\r\n *)\r\nPressure : REAL := 1.5; // Initial reading\r\nEND_VAR";
        let info = describe(source, 5, 1, "Pressure : REAL := 1.5; // Initial reading").unwrap();
        assert_eq!(
            info.documentation,
            "Målt trykk.\nEnhet: bar.\nInitial reading"
        );
        assert!(info.declaration.contains("REAL := 1.5"));
        assert!(describe(source, 5, 1, "changed declaration").is_none());
    }
    #[test]
    fn comments_on_prior_statements_and_string_contents_are_not_documentation() {
        let source =
            "VAR\nFirst:BOOL; // First only\nSecond:STRING := '// not a comment';\nEND_VAR";
        assert!(
            describe(source, 3, 1, "Second:STRING := '// not a comment';")
                .unwrap()
                .documentation
                .is_empty()
        );
        let separated = "VAR\n// Unrelated\n\nFlag:BOOL;\nEND_VAR";
        assert!(describe(separated, 4, 1, "Flag:BOOL;")
            .unwrap()
            .documentation
            .is_empty());
    }
    #[test]
    fn source_identity_prevents_cross_pou_documentation_leaks() {
        let context=format!("{}VAR\n// First description\nFlag:BOOL;\nEND_VAR\n(* @procerion-end-source *)\n{}VAR\n// Second description\nFlag:BOOL;\nEND_VAR",crate::build_diagnostics::marker("A",Some(1)),crate::build_diagnostics::marker("B",Some(2)));
        let mut index = Index::new(&context);
        let mut location = Diagnostic {
            source: "B".into(),
            object: Some(2),
            line: 3,
            column: 1,
            message: String::new(),
            code_line: "Flag:BOOL;".into(),
        };
        assert_eq!(
            index.get(&location).unwrap().documentation,
            "Second description"
        );
        location.object = Some(1);
        assert!(index.get(&location).is_none());
    }
}
