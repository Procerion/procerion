//! The profiler (runtime v0.90.0): what each POU of a program built with `// procerion:profile`
//! costs. The rewrite before STruC++ puts a guard first in the body of every PROGRAM,
//! FUNCTION_BLOCK, FUNCTION and METHOD (scripts/st-rewrite.mjs), the guard counts in the
//! library (abi/procerion_std.hpp), and the names come in `profile.json` next to the debug map.
//!
//! The runtime offers the figures as read-only variables, so Watch, the scope and Studio's
//! profiler read them as any other: `PROCERION_PROFILE.<POU>.<FIELD>` (a method as
//! `<BLOCK>.<METHOD>`), and `PROCERION_PROFILE.RESET`, which sets the counts back to 0 when
//! TRUE is written to it.

use crate::program::Variable;

/// The first part of every profiler path.
pub const PREFIX: &str = "PROCERION_PROFILE.";
/// Writing TRUE sets the counts back to 0.
pub const RESET: &str = "PROCERION_PROFILE.RESET";
/// The debug array of the profiler's variables; their path tells them from the program's own.
pub const ARRAY: u8 = u8::MAX;
const RESET_ELEMENT: u16 = u16::MAX;
/// At most this many POUs (`MAX_SITES` in the header).
pub const MAX_SITES: usize = 1024;
/// The file with the names, written next to `debug-map.json` by compile-openplc.mjs.
pub const FILE: &str = "profile.json";

/// The library's counters (`procerion_profile_value`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counter {
    Calls = 0,
    Total = 1,
    Own = 2,
    Longest = 3,
    Last = 4,
    LastOwn = 5,
    LastCalls = 6,
}

/// What each POU shows, with its type: calls since the start (or the last reset), calls in the
/// latest run of a task that called it, that run's time with and without the calls it made, the
/// mean of both per call, and the longest call. Times in µs.
pub const FIELDS: [(&str, &str); 7] = [
    ("CALLS", "ULINT"),
    ("LAST_CALLS", "UDINT"),
    ("LAST_US", "LREAL"),
    ("LAST_SELF_US", "LREAL"),
    ("AVG_US", "LREAL"),
    ("AVG_SELF_US", "LREAL"),
    ("MAX_US", "LREAL"),
];

/// Whether `path` is one of the profiler's.
pub fn is_profile(path: &str) -> bool {
    path.len() >= PREFIX.len() && path[..PREFIX.len()].eq_ignore_ascii_case(PREFIX)
}

/// The names from `profile.json`, checked: identifiers with dots, at most [`MAX_SITES`].
pub fn parse_names(text: &str) -> Result<Vec<String>, String> {
    let names: Vec<String> = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
    if names.len() > MAX_SITES {
        return Err(format!("{FILE}: more than {MAX_SITES} POUs to measure"));
    }
    for name in &names {
        let fits = !name.is_empty()
            && name.len() <= 200
            && name.split('.').all(|part| {
                !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            });
        if !fits {
            return Err(format!("{FILE}: {name:?} is not the name of a POU"));
        }
    }
    Ok(names)
}

/// The names next to a debug map, if the program was built to be measured.
pub fn names_beside(debug_map: &std::path::Path) -> Result<Vec<String>, String> {
    match std::fs::read_to_string(debug_map.with_file_name(FILE)) {
        Ok(text) => parse_names(&text),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("{FILE}: {error}")),
    }
}

/// The variables for `names` (in the order of the library's sites), and RESET; none without names.
pub fn variables(names: &[String]) -> Vec<Variable> {
    if names.is_empty() {
        return Vec::new();
    }
    let mut list = Vec::with_capacity(names.len() * FIELDS.len() + 1);
    for (site, name) in names.iter().enumerate() {
        for (field, (suffix, kind)) in FIELDS.iter().enumerate() {
            list.push(Variable {
                path: format!("{PREFIX}{}.{suffix}", name.to_ascii_uppercase()),
                kind: (*kind).into(),
                array: ARRAY,
                element: (site * 8 + field) as u16,
            });
        }
    }
    list.push(Variable {
        path: RESET.into(),
        kind: "BOOL".into(),
        array: ARRAY,
        element: RESET_ELEMENT,
    });
    list
}

/// The value of one of [`variables`], little-endian as the type says, from the library's
/// counters (`value(site, counter)`).
pub fn read(variable: &Variable, value: impl Fn(usize, Counter) -> u64) -> Vec<u8> {
    if variable.element == RESET_ELEMENT {
        return vec![0];
    }
    let site = usize::from(variable.element / 8);
    let us = |ns: u64| ns as f64 / 1000.0;
    let per_call = |counter: Counter| {
        let calls = value(site, Counter::Calls);
        if calls == 0 {
            0.0
        } else {
            us(value(site, counter)) / calls as f64
        }
    };
    match variable.element % 8 {
        0 => value(site, Counter::Calls).to_le_bytes().to_vec(),
        1 => (value(site, Counter::LastCalls).min(u64::from(u32::MAX)) as u32)
            .to_le_bytes()
            .to_vec(),
        2 => us(value(site, Counter::Last)).to_le_bytes().to_vec(),
        3 => us(value(site, Counter::LastOwn)).to_le_bytes().to_vec(),
        4 => per_call(Counter::Total).to_le_bytes().to_vec(),
        5 => per_call(Counter::Own).to_le_bytes().to_vec(),
        6 => us(value(site, Counter::Longest)).to_le_bytes().to_vec(),
        _ => Vec::new(),
    }
}

/// Whether a write of `bytes` to `variable` asks for a reset; other profiler paths cannot be
/// written.
pub fn write(variable: &Variable, bytes: &[u8]) -> Result<bool, String> {
    if variable.element == RESET_ELEMENT {
        Ok(bytes.first().is_some_and(|b| *b != 0))
    } else {
        Err(format!(
            "{} is measured by the runtime and cannot be written",
            variable.path
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_pou_gets_its_figures_and_the_reset() {
        let names = parse_names(r#"["FB_A.Go","Main"]"#).unwrap();
        let list = variables(&names);
        assert_eq!(list.len(), 2 * FIELDS.len() + 1);
        assert_eq!(list[0].path, "PROCERION_PROFILE.FB_A.GO.CALLS");
        assert_eq!(
            list[FIELDS.len() + 2].path,
            "PROCERION_PROFILE.MAIN.LAST_US"
        );
        assert_eq!(list.last().unwrap().path, RESET);
        assert!(variables(&[]).is_empty());
        assert!(is_profile("procerion_profile.main.max_us") && !is_profile("MAIN.X"));

        let counters = |site: usize, counter: Counter| match (site, counter) {
            (1, Counter::Calls) => 4,
            (1, Counter::Total) => 10_000,
            (1, Counter::Own) => 6_000,
            (1, Counter::Last) => 2_500,
            (1, Counter::LastCalls) => 1,
            (1, Counter::Longest) => 3_000,
            _ => 0,
        };
        let main = |field: &str| {
            list.iter()
                .find(|v| v.path == format!("PROCERION_PROFILE.MAIN.{field}"))
                .unwrap()
        };
        let real = |bytes: Vec<u8>| f64::from_le_bytes(bytes.try_into().unwrap());
        assert_eq!(read(main("CALLS"), counters), 4u64.to_le_bytes());
        assert_eq!(read(main("LAST_CALLS"), counters), 1u32.to_le_bytes());
        assert_eq!(real(read(main("LAST_US"), counters)), 2.5);
        assert_eq!(real(read(main("AVG_US"), counters)), 2.5);
        assert_eq!(real(read(main("AVG_SELF_US"), counters)), 1.5);
        assert_eq!(real(read(main("MAX_US"), counters)), 3.0);
        // Nothing called yet: no division by zero.
        assert_eq!(real(read(&list[4], counters)), 0.0);

        assert_eq!(write(list.last().unwrap(), &[1]), Ok(true));
        assert_eq!(write(list.last().unwrap(), &[0]), Ok(false));
        assert!(write(main("CALLS"), &[0; 8]).is_err());
    }

    #[test]
    fn names_that_are_not_pou_names_are_refused() {
        assert!(parse_names(r#"["A;B"]"#).is_err());
        assert!(parse_names(r#"["A..B"]"#).is_err());
        assert!(parse_names(r#"[""]"#).is_err());
        assert_eq!(parse_names("[]").unwrap(), Vec::<String>::new());
    }
}
