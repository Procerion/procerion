//! Function blocks of the project in Ladder (Studio 0.999.211): a network can call one of the
//! project's function blocks, in ST or in SFC, as a box after its contacts, where a timer
//! would stand. The rung's power goes to a BOOL input of the block (or to EN, when none is
//! chosen: the block is then called only while power flows), and a BOOL output of the block
//! (or ENO) drives the coils. The other inputs take a constant or a variable, the outputs are
//! copied to variables after the call.
//!
//! A function (FUNCTION) of the project can stand in a box too (Studio 0.999.218): it has no
//! instance, every input needs a value, and its result is the output `OUT`, kept in the
//! network's own variable of the result type, which the coils can read when it is BOOL.
//!
//! The block's interface comes from its own declarations (VAR_INPUT, VAR_OUTPUT, VAR_IN_OUT),
//! so it is there at once, without the language service.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use crate::user_fb::Direction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::RwLock;

/// A function block called in a Ladder network.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LdBlock {
    /// The function block type.
    pub type_name: String,
    /// A declared instance of the type; empty: the network has its own.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instance: String,
    /// The BOOL input the rung's power goes to; empty: EN, the block runs while power flows.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub power_in: String,
    /// The BOOL output that drives the coils; empty: ENO, the power the block was called with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub power_out: String,
    /// Input (or VAR_IN_OUT) → a constant or a variable.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: BTreeMap<String, String>,
    /// Output → the variable it is copied to.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub outputs: BTreeMap<String, String>,
}

/// A port of a function block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    pub name: String,
    pub datatype: String,
    pub direction: Direction,
}

/// A function block's ports, in declaration order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interface {
    pub name: String,
    pub pins: Vec<Pin>,
    /// The result type of a function; none for a function block.
    pub result: Option<String>,
}

/// The name of a function's result pin.
pub const RESULT: &str = "OUT";

impl Interface {
    pub fn is_function(&self) -> bool {
        self.result.is_some()
    }
    pub fn pin(&self, name: &str) -> Option<&Pin> {
        self.pins
            .iter()
            .find(|pin| pin.name.eq_ignore_ascii_case(name))
    }
    pub fn inputs(&self) -> impl Iterator<Item = &Pin> {
        self.pins
            .iter()
            .filter(|pin| pin.direction != Direction::Output)
    }
    pub fn outputs(&self) -> impl Iterator<Item = &Pin> {
        self.pins
            .iter()
            .filter(|pin| pin.direction == Direction::Output)
    }
    /// The BOOL inputs the power can go to.
    pub fn bool_inputs(&self) -> impl Iterator<Item = &Pin> {
        self.pins.iter().filter(|pin| {
            pin.direction == Direction::Input && pin.datatype.eq_ignore_ascii_case("BOOL")
        })
    }
    pub fn bool_outputs(&self) -> impl Iterator<Item = &Pin> {
        self.outputs()
            .filter(|pin| pin.datatype.eq_ignore_ascii_case("BOOL"))
    }
    /// A new box: the power to the first BOOL input and from the first BOOL output.
    pub fn new_block(&self) -> LdBlock {
        LdBlock {
            type_name: self.name.clone(),
            power_in: self
                .bool_inputs()
                .next()
                .map(|pin| pin.name.clone())
                .unwrap_or_default(),
            power_out: self
                .bool_outputs()
                .next()
                .map(|pin| pin.name.clone())
                .unwrap_or_default(),
            ..LdBlock::default()
        }
    }
}

/// The ports declared in `text` (a function block's source or its declarations).
pub fn parse(name: &str, text: &str) -> Interface {
    let tokens: Vec<&str> = crate::lex::lex(text, crate::lex::Dialect::Portable)
        .into_iter()
        .filter(|t| {
            !matches!(
                t.kind,
                crate::lex::Kind::Comment | crate::lex::Kind::Whitespace
            )
        })
        .map(|t| &text[t.bytes])
        .collect();
    let mut pins = Vec::new();
    // A function: `FUNCTION F : INT` (without a type the 2025 form, a BOOL result).
    let result = tokens
        .first()
        .filter(|t| t.eq_ignore_ascii_case("FUNCTION"))
        .map(|_| {
            if tokens.get(2) != Some(&":") {
                return "BOOL".to_owned();
            }
            let stop = |k: usize| {
                let upper = tokens[k].to_ascii_uppercase();
                upper.starts_with("VAR")
                    || upper == "END_FUNCTION"
                    || tokens[k] == ";"
                    || tokens.get(k + 1) == Some(&":=")
            };
            let end = (3..tokens.len()).find(|&k| stop(k)).unwrap_or(tokens.len());
            crate::user_fb::type_text(&tokens[3..end].join(" "))
        });
    let mut index = 0;
    while index < tokens.len() {
        let upper = tokens[index].to_ascii_uppercase();
        // Methods and properties have VAR_INPUT of their own.
        if matches!(upper.as_str(), "METHOD" | "PROPERTY" | "ACTION") {
            break;
        }
        let direction = match upper.as_str() {
            "VAR_INPUT" => Direction::Input,
            "VAR_OUTPUT" => Direction::Output,
            "VAR_IN_OUT" => Direction::InOut,
            _ => {
                index += 1;
                continue;
            }
        };
        let Some(end) = tokens[index..]
            .iter()
            .position(|t| t.eq_ignore_ascii_case("END_VAR"))
        else {
            break;
        };
        for declaration in tokens[index + 1..index + end].split(|t| *t == ";") {
            let Some(colon) = declaration.iter().position(|t| *t == ":") else {
                continue;
            };
            let type_end = declaration
                .windows(2)
                .position(|pair| pair == [":", "="])
                .unwrap_or(declaration.len())
                .max(colon + 1);
            let datatype = crate::user_fb::type_text(&declaration[colon + 1..type_end].join(" "));
            for names in declaration[..colon].split(|t| *t == ",") {
                // Qualifiers (RETAIN, CONSTANT) come before the first name.
                if let Some(name) = names.last() {
                    pins.push(Pin {
                        name: (*name).to_owned(),
                        datatype: datatype.clone(),
                        direction,
                    });
                }
            }
        }
        index += end + 1;
    }
    if let Some(result) = &result {
        pins.push(Pin {
            name: RESULT.to_owned(),
            datatype: result.clone(),
            direction: Direction::Output,
        });
    }
    Interface {
        name: name.to_owned(),
        pins,
        result,
    }
}

/// The function blocks a Ladder network on the selected device can call, with a key that
/// changes when one of them does.
static AVAILABLE: RwLock<(u64, Vec<Interface>)> = RwLock::new((0, Vec::new()));

/// The function blocks Ladder can call now.
pub fn available() -> Vec<Interface> {
    if let Some(interfaces) = TEST_AVAILABLE.with(|t| t.borrow().clone()) {
        return interfaces;
    }
    AVAILABLE.read().map(|a| a.1.clone()).unwrap_or_default()
}

/// The interface of the function block `name`, when Ladder can call it.
pub fn find(name: &str) -> Option<Interface> {
    if let Some(interfaces) = TEST_AVAILABLE.with(|t| t.borrow().clone()) {
        return interfaces
            .into_iter()
            .find(|i| i.name.eq_ignore_ascii_case(name));
    }
    AVAILABLE
        .read()
        .ok()?
        .1
        .iter()
        .find(|i| i.name.eq_ignore_ascii_case(name))
        .cloned()
}

/// Called with the function blocks and functions Ladder can call, as (name, ST text or SFC
/// declarations); they are parsed again only when one has changed.
pub fn update_from(blocks: &[(&str, &str)]) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    blocks.hash(&mut hasher);
    let key = hasher.finish().max(1);
    if AVAILABLE.read().is_ok_and(|a| a.0 == key) {
        return;
    }
    let mut interfaces: Vec<Interface> = blocks
        .iter()
        .map(|(name, text)| parse(name, text))
        // A function with VAR_OUTPUT cannot stand in a box (its outputs need `=>`).
        .filter(|i| {
            !i.is_function()
                || i.outputs().all(|pin| pin.name == RESULT) && i.outputs().count() == 1
        })
        .collect();
    interfaces.sort_by_key(|i| i.name.to_ascii_uppercase());
    if let Ok(mut available) = AVAILABLE.write() {
        *available = (key, interfaces);
    }
}

thread_local! {
    /// The function blocks a test sees (each test runs on its own thread).
    static TEST_AVAILABLE: std::cell::RefCell<Option<Vec<Interface>>> = const { std::cell::RefCell::new(None) };
}

#[doc(hidden)]
pub fn set_for_test(interfaces: Vec<Interface>) {
    TEST_AVAILABLE.with(|t| *t.borrow_mut() = Some(interfaces));
}

fn identifier(text: &str) -> bool {
    let mut chars = text.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// A literal: TRUE/FALSE, a number, a typed or based literal (T#5s, INT#3, 16#FF) or a string.
pub fn literal(value: &str) -> bool {
    let upper = value.to_ascii_uppercase();
    if upper == "TRUE" || upper == "FALSE" {
        return true;
    }
    if (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
        || (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
    {
        return true;
    }
    if let Some((prefix, rest)) = value.split_once('#') {
        return !rest.is_empty()
            && (identifier(prefix) || prefix.bytes().all(|b| b.is_ascii_digit()))
            && !rest.contains([';', ' ']);
    }
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    !digits.is_empty()
        && digits.chars().next().is_some_and(|c| c.is_ascii_digit())
        && digits
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '+' || c == '-')
}

/// A variable or a path into one (`Recipe.Temp`, `Values[2]`) whose first name is declared:
/// the text with the declared name's spelling.
fn variable(variables: &BTreeMap<String, String>, value: &str) -> Option<String> {
    let end = value.find(['.', '[']).unwrap_or(value.len());
    let (root, rest) = value.split_at(end);
    let declared = variables
        .keys()
        .find(|name| name.eq_ignore_ascii_case(root))?;
    let rest_ok = rest
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '[' | ']' | ','));
    rest_ok.then(|| format!("{declared}{rest}"))
}

/// The instance a network's box calls when it has no declared one: `_Block` for the first
/// box of the network, `_Block2`, `_Block3` … for the boxes after it.
pub fn generated_instance(network: usize, position: usize) -> String {
    if position == 0 {
        format!("ProcerionLdState_N{}_Block", network + 1)
    } else {
        format!("ProcerionLdState_N{}_Block{}", network + 1, position + 1)
    }
}

/// The most boxes in one network, in series.
pub const MAX_BOXES: usize = 4;

/// The most value lines a box shows; more are summed up in one line.
pub const BOX_LINES: usize = 8;

/// The distance between two value lines (an online value badge fits).
pub const BOX_ROW: f32 = 17.;

/// The height of a box that shows `lines` value lines.
pub fn box_height(lines: usize) -> f32 {
    let shown = if lines > BOX_LINES {
        BOX_LINES + 1
    } else {
        lines
    };
    48. + shown as f32 * BOX_ROW
}

impl LdBlock {
    /// The name of the pin the rung's power goes to.
    pub fn power_in_label(&self) -> &str {
        if self.power_in.trim().is_empty() {
            "EN"
        } else {
            self.power_in.trim()
        }
    }

    /// The name of the pin the coils get their power from.
    pub fn power_out_label(&self) -> &str {
        if self.power_out.trim().is_empty() {
            "ENO"
        } else {
            self.power_out.trim()
        }
    }

    /// The function the box calls, when it is one.
    pub fn function(&self) -> Option<Interface> {
        find(self.type_name.trim()).filter(Interface::is_function)
    }

    /// The type of the network's own variable for the box: the block, or a function's result.
    pub fn generated_type(&self) -> String {
        self.function()
            .and_then(|i| i.result)
            .unwrap_or_else(|| self.type_name.trim().to_owned())
    }

    /// The instance the box calls (for a function, the variable that keeps its result).
    pub fn instance_name(&self, network: usize, position: usize) -> String {
        if self.instance.trim().is_empty() {
            generated_instance(network, position)
        } else {
            self.instance.trim().to_owned()
        }
    }

    /// The problems that stop a build, without the block's interface.
    pub fn check(&self, variables: &BTreeMap<String, String>) -> Result<(), String> {
        if !identifier(self.type_name.trim()) {
            return Err(procerion_i18n::tr("choose the function block of the box").into());
        }
        let instance = self.instance.trim();
        if !instance.is_empty() && self.function().is_some() {
            return Err(procerion_i18n::format(
                "{} is a function; it has no instance",
                &[self.type_name.trim()],
            ));
        }
        if !instance.is_empty() {
            match variables
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(instance))
            {
                Some((_, kind)) if kind.trim().eq_ignore_ascii_case(self.type_name.trim()) => {}
                Some((_, kind)) => {
                    return Err(procerion_i18n::format(
                        "the instance '{}' is {}, not {}",
                        &[instance, &kind.to_string(), self.type_name.trim()],
                    ))
                }
                None => {
                    return Err(procerion_i18n::format(
                        "the instance '{}' is not declared",
                        &[instance],
                    ))
                }
            }
        }
        for pin in [&self.power_in, &self.power_out]
            .into_iter()
            .chain(self.inputs.keys())
            .chain(self.outputs.keys())
        {
            if !pin.is_empty() && !identifier(pin) {
                return Err(procerion_i18n::format(
                    "'{}' is not a pin name",
                    &[&pin.to_string()],
                ));
            }
        }
        if self
            .inputs
            .keys()
            .any(|pin| pin.eq_ignore_ascii_case(&self.power_in))
        {
            return Err(procerion_i18n::format(
                "the power goes to {}; it cannot have a value too",
                &[&self.power_in.to_string()],
            ));
        }
        for (pin, value) in &self.inputs {
            let value = value.trim();
            if !value.is_empty() && !literal(value) && variable(variables, value).is_none() {
                return Err(procerion_i18n::format(
                    "{}: '{}' must be a declared variable or a constant",
                    &[&pin.to_string(), value],
                ));
            }
        }
        for (pin, value) in &self.outputs {
            let value = value.trim();
            if !value.is_empty() && variable(variables, value).is_none() {
                return Err(procerion_i18n::format(
                    "{}: '{}' must be a declared variable",
                    &[&pin.to_string(), value],
                ));
            }
        }
        Ok(())
    }

    /// The call in ST, and the power after the box.
    pub fn statements(
        &self,
        network: usize,
        position: usize,
        power: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<(String, String), String> {
        self.statements_as(&self.instance_name(network, position), power, variables)
    }

    /// As `statements`, for a box anywhere: `instance` is what it calls, or what keeps a
    /// function's result.
    pub fn statements_as(
        &self,
        instance: &str,
        power: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<(String, String), String> {
        self.check(variables)?;
        if let Some(function) = self.function() {
            return self.function_statements(&function, instance, power, variables);
        }
        let mut arguments = Vec::new();
        if !self.power_in.is_empty() {
            arguments.push(format!("{} := {power}", self.power_in));
        }
        for (pin, value) in &self.inputs {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let value = if literal(value) {
                value.to_owned()
            } else {
                variable(variables, value).unwrap_or_else(|| value.to_owned())
            };
            arguments.push(format!("{pin} := {value}"));
        }
        let mut call = format!("{instance}({});\n", arguments.join(", "));
        for (pin, target) in &self.outputs {
            if let Some(target) = variable(variables, target.trim()) {
                call.push_str(&format!("{target} := {instance}.{pin};\n"));
            }
        }
        let code = if self.power_in.is_empty() {
            // EN: the block runs only while power flows.
            let inner: String = call.lines().map(|line| format!("    {line}\n")).collect();
            format!("IF {power} THEN\n{inner}END_IF;\n")
        } else {
            call
        };
        let after = if self.power_out.is_empty() {
            power.to_owned()
        } else {
            format!("{instance}.{}", self.power_out)
        };
        Ok((code, after))
    }

    /// A function's call: every input in declaration order (the power on its BOOL input), the
    /// result in the network's own variable, copied to the target of `OUT`.
    fn function_statements(
        &self,
        function: &Interface,
        result: &str,
        power: &str,
        variables: &BTreeMap<String, String>,
    ) -> Result<(String, String), String> {
        let mut arguments = Vec::new();
        for pin in function.inputs() {
            if pin.name.eq_ignore_ascii_case(self.power_in.trim()) {
                arguments.push(power.to_owned());
                continue;
            }
            let value = self
                .inputs
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(&pin.name))
                .map(|(_, value)| value.trim())
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    procerion_i18n::format("the input {} needs a value", &[&pin.name.to_string()])
                })?;
            arguments.push(if literal(value) {
                value.to_owned()
            } else {
                variable(variables, value).unwrap_or_else(|| value.to_owned())
            });
        }
        let mut call = format!(
            "{result} := {}({});\n",
            self.type_name.trim(),
            arguments.join(", ")
        );
        for (pin, target) in &self.outputs {
            if let (true, Some(target)) = (
                pin.eq_ignore_ascii_case(RESULT),
                variable(variables, target.trim()),
            ) {
                call.push_str(&format!("{target} := {result};\n"));
            }
        }
        let code = if self.power_in.trim().is_empty() {
            let inner: String = call.lines().map(|line| format!("    {line}\n")).collect();
            format!("IF {power} THEN\n{inner}END_IF;\n")
        } else {
            call
        };
        let after = if self.power_out.trim().is_empty() {
            power.to_owned()
        } else {
            result.to_owned()
        };
        Ok((code, after))
    }

    /// The variables the box names (the first name of a path), for the variable list.
    pub fn variables(&self) -> Vec<String> {
        self.inputs
            .values()
            .chain(self.outputs.values())
            .chain(std::iter::once(&self.instance))
            .map(|value| value.trim())
            .filter(|value| !value.is_empty() && !literal(value))
            .map(|value| value[..value.find(['.', '[']).unwrap_or(value.len())].to_owned())
            .collect()
    }

    /// The lines shown in the box: inputs with their values, then outputs with their targets.
    /// The value lines of the box, each with the variable whose online value belongs to it
    /// (none for a constant).
    pub fn lines(&self, interface: Option<&Interface>) -> Vec<(String, Option<String>)> {
        let mut lines = Vec::new();
        let order: Vec<(String, Direction)> = match interface {
            Some(interface) => interface
                .pins
                .iter()
                .map(|p| (p.name.clone(), p.direction))
                .collect(),
            None => self
                .inputs
                .keys()
                .map(|p| (p.clone(), Direction::Input))
                .chain(self.outputs.keys().map(|p| (p.clone(), Direction::Output)))
                .collect(),
        };
        for (pin, direction) in order {
            let found = |map: &BTreeMap<String, String>| {
                map.iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&pin))
                    .map(|(_, v)| v.trim().to_owned())
                    .filter(|v| !v.is_empty())
            };
            match direction {
                Direction::Output => {
                    if let Some(target) = found(&self.outputs) {
                        lines.push((format!("{pin} → {target}"), Some(target)));
                    }
                }
                _ => {
                    if let Some(value) = found(&self.inputs) {
                        let variable = (!literal(&value)).then(|| value.clone());
                        lines.push((format!("{pin}: {value}"), variable));
                    }
                }
            }
        }
        lines
    }
}

impl LdBlock {
    /// The instance member that drives the coils, relative to the program (none with ENO).
    pub fn power_out_path(&self, network: usize, position: usize) -> Option<String> {
        self.power_out_of(self.instance_name(network, position))
    }
    /// The same for a box that calls `instance`.
    pub fn power_out_of(&self, instance: String) -> Option<String> {
        let pin = self.power_out.trim();
        if pin.is_empty() {
            return None;
        }
        Some(if self.function().is_some() {
            instance
        } else {
            format!("{instance}.{pin}")
        })
    }
}

impl LdBlock {
    /// One line about the box for searches, reports and comparisons:
    /// `FB_Add (Adder) EN → ENO · Step = 2 · Total → Sum`.
    pub fn summary(&self) -> String {
        let instance = if self.function().is_some() {
            "function"
        } else if self.instance.trim().is_empty() {
            "own instance"
        } else {
            self.instance.trim()
        };
        let mut text = format!(
            "{} ({instance}) {} → {}",
            self.type_name.trim(),
            self.power_in_label(),
            self.power_out_label()
        );
        for (pin, value) in &self.inputs {
            if !value.trim().is_empty() {
                text.push_str(&format!(" · {pin} = {}", value.trim()));
            }
        }
        for (pin, target) in &self.outputs {
            if !target.trim().is_empty() {
                text.push_str(&format!(" · {pin} → {}", target.trim()));
            }
        }
        text
    }
}

/// The pins the box names that the block no longer has (after a change to its declarations).
pub fn stale_pins(block: &LdBlock, interface: &Interface) -> Vec<String> {
    let has = |name: &str, output: bool| {
        interface
            .pin(name)
            .is_some_and(|pin| (pin.direction == Direction::Output) == output)
    };
    let mut stale: Vec<String> = block
        .inputs
        .keys()
        .filter(|name| !has(name, false))
        .chain(block.outputs.keys().filter(|name| !has(name, true)))
        .cloned()
        .collect();
    if !block.power_in.trim().is_empty() && !has(block.power_in.trim(), false) {
        stale.push(block.power_in.trim().to_owned());
    }
    if !block.power_out.trim().is_empty() && !has(block.power_out.trim(), true) {
        stale.push(block.power_out.trim().to_owned());
    }
    stale
}

/// What is wrong with the box against its block, as the editor marks it: pins the block no
/// longer has, power pins that are not BOOL, VAR_IN_OUT pins without a variable, and
/// variables declared with another type than their pin.
pub fn pin_problems(
    block: &LdBlock,
    interface: &Interface,
    variables: &BTreeMap<String, String>,
) -> Vec<String> {
    let mut problems: Vec<String> = stale_pins(block, interface)
        .into_iter()
        .map(|pin| procerion_i18n::format("the block has no pin {}", &[&pin.to_string()]))
        .collect();
    for pin in [block.power_in.trim(), block.power_out.trim()] {
        if let Some(found) = interface
            .pin(pin)
            .filter(|found| !found.datatype.eq_ignore_ascii_case("BOOL"))
        {
            problems.push(procerion_i18n::format(
                "the power pin {} is {}, not BOOL",
                &[&found.name.to_string(), &found.datatype.to_string()],
            ));
        }
    }
    for pin in interface
        .pins
        .iter()
        .filter(|pin| pin.direction == Direction::InOut)
    {
        let value = block
            .inputs
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(&pin.name))
            .map(|(_, value)| value.trim())
            .unwrap_or("");
        if value.is_empty() || literal(value) {
            problems.push(procerion_i18n::format(
                "the VAR_IN_OUT pin {} needs a variable",
                &[&pin.name.to_string()],
            ));
        }
    }
    if interface.is_function() {
        for pin in interface.inputs().filter(|pin| {
            pin.direction == Direction::Input
                && !pin.name.eq_ignore_ascii_case(block.power_in.trim())
        }) {
            if !block.inputs.iter().any(|(name, value)| {
                name.eq_ignore_ascii_case(&pin.name) && !value.trim().is_empty()
            }) {
                problems.push(procerion_i18n::format(
                    "the input {} needs a value",
                    &[&pin.name.to_string()],
                ));
            }
        }
    }
    for (name, value) in block.inputs.iter().chain(block.outputs.iter()) {
        let value = value.trim();
        let (Some(pin), Some((_, kind))) = (
            interface.pin(name),
            variables
                .iter()
                .find(|(declared, _)| declared.eq_ignore_ascii_case(value)),
        ) else {
            continue;
        };
        if !kind.trim().eq_ignore_ascii_case(&pin.datatype) {
            problems.push(procerion_i18n::format(
                "{}: '{}' is {}, the pin is {}",
                &[
                    &name.to_string(),
                    value,
                    kind.trim(),
                    &pin.datatype.to_string(),
                ],
            ));
        }
    }
    problems
}

impl LdBlock {
    /// Leaves out the pins the block no longer has; the power then goes to EN and comes from ENO.
    pub fn forget_pins(&mut self, interface: &Interface) {
        let has = |name: &str, output: bool| {
            interface
                .pin(name)
                .is_some_and(|pin| (pin.direction == Direction::Output) == output)
        };
        self.inputs.retain(|name, _| has(name, false));
        self.outputs.retain(|name, _| has(name, true));
        if !self.power_in.trim().is_empty() && !has(self.power_in.trim(), false) {
            self.power_in.clear();
        }
        if !self.power_out.trim().is_empty() && !has(self.power_out.trim(), true) {
            self.power_out.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const FB: &str = "FUNCTION_BLOCK FB_Pump\nVAR_INPUT\n    Run : BOOL;\n    Speed : REAL := 50.0; (* % *)\n    Name : STRING[16];\nEND_VAR\nVAR_OUTPUT\n    Running, Fault : BOOL;\n    Hours : TIME;\nEND_VAR\nVAR_IN_OUT\n    Log : ARRAY [0..7] OF BYTE;\nEND_VAR\nVAR\n    Hidden : BOOL;\nEND_VAR\nRunning := Run;\nEND_FUNCTION_BLOCK\nMETHOD Reset\nVAR_INPUT\n    Hard : BOOL;\nEND_VAR\nEND_METHOD\n";

    /// A function's result type comes from its header and is the output OUT; without a type
    /// (the 2025 form) it is BOOL. A function block has no result.
    #[test]
    fn a_function_has_its_result_as_out() {
        let text = "FUNCTION FC_Text : STRING[20]\nVAR_INPUT\n    N : INT;\nEND_VAR\nFC_Text := INT_TO_STRING(N);\nEND_FUNCTION";
        let interface = parse("FC_Text", text);
        assert_eq!(interface.result.as_deref(), Some("STRING[20]"));
        assert_eq!(
            interface
                .outputs()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["OUT"]
        );
        let short = parse(
            "FC_On",
            "FUNCTION FC_On\nVAR_INPUT\n    X : INT;\nEND_VAR\nFC_On := X > 0;\nEND_FUNCTION",
        );
        assert_eq!(short.result.as_deref(), Some("BOOL"));
        assert_eq!(
            short.bool_outputs().count(),
            1,
            "the BOOL result can drive the coils"
        );
        assert!(!parse("FB_Pump", FB).is_function());
    }

    #[test]
    fn the_interface_is_read_from_the_declarations() {
        let interface = parse("FB_Pump", FB);
        let pins: Vec<String> = interface
            .pins
            .iter()
            .map(|p| format!("{} {} {:?}", p.name, p.datatype, p.direction))
            .collect();
        assert_eq!(
            pins,
            [
                "Run BOOL Input",
                "Speed REAL Input",
                "Name STRING[16] Input",
                "Running BOOL Output",
                "Fault BOOL Output",
                "Hours TIME Output",
                "Log ARRAY[0..7] OF BYTE InOut"
            ]
        );
        let block = interface.new_block();
        assert_eq!(
            (block.power_in.as_str(), block.power_out.as_str()),
            ("Run", "Running")
        );
    }

    fn variables() -> BTreeMap<String, String> {
        crate::declarations::variables("VAR\n    Start : BOOL;\n    Setpoint : REAL;\n    Pump1 : FB_Pump;\n    Other : TON;\n    Done : TIME;\n    Buffer : ARRAY [0..7] OF BYTE;\nEND_VAR").unwrap()
    }

    #[test]
    fn a_box_calls_its_block_with_the_power_and_its_values() {
        let mut block = parse("FB_Pump", FB).new_block();
        block.inputs.insert("Speed".into(), "setpoint".into());
        block.inputs.insert("Name".into(), "'P1'".into());
        block.inputs.insert("Log".into(), "Buffer".into());
        block.outputs.insert("Hours".into(), "Done".into());
        let (code, after) = block.statements(2, 0, "(Start)", &variables()).unwrap();
        assert_eq!(code, "ProcerionLdState_N3_Block(Run := (Start), Log := Buffer, Name := 'P1', Speed := Setpoint);\nDone := ProcerionLdState_N3_Block.Hours;\n");
        assert_eq!(after, "ProcerionLdState_N3_Block.Running");
        // EN and ENO, with a declared instance.
        block.power_in.clear();
        block.power_out.clear();
        block.instance = "Pump1".into();
        let (code, after) = block.statements(2, 0, "(Start)", &variables()).unwrap();
        assert!(
            code.starts_with("IF (Start) THEN\n    Pump1(Log := Buffer"),
            "{code}"
        );
        assert!(
            code.ends_with("    Done := Pump1.Hours;\nEND_IF;\n"),
            "{code}"
        );
        assert_eq!(after, "(Start)");
    }

    #[test]
    fn a_box_with_wrong_values_or_instance_does_not_build() {
        let mut block = parse("FB_Pump", FB).new_block();
        block.inputs.insert("Speed".into(), "Nowhere".into());
        assert!(block.check(&variables()).unwrap_err().contains("Nowhere"));
        block.inputs.insert("Speed".into(), "75.5".into());
        assert!(block.check(&variables()).is_ok());
        block.inputs.insert("Run".into(), "TRUE".into());
        assert!(block
            .check(&variables())
            .unwrap_err()
            .contains("power goes to Run"));
        block.inputs.remove("Run");
        block.instance = "Other".into();
        assert!(block.check(&variables()).unwrap_err().contains("is TON"));
        block.instance = "Missing".into();
        assert!(block
            .check(&variables())
            .unwrap_err()
            .contains("not declared"));
        block.instance.clear();
        block.outputs.insert("Hours".into(), "T#5s".into());
        assert!(block
            .check(&variables())
            .unwrap_err()
            .contains("declared variable"));
    }

    #[test]
    fn the_box_lists_its_values_and_names_its_variables() {
        let mut block = parse("FB_Pump", FB).new_block();
        block.inputs.insert("Speed".into(), "Recipe.Speed".into());
        block.inputs.insert("Name".into(), "'P1'".into());
        block.outputs.insert("Hours".into(), "Done".into());
        block.instance = "Pump1".into();
        assert_eq!(block.variables(), ["Recipe", "Done", "Pump1"]);
        assert_eq!(
            block.lines(Some(&parse("FB_Pump", FB))),
            [
                (
                    "Speed: Recipe.Speed".to_owned(),
                    Some("Recipe.Speed".to_owned())
                ),
                ("Name: 'P1'".to_owned(), None),
                ("Hours → Done".to_owned(), Some("Done".to_owned()))
            ]
        );
    }
}
