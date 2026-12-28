//! Calls of the standard functions Procerion adds (`abi/procerion_std.hpp`) that STruC++ (0.7.0, 0.8.1)
//! would get wrong, rewritten in the ST source before it is compiled (runtime v0.34.0).
//!
//! STruC++ passes a call of a function it does not know to the C++ with the arguments in the
//! order they are written, names dropped. So:
//!
//! * a call with named inputs (`CONCAT_DATE(DAY := 22, MONTH := 5, YEAR := 2025)`) gets its
//!   arguments in the order of the standard's declaration;
//! * a `SPLIT_DATE`, `SPLIT_TOD` or `SPLIT_DT` statement, named (`YEAR => y`) or positional,
//!   becomes one assignment per output (`y := PROCERION_SPLIT_DATE_YEAR(d);`). An output may
//!   then be a global, which STruC++ reads into a copy when it is passed to a function in a
//!   threaded build, and outputs may be left out in the named form.
//!
//! The rewritten statement stays on the lines of the original, so messages keep their line
//! numbers. The input of a SPLIT_ statement is evaluated once per output.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
//! Part of the compilation the STruC++ Runtime Library Exception looks at; see LICENSING.md.

/// The standard functions with their parameters in declaration order (IEC 61131-3 table 36),
/// and whether they are SPLIT_ functions (the first parameter the input, the rest outputs).
const FUNCTIONS: &[(&str, &[&str], bool)] = &[
    ("CONCAT_DATE", &["YEAR", "MONTH", "DAY"], false),
    (
        "CONCAT_TOD",
        &["HOUR", "MINUTE", "SECOND", "MILLISECOND"],
        false,
    ),
    (
        "CONCAT_DT",
        &[
            "YEAR",
            "MONTH",
            "DAY",
            "HOUR",
            "MINUTE",
            "SECOND",
            "MILLISECOND",
        ],
        false,
    ),
    ("DAY_OF_WEEK", &["IN"], false),
    ("SPLIT_DATE", &["IN", "YEAR", "MONTH", "DAY"], true),
    (
        "SPLIT_TOD",
        &["IN", "HOUR", "MINUTE", "SECOND", "MILLISECOND"],
        true,
    ),
    (
        "SPLIT_DT",
        &[
            "IN",
            "YEAR",
            "MONTH",
            "DAY",
            "HOUR",
            "MINUTE",
            "SECOND",
            "MILLISECOND",
        ],
        true,
    ),
];

/// Which bytes are code (not in a comment, a string or a `{ … }` pragma).
fn code_mask(source: &[u8]) -> Vec<bool> {
    let mut mask = vec![true; source.len()];
    let mut index = 0;
    while index < source.len() {
        let start = index;
        match source[index] {
            b'/' if source.get(index + 1) == Some(&b'/') => {
                while index < source.len() && source[index] != b'\n' {
                    index += 1;
                }
            }
            b'(' if source.get(index + 1) == Some(&b'*') => {
                let mut depth = 0;
                while index < source.len() {
                    if source[index] == b'(' && source.get(index + 1) == Some(&b'*') {
                        depth += 1;
                        index += 2;
                    } else if source[index] == b'*' && source.get(index + 1) == Some(&b')') {
                        depth -= 1;
                        index += 2;
                        if depth == 0 {
                            break;
                        }
                    } else {
                        index += 1;
                    }
                }
            }
            b'{' => {
                let mut depth = 0;
                while index < source.len() {
                    match source[index] {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                index += 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                    index += 1;
                }
            }
            quote @ (b'\'' | b'"') => {
                index += 1;
                while index < source.len() && source[index] != quote {
                    // `$'` and `$"` are escaped quotes.
                    index += if source[index] == b'$' { 2 } else { 1 };
                }
                index += 1;
            }
            _ => {
                index += 1;
                continue;
            }
        }
        for flag in &mut mask[start..index.min(source.len())] {
            *flag = false;
        }
    }
    mask
}

fn word_byte(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric()
}

/// An argument: the formal name and whether it was given with `=>`, and the expression.
struct Argument<'a> {
    name: Option<(String, bool)>,
    expression: &'a str,
}

fn argument(text: &str) -> Argument<'_> {
    let trimmed = text.trim();
    let end = trimmed.bytes().take_while(|b| word_byte(*b)).count();
    if end > 0 && !trimmed.as_bytes()[0].is_ascii_digit() {
        let rest = trimmed[end..].trim_start();
        for (operator, output) in [(":=", false), ("=>", true)] {
            if let Some(expression) = rest.strip_prefix(operator) {
                return Argument {
                    name: Some((trimmed[..end].to_ascii_uppercase(), output)),
                    expression: expression.trim(),
                };
            }
        }
    }
    Argument {
        name: None,
        expression: trimmed,
    }
}

/// Where the arguments of a call end: the byte of its `)`, and the top-level commas.
fn arguments_end(source: &[u8], mask: &[bool], open: usize) -> Option<(usize, Vec<usize>)> {
    let mut depth = 0;
    let mut commas = Vec::new();
    for (index, byte) in source.iter().enumerate().skip(open) {
        if !mask[index] {
            continue;
        }
        match byte {
            b'(' | b'[' => depth += 1,
            b')' | b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some((index, commas));
                }
            }
            b',' if depth == 1 => commas.push(index),
            _ => {}
        }
    }
    None
}

/// The source with the calls rewritten, or what is wrong with a call (with its line).
pub fn rewrite(source: &str) -> Result<String, String> {
    let bytes = source.as_bytes();
    let mask = code_mask(bytes);
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut index = 0;
    while index < bytes.len() {
        if !mask[index] || !word_byte(bytes[index]) || (index > 0 && word_byte(bytes[index - 1])) {
            index += 1;
            continue;
        }
        let end = index + bytes[index..].iter().take_while(|b| word_byte(**b)).count();
        let word = source[index..end].to_ascii_uppercase();
        let Some(&(name, parameters, split)) = FUNCTIONS.iter().find(|(name, _, _)| *name == word)
        else {
            index = end;
            continue;
        };
        let open = end
            + bytes[end..]
                .iter()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
        if bytes.get(open) != Some(&b'(') {
            index = end;
            continue;
        }
        let line = source[..index].matches('\n').count() + 1;
        let Some((close, commas)) = arguments_end(bytes, &mask, open) else {
            return Err(format!("line {line}: {name}: the call is not closed"));
        };
        let mut pieces = Vec::new();
        let mut from = open + 1;
        for comma in commas.iter().copied().chain([close]) {
            pieces.push(&source[from..comma]);
            from = comma + 1;
        }
        let arguments: Vec<Argument> = pieces.iter().map(|text| argument(text)).collect();
        let named = arguments.iter().any(|a| a.name.is_some());
        if !split && !named {
            // Calls inside its arguments are looked at as well.
            index = open + 1;
            continue;
        }
        if named && arguments.iter().any(|a| a.name.is_none()) {
            return Err(format!(
                "line {line}: {name}: give every argument with its name, or none"
            ));
        }
        // The expressions by parameter, in declaration order.
        let mut given: Vec<Option<String>> = vec![None; parameters.len()];
        if named {
            for argument in &arguments {
                let (formal, output) = argument.name.as_ref().unwrap();
                let Some(position) = parameters.iter().position(|p| p == formal) else {
                    return Err(format!(
                        "line {line}: {name} has no parameter {formal} (it has {})",
                        parameters.join(", ")
                    ));
                };
                if split && position > 0 && !output {
                    return Err(format!(
                        "line {line}: {name}: the output {formal} is given with =>"
                    ));
                }
                if (!split || position == 0) && *output {
                    return Err(format!(
                        "line {line}: {name}: the input {formal} is given with :="
                    ));
                }
                if given[position]
                    .replace(rewrite(argument.expression)?)
                    .is_some()
                {
                    return Err(format!("line {line}: {name}: {formal} is given twice"));
                }
            }
        } else {
            if arguments.len() != parameters.len() {
                return Err(format!(
                    "line {line}: {name} takes {} arguments ({})",
                    parameters.len(),
                    parameters.join(", ")
                ));
            }
            for (slot, argument) in given.iter_mut().zip(&arguments) {
                *slot = Some(rewrite(argument.expression)?);
            }
        }
        if !split {
            if let Some(missing) = given.iter().position(Option::is_none) {
                return Err(format!(
                    "line {line}: {name}: the input {} is missing",
                    parameters[missing]
                ));
            }
            out.push_str(&source[copied..index]);
            out.push_str(&format!(
                "{name}({})",
                given
                    .iter()
                    .map(|e| e.as_deref().unwrap())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            copied = close + 1;
            index = close + 1;
            continue;
        }
        // A SPLIT_ call is a statement: it ends with `;`.
        let after = close
            + 1
            + bytes[close + 1..]
                .iter()
                .take_while(|b| b.is_ascii_whitespace())
                .count();
        if bytes.get(after) != Some(&b';') {
            return Err(format!("line {line}: {name} gives its results through its outputs and is called as a statement"));
        }
        let Some(input) = given[0].clone() else {
            return Err(format!("line {line}: {name}: the input IN is missing"));
        };
        let mut assignments = Vec::new();
        for (position, output) in given.iter().enumerate().skip(1) {
            if let Some(target) = output {
                if target.is_empty() {
                    return Err(format!(
                        "line {line}: {name}: the output {} has no variable",
                        parameters[position]
                    ));
                }
                assignments.push(format!(
                    "{target} := PROCERION_{name}_{}({input});",
                    parameters[position]
                ));
            }
        }
        // The lines the call took, so the next statement keeps its line number.
        let mut statement = assignments.join(" ");
        statement.push_str(&"\n".repeat(source[index..after].matches('\n').count()));
        out.push_str(&source[copied..index]);
        out.push_str(&statement);
        copied = after + 1;
        index = after + 1;
    }
    out.push_str(&source[copied..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_inputs_are_put_in_declaration_order() {
        assert_eq!(
            rewrite("d := CONCAT_DATE(DAY := 22, month := 5, YEAR := y + 1);").unwrap(),
            "d := CONCAT_DATE(y + 1, 5, 22);"
        );
        assert_eq!(
            rewrite("n := DAY_OF_WEEK(IN := d);").unwrap(),
            "n := DAY_OF_WEEK(d);"
        );
        // Positional calls and other functions stay as they are.
        let plain =
            "d := CONCAT_DATE(2025, 5, 22); x := MY_CONCAT_DATE(DAY := 1); s := 'SPLIT_DATE(x)';";
        assert_eq!(rewrite(plain).unwrap(), plain);
    }

    #[test]
    fn a_split_statement_becomes_one_assignment_per_output() {
        assert_eq!(
            rewrite("SPLIT_DATE(IN := d, DAY => n, YEAR => G.Year);\nx := 1;").unwrap(),
            "G.Year := PROCERION_SPLIT_DATE_YEAR(d); n := PROCERION_SPLIT_DATE_DAY(d);\nx := 1;"
        );
        assert_eq!(
            rewrite("IF a THEN SPLIT_TOD(t, h,\n m, s, ms); END_IF;").unwrap(),
            "IF a THEN h := PROCERION_SPLIT_TOD_HOUR(t); m := PROCERION_SPLIT_TOD_MINUTE(t); s := PROCERION_SPLIT_TOD_SECOND(t); ms := PROCERION_SPLIT_TOD_MILLISECOND(t);\n END_IF;"
        );
        // Nested calls, arrays and comments in the arguments.
        assert_eq!(
            rewrite("SPLIT_DATE(CONCAT_DATE(2025, a[1], 3), y (* year *), m, n);").unwrap(),
            "y (* year *) := PROCERION_SPLIT_DATE_YEAR(CONCAT_DATE(2025, a[1], 3)); m := PROCERION_SPLIT_DATE_MONTH(CONCAT_DATE(2025, a[1], 3)); n := PROCERION_SPLIT_DATE_DAY(CONCAT_DATE(2025, a[1], 3));"
        );
        // Comments, strings and pragmas are not code.
        let quiet = "(* SPLIT_DATE(d, y); *) // SPLIT_DATE(\n{ SPLIT_DATE(d) } s := 'SPLIT_DATE(';";
        assert_eq!(rewrite(quiet).unwrap(), quiet);
    }

    #[test]
    fn wrong_calls_are_explained_with_their_line() {
        for (source, part) in [
            (
                "\nSPLIT_DATE(d, y, m);",
                "line 2: SPLIT_DATE takes 4 arguments",
            ),
            (
                "SPLIT_DATE(IN := d, YEAR := y);",
                "the output YEAR is given with =>",
            ),
            ("SPLIT_DATE(YEAR => y);", "the input IN is missing"),
            (
                "SPLIT_DATE(IN := d, YEAR => y, YEAR => z);",
                "YEAR is given twice",
            ),
            ("SPLIT_DATE(IN := d, WEEK => y);", "has no parameter WEEK"),
            (
                "SPLIT_DATE(d, YEAR => y, m, n);",
                "every argument with its name",
            ),
            ("x := SPLIT_DATE(d, y, m, n) + 1;", "called as a statement"),
            (
                "d := CONCAT_DATE(YEAR := 1, MONTH := 2);",
                "the input DAY is missing",
            ),
            (
                "d := CONCAT_DATE(YEAR => 1, MONTH := 2, DAY := 3);",
                "the input YEAR is given with :=",
            ),
            ("SPLIT_DATE(d, y, m, n", "not closed"),
        ] {
            let error = rewrite(source).unwrap_err();
            assert!(error.contains(part), "{source}: {error}");
        }
    }
}
