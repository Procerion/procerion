//! Which variables a program assigns in its statements, so the Visu Designer can warn that a
//! value an operator writes to one of them is overwritten in the next cycle.
use st_language::{lex, Dialect, Kind};
use std::collections::BTreeSet;

/// The paths assigned with `:=` in the statements of `source`, in upper case: `X := …` gives
/// `X`, `Motor.Speed := …` gives `MOTOR.SPEED`, and a call `Demo(Setpoint := …)` gives
/// `DEMO.SETPOINT`. Declarations (VAR … END_VAR) and comments are skipped.
pub fn assigned_paths(source: &str) -> BTreeSet<String> {
    let tokens: Vec<(Kind, &str, usize, usize)> = lex(source, Dialect::Portable)
        .into_iter()
        .filter(|t| !matches!(t.kind, Kind::Whitespace | Kind::Comment))
        .map(|t| (t.kind, &source[t.bytes.clone()], t.bytes.start, t.bytes.end))
        .collect();
    let mut assigned = BTreeSet::new();
    // For each open parenthesis: the instance being called, if any.
    let mut calls: Vec<Option<String>> = Vec::new();
    let mut declarations = false;
    let mut index = 0;
    while index < tokens.len() {
        let (kind, text, _, _) = tokens[index];
        if kind == Kind::Keyword {
            let upper = text.to_ascii_uppercase();
            if upper == "END_VAR" {
                declarations = false;
            } else if upper == "VAR" || upper.starts_with("VAR_") {
                declarations = true;
            }
            index += 1;
            continue;
        }
        if declarations {
            index += 1;
            continue;
        }
        match text {
            "(" => {
                calls.push(None);
                index += 1;
                continue;
            }
            ")" => {
                calls.pop();
                index += 1;
                continue;
            }
            _ => {}
        }
        if kind != Kind::Identifier {
            index += 1;
            continue;
        }
        // A path: identifier ( . identifier )*
        let mut path = text.to_ascii_uppercase();
        let mut next = index + 1;
        while next + 1 < tokens.len() && tokens[next].1 == "." && tokens[next + 1].0 == Kind::Identifier {
            path.push('.');
            path.push_str(&tokens[next + 1].1.to_ascii_uppercase());
            next += 2;
        }
        let assigns = next + 1 < tokens.len()
            && tokens[next].1 == ":"
            && tokens[next + 1].1 == "="
            && tokens[next].3 == tokens[next + 1].2;
        if assigns {
            match calls.last() {
                None => {
                    assigned.insert(path);
                }
                Some(Some(instance)) => {
                    assigned.insert(format!("{instance}.{path}"));
                }
                Some(None) => {}
            }
            index = next + 2;
            continue;
        }
        if next < tokens.len() && tokens[next].1 == "(" {
            calls.push(Some(path));
            index = next + 1;
            continue;
        }
        index = next;
    }
    assigned
}

/// Whether a Visu binding (`INSTANCE.VARIABLE` or `INSTANCE.FB.INPUT`) is assigned by the
/// program: the path after the instance, or the whole path, is in `assigned`.
pub fn overwritten(binding: &str, assigned: &BTreeSet<String>) -> bool {
    let binding = binding.trim().to_ascii_uppercase();
    if binding.is_empty() {
        return false;
    }
    let tail = binding.split_once('.').map_or(binding.as_str(), |(_, rest)| rest);
    assigned.contains(tail) || assigned.contains(&binding)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_and_call_inputs_count_but_declarations_and_comments_do_not() {
        let source = "PROGRAM Main\nVAR\n    TEMP_REAL : REAL := 0.0; (* TEMP_REAL := 1 *)\n    Setpoint : REAL := 21.0;\n    Demo : FB_Heat;\nEND_VAR\n\
                      // Mode := 2;\n\
                      TEMP_REAL := TEMP_PFC / 10;\n\
                      IF Enable THEN Motor.Speed := 50; END_IF;\n\
                      Demo(Enable := Enable, Setpoint := Setpoint, Out => Lamp);\n\
                      Lamp := TRUE;\nEND_PROGRAM";
        let assigned = assigned_paths(source);
        let expected: BTreeSet<String> = ["TEMP_REAL", "MOTOR.SPEED", "DEMO.ENABLE", "DEMO.SETPOINT", "LAMP"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(assigned, expected);
        assert!(overwritten("MAIN_1.TEMP_REAL", &assigned));
        assert!(overwritten("Main_1.Demo.Setpoint", &assigned));
        assert!(!overwritten("MAIN_1.SETPOINT", &assigned), "only read by the program");
        assert!(!overwritten("", &assigned));
    }
}
