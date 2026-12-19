//! Help pages for Procerion Logic Studio, its tools and the MCP server.
//!
//! The content is data, not code: `content/<language>/<id>.md` holds one page per language
//! (`en`, `nb`, `de`, `fr`), `content/examples/<name>.st` the examples, which are shared by all
//! languages and built by a test with the same compiler as Studio, and
//! `content/categories.tsv` the category names. A missing page falls back to English, then to
//! Norwegian.
//!
//! A page starts with a front matter block:
//!
//! ```text
//! ---
//! title: FUNCTION_BLOCK
//! category: pou
//! keys: FUNCTION_BLOCK, END_FUNCTION_BLOCK
//! ---
//! ```
//!
//! The body is a small Markdown subset: `#`/`##` headings, paragraphs, `- ` bullets, fenced code
//! blocks, `` `code` `` spans, `[[ID]]` links to other pages and `{{example NAME}}` lines.
//!
//! An example is a complete source that builds as it stands. Statement examples mark the part
//! that is inserted at the cursor with `(* @insert *)` … `(* @end *)` and the declarations it
//! needs with `(* @declare *)` … `(* @end *)`; without markers the whole file is inserted.
//! A line `(* @fields T#5S, 12 *)` names values to fill in after inserting: Studio selects the
//! first and Tab steps to the next, as in a snippet.

mod files {
    include!(concat!(env!("OUT_DIR"), "/files.rs"));
}

/// The languages the help is written for, in the order of the language menu.
pub const LANGUAGES: [&str; 4] = ["en", "nb", "de", "fr"];

/// One help page in one language.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: &'static str,
    /// The language the page was found in (after fallback).
    pub language: &'static str,
    pub title: String,
    pub category: String,
    /// Words that open this page (upper case), for example `FUNCTION_BLOCK`, `END_FUNCTION_BLOCK`.
    pub keys: Vec<String>,
    /// The first paragraph, as plain text: the short description in code completion.
    pub summary: String,
    pub body: &'static str,
}

/// A rendered piece of a page body.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    Bullet(String),
    /// A fenced code block (syntax, not insertable).
    Code(String),
    Example(Example),
}

/// An example from `content/examples`.
#[derive(Clone, Debug, PartialEq)]
pub struct Example {
    pub name: String,
    /// The whole source, as the build test compiles it.
    pub source: &'static str,
    /// Declaration lines the inserted code needs, if any.
    pub declarations: Option<String>,
    /// What "Insert" puts at the cursor.
    pub code: String,
    /// Values to fill in after inserting, in Tab order (`(* @fields T#5S, 12 *)`). Each is the
    /// first whole token with that text in the inserted code, after the previous field.
    pub fields: Vec<String>,
}

/// A piece of inline text.
#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Code(String),
    /// A link to another page: (page id, shown text).
    Link(String, String),
}

/// Help files from extensions: (file name, text, extension name). Set by `set_external`.
static EXTERNAL: std::sync::RwLock<Vec<(&'static str, &'static str, &'static str)>> =
    std::sync::RwLock::new(Vec::new());

/// The built-in files followed by the extensions' files.
fn all() -> Vec<(&'static str, &'static str)> {
    let mut files: Vec<(&'static str, &'static str)> = files::FILES.to_vec();
    if let Ok(external) = EXTERNAL.read() {
        files.extend(external.iter().map(|(name, text, _)| (*name, *text)));
    }
    files
}

fn file(name: &str) -> Option<&'static str> {
    all()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, text)| text)
}

/// The extension a page comes from, `None` for the built-in help.
pub fn origin(id: &str) -> Option<&'static str> {
    let external = EXTERNAL.read().ok()?;
    external
        .iter()
        .find(|(name, _, _)| {
            name.split_once('/')
                .and_then(|(_, rest)| rest.strip_suffix(".md"))
                == Some(id)
        })
        .map(|(_, _, origin)| *origin)
}

/// Replaces the help files from extensions. Each extension gives its name and its files with
/// the same layout as `content/` (`en/ID.md`, `examples/NAME.st`, …). A file that would replace a
/// built-in one, or that is not a page in a known language or an example, is skipped and
/// reported. The texts live for the rest of the program (a reload adds new copies).
pub fn set_external(extensions: Vec<(String, Vec<(String, String)>)>) -> Vec<String> {
    let mut problems = Vec::new();
    let mut accepted: Vec<(&'static str, &'static str, &'static str)> = Vec::new();
    for (origin, files) in extensions {
        let origin: &'static str = Box::leak(origin.into_boxed_str());
        for (name, text) in files {
            let name = name.replace('\\', "/");
            let valid = match name.split_once('/') {
                Some(("examples", rest)) => rest.ends_with(".st") && !rest.contains('/'),
                Some((language, rest)) => {
                    LANGUAGES.contains(&language) && rest.ends_with(".md") && !rest.contains('/')
                }
                None => false,
            };
            if !valid {
                problems.push(format!("{origin}: {name}: not a help page or example"));
            } else if files::FILES.iter().any(|(n, _)| *n == name)
                || accepted.iter().any(|(n, _, _)| *n == name)
            {
                problems.push(format!(
                    "{origin}: {name}: already provided by another help source"
                ));
            } else {
                let name: &'static str = Box::leak(name.into_boxed_str());
                let text: &'static str = Box::leak(text.into_boxed_str());
                accepted.push((name, text, origin));
            }
        }
    }
    if let Ok(mut external) = EXTERNAL.write() {
        *external = accepted;
    }
    problems
}

/// Every page id, in any language.
pub fn ids() -> Vec<&'static str> {
    let mut ids: Vec<_> = all()
        .into_iter()
        .filter_map(|(name, _)| {
            let (language, rest) = name.split_once('/')?;
            LANGUAGES.contains(&language).then_some(())?;
            rest.strip_suffix(".md")
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn fallback(language: &str) -> impl Iterator<Item = &'static str> + '_ {
    LANGUAGES
        .iter()
        .copied()
        .filter(move |l| *l == language)
        .chain(["en", "nb"])
}

/// The page `id` in `language`, else English, else Norwegian.
pub fn page(id: &str, language: &str) -> Option<Page> {
    fallback(language).find_map(|language| {
        let (stored_id, text) = all()
            .into_iter()
            .find(|(name, _)| {
                name.strip_prefix(language)
                    .and_then(|n| n.strip_prefix('/'))
                    .and_then(|n| n.strip_suffix(".md"))
                    == Some(id)
            })
            .map(|(name, text)| (&name[language.len() + 1..name.len() - 3], text))?;
        parse(stored_id, language, text).ok()
    })
}

/// Whether the page `id` exists in `language` itself (no fallback).
pub fn translated(id: &str, language: &str) -> bool {
    file(&format!("{language}/{id}.md")).is_some()
}

/// The page a word opens (`FUNC` does not, `function_block` does), in `language`.
pub fn find(word: &str, language: &str) -> Option<Page> {
    let word = word.trim().to_ascii_uppercase();
    if word.is_empty() {
        return None;
    }
    ids()
        .into_iter()
        .filter_map(|id| page(id, language))
        .find(|page| page.keys.contains(&word))
        .or_else(|| {
            ids()
                .into_iter()
                .filter_map(|id| page(id, language))
                .find(|page| {
                    page.keys
                        .iter()
                        .any(|key| key.contains('*') && glob(key, &word))
                })
        })
}

/// `*` stands for one or more characters: `*_TO_*` matches `INT_TO_REAL`, not `_TO_`.
fn glob(pattern: &str, word: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    let mut rest = word;
    for (i, part) in parts.iter().enumerate() {
        let first = i == 0;
        let last = i == parts.len() - 1;
        if first {
            let Some(after) = rest.strip_prefix(part) else {
                return false;
            };
            rest = after;
            continue;
        }
        // The `*` before this part takes at least one character.
        if rest.is_empty() {
            return false;
        }
        if last {
            return part.is_empty() || (rest.len() > part.len() && rest.ends_with(part));
        }
        match rest[1..].find(part) {
            Some(at) => rest = &rest[1 + at + part.len()..],
            None => return false,
        }
    }
    rest.is_empty()
}

/// All pages in `language`, by category and title.
pub fn pages(language: &str) -> Vec<Page> {
    let order: Vec<String> = categories().into_iter().map(|(id, _)| id).collect();
    let mut pages: Vec<Page> = ids()
        .into_iter()
        .filter_map(|id| page(id, language))
        .collect();
    pages.sort_by_key(|p| {
        (
            order
                .iter()
                .position(|c| *c == p.category)
                .unwrap_or(usize::MAX),
            p.title.clone(),
        )
    });
    pages
}

/// Pages whose title, keys or text contain every word of `query` (case-insensitive), best
/// matches (title or key) first. An empty query gives all pages.
pub fn search(query: &str, language: &str) -> Vec<Page> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(u8, Page)> = pages(language)
        .into_iter()
        .filter_map(|page| {
            let title = page.title.to_lowercase();
            let keys = page.keys.join(" ").to_lowercase();
            let body = page.body.to_lowercase();
            if !words
                .iter()
                .all(|w| title.contains(w) || keys.contains(w) || body.contains(w))
            {
                return None;
            }
            let rank = if words.iter().all(|w| title.contains(w) || keys.contains(w)) {
                0
            } else {
                1
            };
            Some((rank, page))
        })
        .collect();
    hits.sort_by_key(|(rank, _)| *rank);
    hits.into_iter().map(|(_, page)| page).collect()
}

/// The categories as (id, name in `language`), in display order.
pub fn categories() -> Vec<(String, [String; 4])> {
    file("categories.tsv")
        .unwrap_or("")
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|line| {
            let mut cells = line.split('\t').map(str::trim);
            let id = cells.next()?.to_string();
            let names: Vec<String> = cells.map(String::from).collect();
            let get = |i: usize| names.get(i).cloned().unwrap_or_else(|| id.clone());
            Some((id.clone(), [get(0), get(1), get(2), get(3)]))
        })
        .collect()
}

/// The name of category `id` in `language`.
pub fn category_name(id: &str, language: &str) -> String {
    let index = LANGUAGES.iter().position(|l| *l == language).unwrap_or(0);
    categories()
        .into_iter()
        .find(|(c, _)| c == id)
        .map(|(_, names)| names[index].clone())
        .unwrap_or_else(|| id.to_string())
}

/// The example `name`, if it exists.
pub fn example(name: &str) -> Option<Example> {
    let source = file(&format!("examples/{name}.st"))?;
    let section = |marker: &str| {
        let start = source.find(marker)? + marker.len();
        let end = start + source[start..].find("(* @end *)")?;
        let text = source[start..end].trim_start_matches(['\r', '\n']);
        Some(dedent(text.trim_end()))
    };
    let code = section("(* @insert *)").unwrap_or_else(|| strip_markers(source).trim().to_string());
    let fields = source
        .lines()
        .find_map(|l| l.trim().strip_prefix(FIELDS)?.strip_suffix("*)"))
        .map(|list| {
            list.split(',')
                .map(|f| f.trim().to_string())
                .filter(|f| !f.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Some(Example {
        name: name.to_string(),
        source,
        declarations: section("(* @declare *)"),
        code,
        fields,
    })
}

const FIELDS: &str = "(* @fields ";

/// The byte ranges of `fields` in `text`, searched in order from `from`: each is the first
/// whole token with that text after the previous one. `None` when one is missing.
pub fn field_ranges(text: &str, from: usize, fields: &[String]) -> Option<Vec<std::ops::Range<usize>>> {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '#' || c == '.';
    let mut at = from;
    let mut ranges = Vec::new();
    for field in fields {
        let mut search = at;
        let start = loop {
            let found = search + text.get(search..)?.find(field.as_str())?;
            let end = found + field.len();
            let before = text[..found].chars().next_back().is_some_and(word);
            let after = text[end..].chars().next().is_some_and(word);
            if !before && !after {
                break found;
            }
            search = end;
        };
        at = start + field.len();
        ranges.push(start..at);
    }
    Some(ranges)
}

/// Every example name.
pub fn example_names() -> Vec<&'static str> {
    all()
        .into_iter()
        .filter_map(|(name, _)| name.strip_prefix("examples/")?.strip_suffix(".st"))
        .collect()
}

/// The source without the marker comments (what is shown as "the whole example").
pub fn strip_markers(source: &str) -> String {
    source
        .lines()
        .filter(|l| {
            let l = l.trim();
            !matches!(l, "(* @insert *)" | "(* @declare *)" | "(* @end *)") && !l.starts_with(FIELDS)
        })
        .map(|l| format!("{l}\n"))
        .collect()
}

fn dedent(text: &str) -> String {
    let indent = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    text.lines()
        .map(|l| l.get(indent..).unwrap_or(l.trim_start()))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse(id: &'static str, language: &'static str, text: &'static str) -> Result<Page, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let rest = text
        .strip_prefix("---")
        .ok_or_else(|| format!("{language}/{id}: no front matter"))?;
    let end = rest
        .find("\n---")
        .ok_or_else(|| format!("{language}/{id}: front matter not closed"))?;
    let (head, body) = (&rest[..end], &rest[end + 4..]);
    let body = body.trim_start_matches(['\r', '\n']);
    let field = |name: &str| {
        head.lines().find_map(|line| {
            let (key, value) = line.split_once(':')?;
            (key.trim() == name).then(|| value.trim().to_string())
        })
    };
    let title = field("title").ok_or_else(|| format!("{language}/{id}: no title"))?;
    let category = field("category").ok_or_else(|| format!("{language}/{id}: no category"))?;
    let keys = field("keys")
        .unwrap_or_default()
        .split(',')
        .map(|k| k.trim().to_ascii_uppercase())
        .filter(|k| !k.is_empty())
        .collect();
    let summary = blocks(body)
        .into_iter()
        .find_map(|b| match b {
            Block::Paragraph(text) => Some(plain(&text)),
            _ => None,
        })
        .unwrap_or_default();
    Ok(Page {
        id,
        language,
        title,
        category,
        keys,
        summary,
        body,
    })
}

/// The body as blocks.
pub fn blocks(body: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut paragraph: Vec<&str> = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let flush = |paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>| {
        if !paragraph.is_empty() {
            blocks.push(Block::Paragraph(paragraph.join(" ")));
            paragraph.clear();
        }
    };
    for line in body.lines() {
        let trimmed = line.trim_end();
        if let Some(lines) = &mut code {
            if trimmed.trim_start().starts_with("```") {
                blocks.push(Block::Code(lines.join("\n")));
                code = None;
            } else {
                lines.push(trimmed);
            }
            continue;
        }
        let t = trimmed.trim_start();
        if t.starts_with("```") {
            flush(&mut paragraph, &mut blocks);
            code = Some(Vec::new());
        } else if t.is_empty() {
            flush(&mut paragraph, &mut blocks);
        } else if let Some(text) = t.strip_prefix("## ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading {
                level: 2,
                text: text.trim().into(),
            });
        } else if let Some(text) = t.strip_prefix("# ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Heading {
                level: 1,
                text: text.trim().into(),
            });
        } else if let Some(text) = t.strip_prefix("- ") {
            flush(&mut paragraph, &mut blocks);
            blocks.push(Block::Bullet(text.trim().into()));
        } else if let Some(name) = t
            .strip_prefix("{{example ")
            .and_then(|n| n.strip_suffix("}}"))
        {
            flush(&mut paragraph, &mut blocks);
            if let Some(example) = example(name.trim()) {
                blocks.push(Block::Example(example));
            }
        } else if matches!(blocks.last(), Some(Block::Bullet(_)))
            && paragraph.is_empty()
            && line.starts_with("  ")
        {
            // A continued bullet line.
            if let Some(Block::Bullet(text)) = blocks.last_mut() {
                text.push(' ');
                text.push_str(t);
            }
        } else {
            paragraph.push(t);
        }
    }
    if let Some(lines) = code {
        blocks.push(Block::Code(lines.join("\n")));
    }
    flush(&mut paragraph, &mut blocks);
    blocks
}

/// Inline text as spans: `` `code` `` and `[[ID]]` or `[[ID|text]]` links.
pub fn spans(text: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut rest = text;
    let mut plain_text = String::new();
    while !rest.is_empty() {
        if let Some(after) = rest.strip_prefix('`') {
            if let Some(end) = after.find('`') {
                if !plain_text.is_empty() {
                    spans.push(Span::Text(std::mem::take(&mut plain_text)));
                }
                spans.push(Span::Code(after[..end].to_string()));
                rest = &after[end + 1..];
                continue;
            }
        }
        if let Some(after) = rest.strip_prefix("[[") {
            if let Some(end) = after.find("]]") {
                if !plain_text.is_empty() {
                    spans.push(Span::Text(std::mem::take(&mut plain_text)));
                }
                let inner = &after[..end];
                let (id, label) = inner.split_once('|').unwrap_or((inner, inner));
                spans.push(Span::Link(id.trim().to_string(), label.trim().to_string()));
                rest = &after[end + 2..];
                continue;
            }
        }
        let c = rest.chars().next().unwrap();
        plain_text.push(c);
        rest = &rest[c.len_utf8()..];
    }
    if !plain_text.is_empty() {
        spans.push(Span::Text(plain_text));
    }
    spans
}

/// Inline text without markup.
pub fn plain(text: &str) -> String {
    spans(text)
        .into_iter()
        .map(|s| match s {
            Span::Text(t) | Span::Code(t) => t,
            Span::Link(_, label) => label,
        })
        .collect()
}

/// Checks the content, the extensions' pages included: every page parses, every id has an
/// English page, links and examples resolve, categories exist and keys are unique per
/// language. Returns the problems.
pub fn validate() -> Vec<String> {
    let mut problems = Vec::new();
    let ids = ids();
    let categories: Vec<String> = categories().into_iter().map(|(id, _)| id).collect();
    for (name, text) in all() {
        let Some((language, rest)) = name.split_once('/') else {
            continue;
        };
        let Some(id) = rest.strip_suffix(".md") else {
            continue;
        };
        if !LANGUAGES.contains(&language) {
            problems.push(format!("{name}: unknown language"));
            continue;
        }
        if file(&format!("en/{id}.md")).is_none() {
            problems.push(format!("{name}: no English page"));
        }
        let language = LANGUAGES.iter().copied().find(|l| *l == language).unwrap();
        let id = ids.iter().copied().find(|i| *i == id).unwrap_or("?");
        let page = match parse(id, language, text) {
            Ok(page) => page,
            Err(error) => {
                problems.push(error);
                continue;
            }
        };
        if !categories.contains(&page.category) {
            problems.push(format!("{name}: unknown category {}", page.category));
        }
        if page.summary.is_empty() {
            problems.push(format!("{name}: no summary paragraph"));
        }
        for line in page.body.lines() {
            if let Some(example_name) = line
                .trim()
                .strip_prefix("{{example ")
                .and_then(|n| n.strip_suffix("}}"))
            {
                if example(example_name.trim()).is_none() {
                    problems.push(format!("{name}: no example {example_name}"));
                }
            }
            for span in spans(line) {
                if let Span::Link(target, _) = span {
                    if !ids.contains(&target.as_str()) {
                        problems.push(format!("{name}: link to missing page {target}"));
                    }
                }
            }
        }
    }
    for language in LANGUAGES {
        let mut seen: Vec<(String, &str)> = Vec::new();
        for id in &ids {
            if let Some(page) = page(id, language) {
                for key in page.keys {
                    if let Some((_, other)) = seen.iter().find(|(k, _)| *k == key) {
                        problems.push(format!("{language}: key {key} on {other} and {id}"));
                    } else {
                        seen.push((key, id));
                    }
                }
            }
        }
    }
    for name in example_names() {
        let source = example(name).unwrap().source;
        let opens =
            source.matches("(* @insert *)").count() + source.matches("(* @declare *)").count();
        if opens != source.matches("(* @end *)").count() {
            problems.push(format!("examples/{name}.st: unbalanced markers"));
        }
        let example = example(name).unwrap();
        if field_ranges(&example.code, 0, &example.fields).is_none() {
            problems.push(format!("examples/{name}.st: a field is not in the inserted code"));
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The extension test changes the global help files; the other tests wait for it.
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn extensions_add_pages_but_cannot_replace_built_in_ones() {
        let _guard = lock();
        let text = "---\ntitle: KNX gateway\ncategory: extensions\nkeys: KNX_GATEWAY\n---\nThe gateway links [[TIMERS]] to the bus.\n\n{{example EXT_DEMO}}\n";
        let problems = set_external(vec![(
            "Demo extension".into(),
            vec![
                ("en/EXT_GATEWAY.md".into(), text.into()),
                (
                    "nb/EXT_GATEWAY.md".into(),
                    text.replace("KNX gateway", "KNX-gateway"),
                ),
                (
                    "examples/EXT_DEMO.st".into(),
                    "PROGRAM Main\nEND_PROGRAM\n".into(),
                ),
                ("en/TIMERS.md".into(), "---\ntitle: hijack\n---\nx\n".into()),
                ("en/sub/X.md".into(), String::new()),
                ("readme.txt".into(), String::new()),
            ],
        )]);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert_eq!(find("knx_gateway", "nb").unwrap().title, "KNX-gateway");
        assert_eq!(find("KNX_GATEWAY", "de").unwrap().language, "en");
        assert_eq!(origin("EXT_GATEWAY"), Some("Demo extension"));
        assert_eq!(origin("TIMERS"), None);
        assert_eq!(
            page("TIMERS", "en").unwrap().title,
            "TON, TOF and TP (timers)"
        );
        assert!(example("EXT_DEMO").is_some());
        assert!(ids().contains(&"EXT_GATEWAY"));
        assert!(validate().is_empty(), "{:?}", validate());
        set_external(Vec::new());
        assert!(find("KNX_GATEWAY", "en").is_none());
    }

    #[test]
    fn the_content_is_valid() {
        let _guard = lock();
        let problems = validate();
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn every_page_is_translated_to_every_language() {
        let _guard = lock();
        let missing: Vec<String> = ids()
            .into_iter()
            .flat_map(|id| {
                LANGUAGES
                    .into_iter()
                    .filter(move |l| !translated(id, l))
                    .map(move |l| format!("{l}/{id}"))
            })
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn fields_are_whole_tokens_in_order() {
        let _guard = lock();
        let ton = example("TON").unwrap();
        assert_eq!(ton.fields, ["T#5S"]);
        assert!(!strip_markers(ton.source).contains("@fields"));
        let ranges = field_ranges(&ton.code, 0, &ton.fields).unwrap();
        assert_eq!(&ton.code[ranges[0].clone()], "T#5S");
        let text = "X := 10; Y := 1; Z := 1;";
        let fields = vec!["1".to_string(), "1".to_string()];
        let ranges = field_ranges(text, 0, &fields).unwrap();
        assert_eq!(ranges, [14..15, 22..23]);
        assert!(field_ranges(text, 0, &["2".to_string()]).is_none());
        assert!(example("CASE").unwrap().fields.is_empty());
    }

    #[test]
    fn keywords_find_their_page_in_every_language() {
        let _guard = lock();
        for language in LANGUAGES {
            let page = find("function_block", language).unwrap();
            assert_eq!(page.id, "FUNCTION_BLOCK");
            assert_eq!(page.language, language);
            assert_eq!(find("END_FUNCTION", language).unwrap().id, "FUNCTION");
            assert_eq!(find("TON", language).unwrap().id, "TIMERS");
            // Object-oriented ST (Studio 0.999.182).
            assert_eq!(find("implements", language).unwrap().id, "INTERFACE");
            assert_eq!(find("SUPER", language).unwrap().id, "METHOD");
            assert_eq!(find("END_GET", language).unwrap().id, "PROPERTY");
            assert_eq!(find("END_CLASS", language).unwrap().id, "CLASS");
            assert!(find("FUNC", language).is_none());
            assert!(!page.summary.is_empty());
        }
    }

    #[test]
    fn pattern_keys_open_the_conversion_page_but_exact_keys_win() {
        let _guard = lock();
        assert!(glob("*_TO_*", "INT_TO_REAL"));
        assert!(glob("*_TO_*", "DINT_TO_STRING"));
        assert!(!glob("*_TO_*", "_TO_"));
        assert!(!glob("*_TO_*", "TO"));
        assert!(!glob("*_TO_*", "INT_TO_"));
        for language in LANGUAGES {
            assert_eq!(find("real_to_int", language).unwrap().id, "CONVERSION");
            assert_eq!(find("TO", language).unwrap().id, "LOOPS");
            assert_eq!(find("LIMIT", language).unwrap().id, "SELECTION");
            assert_eq!(find("MOD", language).unwrap().id, "OPERATORS");
            assert_eq!(find("CONCAT", language).unwrap().id, "STRINGS");
            // The standard functions Procerion adds (runtime v0.32.1).
            assert_eq!(find("trunc_dint", language).unwrap().id, "CONVERSION");
            assert_eq!(find("TO_BIG_ENDIAN", language).unwrap().id, "BYTE_ORDER");
            assert_eq!(find("ASSERT", language).unwrap().id, "BYTE_ORDER");
            assert_eq!(find("SPLIT_DT", language).unwrap().id, "DATE_TIME");
            assert_eq!(find("STRING_TO_ARRAY_OF_BYTE", language).unwrap().id, "STRING_BYTES");
            assert_eq!(find("array_of_byte_to_wstring", language).unwrap().id, "STRING_BYTES");
        }
    }

    #[test]
    fn an_unknown_language_falls_back_to_english() {
        let _guard = lock();
        assert_eq!(page("IF", "sv").unwrap().language, "en");
    }

    #[test]
    fn statement_examples_split_declarations_and_code() {
        let _guard = lock();
        let example = example("TON").unwrap();
        let declarations = example.declarations.unwrap();
        assert!(declarations.contains(": TON;"), "{declarations}");
        assert!(example.code.contains("PT := T#"), "{}", example.code);
        assert!(!example.code.contains("PROGRAM"));
        let whole = self::example("FUNCTION_BLOCK").unwrap();
        assert!(whole.declarations.is_none());
        assert!(whole.code.starts_with("FUNCTION_BLOCK"));
        assert!(!strip_markers(example.source).contains("@insert"));
    }

    #[test]
    fn markup_is_split_into_blocks_and_spans() {
        let _guard = lock();
        let blocks = blocks("# Title\n\nOne `x` and [[TON|the timer]].\nNext line.\n\n- a\n  b\n\n```\nX := 1;\n```\n{{example TON}}\n");
        assert_eq!(
            blocks[0],
            Block::Heading {
                level: 1,
                text: "Title".into()
            }
        );
        assert_eq!(
            blocks[1],
            Block::Paragraph("One `x` and [[TON|the timer]]. Next line.".into())
        );
        assert_eq!(blocks[2], Block::Bullet("a b".into()));
        assert_eq!(blocks[3], Block::Code("X := 1;".into()));
        assert!(matches!(&blocks[4], Block::Example(e) if e.name == "TON"));
        assert_eq!(
            spans("One `x` and [[TON|the timer]]."),
            vec![
                Span::Text("One ".into()),
                Span::Code("x".into()),
                Span::Text(" and ".into()),
                Span::Link("TON".into(), "the timer".into()),
                Span::Text(".".into()),
            ]
        );
        assert_eq!(plain("[[IF]] and `y`"), "IF and y");
    }

    #[test]
    fn search_ranks_title_and_key_matches_first() {
        let _guard = lock();
        let hits = search("timer", "en");
        assert!(!hits.is_empty());
        assert_eq!(hits[0].id, "TIMERS");
        assert_eq!(search("", "nb").len(), ids().len());
        assert!(search("zzzz-nothing", "en").is_empty());
    }
}
