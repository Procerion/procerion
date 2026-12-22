//! The debugger (v1.49): breakpoints, stepping and the call stack in a program built with the
//! line `// procerion:debug` in its source. The rewrite before the compiler puts a probe before
//! the first statement of each line and a frame first in each PROGRAM, FUNCTION_BLOCK, FUNCTION
//! and METHOD; the task that reaches a breakpoint waits there until it is resumed. Lines are
//! those of the source the build compiled (1 is the first).
use serde::{Deserialize, Serialize};

/// Sets the breakpoints: the lines asked for. The answer gives the lines that took them: the
/// first line with a statement at or after each (a line with only `END_IF` has none).
pub const SET_METHOD: &str = "runtime.debug.set";
/// Where the program stands.
pub const STATE_METHOD: &str = "runtime.debug.state";
/// Lets a waiting task go on, or takes one step.
pub const RESUME_METHOD: &str = "runtime.debug.resume";
/// At most this many breakpoints.
pub const MAX_BREAKPOINTS: usize = 256;
/// The deepest call stack reported.
pub const MAX_FRAMES: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Breakpoints {
    pub lines: Vec<u32>,
    /// Conditions and hit counts of some of them (v1.50, `capabilities.debug_conditions`); a
    /// breakpoint without one stops every time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Rule>,
}

/// When a breakpoint stops (v1.50): when its condition holds (empty = always), and then only
/// every `hits`-th time (0 and 1 = every time).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    /// One of `Breakpoints.lines`.
    pub line: u32,
    /// An expression over the program's variables, see [`crate::debug_expr`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub when: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub hits: u32,
}

/// The largest hit count.
pub const MAX_HITS: u32 = 1_000_000;

/// How a waiting task goes on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Resume {
    /// To the next breakpoint.
    #[default]
    Continue,
    /// To the next line, into a call.
    Into,
    /// To the next line of the same POU or the one that called it.
    Over,
    /// To the next line of the POU that called this one.
    Out,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResumeRequest {
    #[serde(default)]
    pub mode: Resume,
}

/// One call: the POU (`Block.Method` for a method) and the line it stands on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub pou: String,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DebugState {
    /// The running program's build id.
    pub program: String,
    /// False when the program was built without the debugger.
    pub available: bool,
    /// A task waits at a breakpoint or after a step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub task: String,
    /// The line it waits at.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub line: u32,
    /// The calls, outermost first; the last is where it waits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stack: Vec<Frame>,
    /// How many times a task has waited since the program started: a new pause has a new number.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub pauses: u32,
    /// The breakpoints set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub breakpoints: Vec<u32>,
}

fn is_zero(value: &u32) -> bool {
    *value == 0
}

/// Checks a request for breakpoints.
pub fn validate_breakpoints(breakpoints: &Breakpoints) -> Result<(), String> {
    if breakpoints.lines.len() > MAX_BREAKPOINTS {
        return Err(format!("at most {MAX_BREAKPOINTS} breakpoints"));
    }
    if breakpoints.lines.contains(&0) {
        return Err("lines count from 1".into());
    }
    for rule in &breakpoints.conditions {
        if !breakpoints.lines.contains(&rule.line) {
            return Err(format!(
                "line {}: a condition for a breakpoint that is not set",
                rule.line
            ));
        }
        if rule.hits > MAX_HITS {
            return Err(format!("line {}: at most {MAX_HITS} hits", rule.line));
        }
        if !rule.when.trim().is_empty() {
            crate::debug_expr::parse(&rule.when).map_err(|e| format!("line {}: {e}", rule.line))?;
        }
    }
    Ok(())
}

/// The line a breakpoint at `line` takes: the first of `lines` (sorted) at or after it. In a
/// body (`bodies`: its first and last line) it must be in that body, so a breakpoint after the
/// last statement takes none; before a body (on its header or declarations) it is the first
/// statement that follows.
pub fn effective(line: u32, lines: &[u32], bodies: &[(u32, u32)]) -> Option<u32> {
    let found = *lines.get(lines.partition_point(|l| *l < line))?;
    match bodies
        .iter()
        .find(|(start, end)| *start <= line && line <= *end)
    {
        Some((_, end)) if found > *end => None,
        _ => Some(found),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_breakpoint_goes_to_the_next_line_with_a_statement_in_the_same_pou() {
        let lines = [4, 5, 9, 20, 21];
        let bodies = [(3, 12), (18, 22)];
        assert_eq!(effective(5, &lines, &bodies), Some(5));
        assert_eq!(effective(6, &lines, &bodies), Some(9));
        // Line 12 (END_FUNCTION_BLOCK) is after the last statement of the first POU.
        assert_eq!(effective(12, &lines, &bodies), None);
        // The header and declarations of the second: its first statement.
        assert_eq!(effective(14, &lines, &bodies), Some(20));
        assert_eq!(effective(18, &lines, &bodies), Some(20));
        assert_eq!(effective(30, &lines, &bodies), None);
        assert_eq!(effective(1, &lines, &bodies), Some(4));
    }

    #[test]
    fn conditions_belong_to_breakpoints_and_parse() {
        let rule = |line, when: &str, hits| Rule {
            line,
            when: when.into(),
            hits,
        };
        let ok = Breakpoints {
            lines: vec![4, 9],
            conditions: vec![rule(4, "Count > 3", 0), rule(9, "", 5)],
        };
        assert!(validate_breakpoints(&ok).is_ok());
        let json = serde_json::to_value(&ok).unwrap();
        assert_eq!(
            json["conditions"][1],
            serde_json::json!({"line": 9, "hits": 5})
        );
        let orphan = Breakpoints {
            lines: vec![4],
            conditions: vec![rule(5, "X", 0)],
        };
        assert!(validate_breakpoints(&orphan).is_err());
        let wrong = Breakpoints {
            lines: vec![4],
            conditions: vec![rule(4, "X >", 0)],
        };
        assert!(validate_breakpoints(&wrong).unwrap_err().contains("line 4"));
        // Without conditions it is the v1.49 message.
        assert_eq!(
            serde_json::to_value(Breakpoints {
                lines: vec![1],
                ..Default::default()
            })
            .unwrap(),
            serde_json::json!({"lines": [1]})
        );
    }

    #[test]
    fn the_messages_read_as_the_schema_says() {
        let state: DebugState = serde_json::from_value(serde_json::json!({
            "program": "abc", "available": true, "paused": true, "task": "MainTask",
            "line": 12, "stack": [{"pou": "Main", "line": 30}, {"pou": "FB_PI", "line": 12}],
            "pauses": 3, "breakpoints": [12]
        }))
        .unwrap();
        assert_eq!(state.stack[1].pou, "FB_PI");
        let resume: ResumeRequest =
            serde_json::from_value(serde_json::json!({"mode": "over"})).unwrap();
        assert_eq!(resume.mode, Resume::Over);
        assert_eq!(
            serde_json::to_value(ResumeRequest::default()).unwrap(),
            serde_json::json!({"mode": "continue"})
        );
        assert!(validate_breakpoints(&Breakpoints {
            lines: vec![0],
            ..Default::default()
        })
        .is_err());
        assert!(validate_breakpoints(&Breakpoints {
            lines: vec![1; MAX_BREAKPOINTS + 1],
            ..Default::default()
        })
        .is_err());
    }
}
