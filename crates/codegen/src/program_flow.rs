//! Jumps and returns in LD and FBD (IEC 61131-3 table 72) lowered to ST, which has no GOTO.
//!
//! With jumps forward only, each network a taken jump passes over goes inside
//! `IF NOT (jump) THEN … END_IF`. With a jump back, the networks become the branches of a
//! `CASE` on a program counter inside a `WHILE` loop: each branch runs its network and then
//! sets the counter to the network a taken jump goes to, or to the next one. A jump back that
//! is always taken never ends the scan, as in other PLCs; the runtime's watchdog stops it.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0

/// One enabled network's ST.
pub struct Segment {
    /// The network's place in the document.
    pub network: usize,
    /// Its ST, starting with its comment lines.
    pub code: String,
    /// The flags its jumps and returns set, in priority order, with the network each goes to.
    /// A place past the last network ends the program (a return).
    pub jumps: Vec<(String, usize)>,
}

/// Whether any jump goes back (or to its own network).
pub fn backward(segments: &[Segment]) -> bool {
    segments
        .iter()
        .any(|segment| segment.jumps.iter().any(|(_, to)| *to <= segment.network))
}

/// The program body. `counter` names a DINT variable the caller declares when [`backward`].
pub fn assemble(segments: &[Segment], counter: &str) -> String {
    // Each scan starts with no jump taken.
    let mut body: String = segments
        .iter()
        .flat_map(|segment| &segment.jumps)
        .map(|(flag, _)| format!("{flag} := FALSE;\n"))
        .collect();
    if !backward(segments) {
        for segment in segments {
            let skipped: Vec<&str> = segments
                .iter()
                .flat_map(|from| {
                    from.jumps
                        .iter()
                        .map(move |(flag, to)| (from.network, flag, *to))
                })
                .filter(|(from, _, to)| *from < segment.network && segment.network < *to)
                .map(|(_, flag, _)| flag.as_str())
                .collect();
            if skipped.is_empty() {
                body.push_str(&segment.code);
            } else {
                let (heading, rest) = split_heading(&segment.code);
                body.push_str(heading);
                body.push_str(&format!(
                    "IF NOT ({}) THEN\n{rest}END_IF;\n",
                    skipped.join(" OR ")
                ));
            }
        }
        return body;
    }
    // The first enabled network at or after a place, or 0 (the end).
    let resume = |place: usize| {
        segments
            .iter()
            .find(|segment| segment.network >= place)
            .map_or(0, |segment| segment.network + 1)
    };
    let Some(first) = segments.first() else {
        return body;
    };
    body.push_str(&format!(
        "{counter} := {};\nWHILE {counter} <> 0 DO\n    CASE {counter} OF\n",
        first.network + 1
    ));
    for segment in segments {
        body.push_str(&format!("    {}:\n", segment.network + 1));
        for line in segment.code.lines() {
            body.push_str(&format!("        {line}\n"));
        }
        let next = resume(segment.network + 1);
        if segment.jumps.is_empty() {
            body.push_str(&format!("        {counter} := {next};\n"));
        } else {
            for (number, (flag, to)) in segment.jumps.iter().enumerate() {
                let keyword = if number == 0 { "IF" } else { "ELSIF" };
                body.push_str(&format!(
                    "        {keyword} {flag} THEN\n            {counter} := {};\n",
                    resume(*to)
                ));
            }
            body.push_str(&format!(
                "        ELSE\n            {counter} := {next};\n        END_IF;\n"
            ));
        }
    }
    body.push_str("    END_CASE;\nEND_WHILE;\n");
    body
}

/// A network's leading comment lines, and the rest.
fn split_heading(code: &str) -> (&str, &str) {
    let at = code
        .split_inclusive('\n')
        .take_while(|line| line.starts_with("(*"))
        .map(str::len)
        .sum::<usize>();
    code.split_at(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn segment(network: usize, code: &str, jumps: &[(&str, usize)]) -> Segment {
        Segment {
            network,
            code: code.into(),
            jumps: jumps
                .iter()
                .map(|(flag, to)| ((*flag).into(), *to))
                .collect(),
        }
    }

    #[test]
    fn forward_jumps_guard_and_a_jump_back_loops() {
        let forward = [
            segment(0, "(* N1 *)\nJ := A;\n", &[("J", 2)]),
            segment(1, "(* N2 *)\nB := A;\n", &[]),
            segment(2, "(* N3 *)\nC := A;\n", &[]),
        ];
        assert!(!backward(&forward));
        assert_eq!(
            assemble(&forward, "Pc"),
            "J := FALSE;\n(* N1 *)\nJ := A;\n(* N2 *)\nIF NOT (J) THEN\nB := A;\nEND_IF;\n(* N3 *)\nC := A;\n"
        );
        // Network 2 is disabled, network 4 jumps back to 1, network 1 returns.
        let back = [
            segment(0, "(* N1 *)\nR := X;\n", &[("R", 4)]),
            segment(2, "(* N3 *)\nB := A;\n", &[]),
            segment(3, "(* N4 *)\nJ := A;\n", &[("J", 0)]),
        ];
        assert!(backward(&back));
        let body = assemble(&back, "Pc");
        assert!(body.contains("Pc := 1;\nWHILE Pc <> 0 DO\n    CASE Pc OF\n    1:\n        (* N1 *)\n        R := X;\n        IF R THEN\n            Pc := 0;\n        ELSE\n            Pc := 3;\n        END_IF;\n"), "{body}");
        assert!(
            body.contains("    3:\n        (* N3 *)\n        B := A;\n        Pc := 4;\n"),
            "{body}"
        );
        assert!(body.contains("        IF J THEN\n            Pc := 1;\n        ELSE\n            Pc := 0;\n        END_IF;\n    END_CASE;\nEND_WHILE;\n"), "{body}");
    }
}
