//! Variable names as the program spells them (0.999.390). The build's paths are in capitals
//! (`MAININSTANCE.LAMP`), which is how the runtime knows them and how they are stored; on the
//! screen they read as they were written (`MainInstance.Lamp`).
use crate::build::Artifact;
use st_language::{Dialect, Kind};
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
struct Words {
    /// The build the words are from: its program and the length of its source.
    of: (String, usize),
    words: HashMap<String, String>,
}

thread_local! {
    static WORDS: RefCell<Words> = RefCell::default();
}

/// Takes the spelling from the build that is shown. Reads the source only when it is another one.
pub fn follow(artifact: Option<&Artifact>) {
    let of = artifact
        .map(|a| (a.md5.clone(), a.source.len()))
        .unwrap_or_default();
    WORDS.with_borrow_mut(|known| {
        if known.of == of {
            return;
        }
        let words = artifact.map(|a| {
            let instances = std::iter::once(a.task.instance.clone())
                .chain(a.task.entries().into_iter().map(|call| call.instance));
            let mut words = words(&a.source);
            words.extend(instances.map(|name| (name.to_ascii_uppercase(), name)));
            words
        });
        *known = Words {
            of,
            words: words.unwrap_or_default(),
        };
    });
}

/// Every name in the source by its capitals: as it is declared, otherwise as it stands first.
fn words(source: &str) -> HashMap<String, String> {
    let tokens: Vec<_> = st_language::lex(source, Dialect::Portable)
        .into_iter()
        .filter(|token| !matches!(token.kind, Kind::Whitespace | Kind::Comment))
        .collect();
    let mut first = HashMap::new();
    let mut declared = HashMap::new();
    for (index, token) in tokens.iter().enumerate() {
        if token.kind != Kind::Identifier {
            continue;
        }
        let name = &source[token.bytes.clone()];
        let after = tokens
            .get(index + 1)
            .map(|next| &source[next.bytes.start..]);
        let declares = after.is_some_and(|rest| {
            (rest.starts_with(':') && !rest.starts_with(":=")) || rest.starts_with(',')
        });
        let list = if declares { &mut declared } else { &mut first };
        list.entry(name.to_ascii_uppercase())
            .or_insert_with(|| name.to_owned());
    }
    first.extend(declared);
    first
}

/// `text`, a path or an expression with paths, with its names in capitals as the program spells
/// them. A name the program does not have stays.
pub fn shown(text: &str) -> String {
    WORDS.with_borrow(|known| {
        if known.words.is_empty() {
            text.to_owned()
        } else {
            spelled(text, &known.words)
        }
    })
}

fn spelled(text: &str, words: &HashMap<String, String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_alphabetic() || c == '_') {
        let length = rest[start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(rest.len() - start);
        let word = &rest[start..start + length];
        out.push_str(&rest[..start]);
        out.push_str(words.get(word).map_or(word, String::as_str));
        rest = &rest[start + length..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_read_as_the_program_spells_them() {
        let words = words("PROGRAM Main\nVAR\n Lamp, Spare : BOOL; (* LAMP *)\n Motor1 : FB_Motor;\n Names : ARRAY[0..3] OF INT;\nEND_VAR\nlamp := motor1.Running;\nEND_PROGRAM");
        let shown = |text: &str| spelled(text, &words);
        assert_eq!(
            shown("MAIN.LAMP"),
            "Main.Lamp",
            "the declaration wins over the use"
        );
        assert_eq!(shown("MAIN.MOTOR1.RUNNING"), "Main.Motor1.Running");
        assert_eq!(shown("MAIN.NAMES[2]"), "Main.Names[2]");
        assert_eq!(
            shown("rms(MAIN.SPARE, 0.5) + PT"),
            "rms(Main.Spare, 0.5) + PT",
            "what the program does not have stays"
        );
        assert_eq!(shown("2 · (MAIN.LAMP − 1)"), "2 · (Main.Lamp − 1)");
        assert_eq!(shown("Main.Lamp"), "Main.Lamp");
        assert_eq!(shown(""), "");
    }
}
