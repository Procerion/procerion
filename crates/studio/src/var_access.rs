//! VAR_ACCESS (IEC 61131-3 table 63) as entries of the Symbol Configuration (Studio 0.999.243).
//!
//! ```text
//! VAR_ACCESS
//!     TankLevel : Res0.MainInstance.Level : REAL READ_ONLY;
//!     Setpoint  : MainInstance.Setpoint   : REAL READ_WRITE;
//! END_VAR
//! ```
//!
//! An access path names a variable of a program instance (or a global variable) that others may
//! reach, read only unless READ_WRITE is written. STruC++ has no use for the blocks (the rewrite
//! blanks them); Studio takes them from the build source into the symbol configuration of the
//! PLC, so the HMI gateway on the PLC reaches what the program declares reachable. A
//! configuration and resource in front of the instance are left out, and a program type with one
//! instance stands for that instance, as for VAR_CONFIG.
use crate::symbol_config::{Access, Settings};
use crate::task::Call;

/// One access path as written in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPath {
    pub name: String,
    /// The path as written.
    pub written: String,
    /// The path of the symbol it reaches (configuration and resource left out).
    pub path: String,
    pub datatype: String,
    pub access: Access,
    /// 1-based line of the entry in the source.
    pub line: usize,
}

/// The entries of every VAR_ACCESS block in `source`, with `calls` (the task's program calls)
/// to turn a program type into its instance. Entries that cannot be read are left out with a
/// problem: (line, text).
pub fn parse(source: &str, calls: &[Call]) -> (Vec<AccessPath>, Vec<(usize, String)>) {
    let words = words(source);
    // Studio's own CONFIGURATION (task::Settings::configuration) and any in the source.
    let mut outer: Vec<String> = vec!["CONFIG0".into(), "RES0".into()];
    for pair in words.windows(2) {
        if pair[0].upper() == "CONFIGURATION" || pair[0].upper() == "RESOURCE" {
            outer.push(pair[1].text.to_ascii_uppercase());
        }
    }
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut k = 0;
    while k < words.len() {
        if words[k].upper() != "VAR_ACCESS" {
            k += 1;
            continue;
        }
        let Some(close) = (k + 1..words.len()).find(|&m| words[m].upper() == "END_VAR") else {
            problems.push((words[k].line, "VAR_ACCESS without END_VAR".into()));
            break;
        };
        let body = &words[k + 1..close];
        for entry in body.split(|w| w.text == ";") {
            if entry.is_empty() {
                continue;
            }
            match access_path(entry, &outer, calls) {
                Ok(path) => found.push(path),
                Err(text) => problems.push((entry[0].line, text)),
            }
        }
        k = close + 1;
    }
    (found, problems)
}

fn access_path(entry: &[Word], outer: &[String], calls: &[Call]) -> Result<AccessPath, String> {
    let line = entry[0].line;
    let parts: Vec<&[Word]> = entry.split(|w| w.text == ":").collect();
    let joined = |words: &[Word]| words.iter().map(|w| w.text.as_str()).collect::<String>();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err(format!(
            "An access path is «Name : path : TYPE READ_ONLY|READ_WRITE»: {}",
            entry
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    let name = joined(parts[0]);
    if parts[0].len() != 1 || !identifier(&name) {
        return Err(format!("«{name}» is not a name"));
    }
    let written = joined(parts[1]);
    let mut kind = parts[2];
    let mut access = Access::Read;
    if let Some(last) = kind.last() {
        match last.upper().as_str() {
            "READ_WRITE" => {
                access = Access::ReadWrite;
                kind = &kind[..kind.len() - 1];
            }
            "READ_ONLY" => kind = &kind[..kind.len() - 1],
            _ => {}
        }
    }
    let datatype = spaced(kind);
    if datatype.is_empty() {
        return Err(format!("The access path {name} has no type"));
    }
    let path = symbol_path(&written, outer, calls)?;
    Ok(AccessPath {
        name,
        written,
        path,
        datatype,
        access,
        line,
    })
}

/// The symbol path of an access path: configuration and resource names in front are left out,
/// and a program type with exactly one instance in `calls` becomes that instance.
pub fn symbol_path(written: &str, outer: &[String], calls: &[Call]) -> Result<String, String> {
    let mut segments: Vec<&str> = written.split('.').map(str::trim).collect();
    if segments.iter().any(|s| s.is_empty()) {
        return Err(format!("«{written}» is not a path"));
    }
    let instance = |s: &str| calls.iter().any(|c| c.instance.eq_ignore_ascii_case(s));
    while segments.len() > 1
        && !instance(segments[0])
        && outer.iter().any(|o| o.eq_ignore_ascii_case(segments[0]))
    {
        segments.remove(0);
    }
    let mut path: Vec<String> = segments.iter().map(|s| (*s).to_owned()).collect();
    if path.len() > 1 && !instance(&path[0]) {
        let of_type: Vec<&Call> = calls
            .iter()
            .filter(|c| c.program.eq_ignore_ascii_case(&path[0]))
            .collect();
        match of_type.len() {
            0 => {}
            1 => path[0] = of_type[0].instance.clone(),
            _ => {
                return Err(format!(
                    "{} has several instances; name the instance in «{written}»",
                    path[0]
                ))
            }
        }
    }
    Ok(path.join("."))
}

/// `settings` with the access paths added: a path not yet covered is listed, and one the
/// configuration gives only reading gets writing when the source says READ_WRITE.
pub fn merged(settings: &Settings, paths: &[AccessPath]) -> Settings {
    let mut merged = settings.clone();
    for path in paths {
        let have = merged.access(&path.path);
        if have.is_none() || (have == Some(Access::Read) && path.access == Access::ReadWrite) {
            merged.set(&path.path, Some(path.access));
        }
    }
    merged
}

/// Words with a space between two words (and after `]`): `ARRAY[0..3] OF INT`.
fn spaced(words: &[Word]) -> String {
    let wordy = |t: &str| {
        t.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let mut out = String::new();
    for (n, word) in words.iter().enumerate() {
        if n > 0 && wordy(&word.text) && (wordy(&words[n - 1].text) || words[n - 1].text == "]") {
            out.push(' ');
        }
        out.push_str(&word.text);
    }
    out
}

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Clone, Debug)]
struct Word {
    text: String,
    line: usize,
}

impl Word {
    fn upper(&self) -> String {
        self.text.to_ascii_uppercase()
    }
}

/// Words, numbers and single punctuation marks of the code, without comments, pragmas and
/// strings. `..` stays one mark so array bounds are not split at a `.`.
fn words(source: &str) -> Vec<Word> {
    let chars: Vec<char> = source.chars().collect();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    let skip_to = |i: &mut usize, line: &mut usize, end: &str| {
        let end: Vec<char> = end.chars().collect();
        while *i < chars.len() && chars[*i..].iter().take(end.len()).ne(end.iter()) {
            if chars[*i] == '\n' {
                *line += 1;
            }
            *i += 1;
        }
        *i = (*i + end.len()).min(chars.len());
    };
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '(' && next == Some('*') {
            i += 2;
            skip_to(&mut i, &mut line, "*)");
        } else if c == '/' && next == Some('*') {
            i += 2;
            skip_to(&mut i, &mut line, "*/");
        } else if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '{' {
            i += 1;
            skip_to(&mut i, &mut line, "}");
        } else if c == '\'' || c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != c {
                if chars[i] == '$' {
                    i += 1;
                } else if chars[i] == '\n' {
                    line += 1;
                }
                i += 1;
            }
            i += 1;
            out.push(Word {
                text: "''".into(),
                line,
            });
        } else if c.is_ascii_alphanumeric() || c == '_' || c == '#' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '#')
            {
                i += 1;
            }
            out.push(Word {
                text: chars[start..i].iter().collect(),
                line,
            });
        } else if c == '.' && next == Some('.') {
            out.push(Word {
                text: "..".into(),
                line,
            });
            i += 2;
        } else if c == '%' {
            let start = i;
            i += 1;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '*')
            {
                i += 1;
            }
            out.push(Word {
                text: chars[start..i].iter().collect(),
                line,
            });
        } else {
            out.push(Word {
                text: c.to_string(),
                line,
            });
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn calls() -> Vec<Call> {
        vec![
            Call {
                program: "Main".into(),
                instance: "MainInstance".into(),
            },
            Call {
                program: "Pumps".into(),
                instance: "PumpsA".into(),
            },
            Call {
                program: "Pumps".into(),
                instance: "PumpsB".into(),
            },
        ]
    }

    #[test]
    fn access_paths_are_read_with_their_access_and_reach_the_symbols() {
        let source = "\
PROGRAM Main
VAR Level : REAL; Setpoint : REAL; END_VAR
END_PROGRAM
(* VAR_ACCESS Commented : MainInstance.X : INT; END_VAR *)
VAR_ACCESS
    TankLevel : Res0.MainInstance.Level : REAL READ_ONLY;
    Setpoint : Config0.Res0.MainInstance.Setpoint : REAL READ_WRITE; // comment
    Plain : Main.Level : REAL;
    Pump : PumpsB.Motor.Speed : ARRAY [0..3] OF INT READ_WRITE;
    Alarm : AlarmActive : BOOL;
END_VAR
CONFIGURATION Config0 RESOURCE Res0 ON PLC END_RESOURCE END_CONFIGURATION
";
        let (paths, problems) = parse(source, &calls());
        assert!(problems.is_empty(), "{problems:?}");
        let short: Vec<(&str, &str, &str, Access, usize)> = paths
            .iter()
            .map(|p| {
                (
                    p.name.as_str(),
                    p.path.as_str(),
                    p.datatype.as_str(),
                    p.access,
                    p.line,
                )
            })
            .collect();
        assert_eq!(
            short,
            vec![
                ("TankLevel", "MainInstance.Level", "REAL", Access::Read, 6),
                (
                    "Setpoint",
                    "MainInstance.Setpoint",
                    "REAL",
                    Access::ReadWrite,
                    7
                ),
                ("Plain", "MainInstance.Level", "REAL", Access::Read, 8),
                (
                    "Pump",
                    "PumpsB.Motor.Speed",
                    "ARRAY[0..3] OF INT",
                    Access::ReadWrite,
                    9
                ),
                ("Alarm", "AlarmActive", "BOOL", Access::Read, 10),
            ]
        );
        assert_eq!(paths[0].written, "Res0.MainInstance.Level");
    }

    #[test]
    fn entries_that_cannot_be_read_are_problems_with_their_line() {
        let source = "VAR_ACCESS\n  A : Pumps.Motor : INT;\n  B MainInstance.X : INT;\n  C : MainInstance.Y : BOOL READ_WRITE;\nEND_VAR\n";
        let (paths, problems) = parse(source, &calls());
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].name, "C");
        assert_eq!(problems.len(), 2);
        assert_eq!(problems[0].0, 2);
        assert!(
            problems[0].1.contains("several instances"),
            "{}",
            problems[0].1
        );
        assert_eq!(problems[1].0, 3);
    }

    #[test]
    fn merging_adds_paths_and_raises_reading_to_writing_but_never_lowers() {
        let mut settings = Settings::default();
        settings.set("MainInstance", Some(Access::Read));
        settings.set("MainInstance.Command", Some(Access::ReadWrite));
        let (paths, _) = parse(
            "VAR_ACCESS a : MainInstance.Level : REAL; b : MainInstance.Setpoint : REAL READ_WRITE;\
             c : MainInstance.Command : BOOL READ_ONLY; d : Other : INT; END_VAR",
            &calls(),
        );
        let merged = merged(&settings, &paths);
        assert_eq!(merged.access("MainInstance.Level"), Some(Access::Read));
        assert_eq!(
            merged.access("MainInstance.Setpoint"),
            Some(Access::ReadWrite)
        );
        assert_eq!(
            merged.access("MainInstance.Command"),
            Some(Access::ReadWrite)
        );
        assert_eq!(merged.access("Other"), Some(Access::Read));
        // Level was covered by MainInstance already, so it is not listed on its own.
        assert!(!merged
            .symbols
            .iter()
            .any(|e| e.path == "MainInstance.Level"));
    }
}
