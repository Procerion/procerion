//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 (moved from Studio in Studio 0.999.260)
use crate::fbd_types::SignalType;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlockKind {
    Execute,
    UserFb,
    BoolToInt,
    IntToBool,
    IntToReal,
    RealToInt,
    IntToDint,
    DintToInt,
    DintToReal,
    RealToDint,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Abs,
    Sqrt,
    Min,
    Max,
    Limit,
    Sel,
    Mux,
    Input,
    And,
    Or,
    Not,
    Output,
    Xor,
    Nand,
    Nor,
    Sr,
    Rs,
    Rising,
    Falling,
    Ton,
    Tof,
    Tp,
    Ctu,
    Ctd,
    Ctud,
    /// Jump to the network with the label in `Block::target` when the input is TRUE.
    Jump,
    /// Skip the rest of the program when the input is TRUE.
    Return,
}
impl BlockKind {
    pub fn conversion_types(
        self,
    ) -> Option<(crate::fbd_types::SignalType, crate::fbd_types::SignalType)> {
        use crate::fbd_types::SignalType;
        match self {
            Self::BoolToInt => Some((SignalType::Bool, SignalType::Int)),
            Self::IntToBool => Some((SignalType::Int, SignalType::Bool)),
            Self::IntToReal => Some((SignalType::Int, SignalType::Real)),
            Self::RealToInt => Some((SignalType::Real, SignalType::Int)),
            Self::IntToDint => Some((SignalType::Int, SignalType::Dint)),
            Self::DintToInt => Some((SignalType::Dint, SignalType::Int)),
            Self::DintToReal => Some((SignalType::Dint, SignalType::Real)),
            Self::RealToDint => Some((SignalType::Real, SignalType::Dint)),
            _ => None,
        }
    }
    pub fn numeric_types(self) -> &'static [SignalType] {
        if self == Self::Sqrt {
            &[SignalType::Real]
        } else if self == Self::Mod {
            &[SignalType::Int, SignalType::Dint]
        } else if matches!(self, Self::Sel | Self::Mux) {
            &[
                SignalType::Bool,
                SignalType::Int,
                SignalType::Dint,
                SignalType::Real,
                SignalType::Time,
            ]
        } else if self.comparison() || matches!(self, Self::Min | Self::Max | Self::Limit) {
            &[SignalType::Int, SignalType::Dint, SignalType::Real, SignalType::Time]
        } else if self.numeric_operation() {
            &[SignalType::Int, SignalType::Dint, SignalType::Real]
        } else {
            &[]
        }
    }
    pub fn numeric_operation(self) -> bool {
        matches!(
            self,
            Self::Add
                | Self::Sub
                | Self::Mul
                | Self::Div
                | Self::Mod
                | Self::Min
                | Self::Max
                | Self::Limit
                | Self::Abs
                | Self::Sqrt
        ) || self.comparison()
    }
    pub fn comparison(self) -> bool {
        matches!(
            self,
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge
        )
    }
    pub fn replacement_options(self) -> &'static [Self] {
        match self {
            Self::And | Self::Or | Self::Xor | Self::Nand | Self::Nor | Self::Not => &[
                Self::And,
                Self::Or,
                Self::Xor,
                Self::Nand,
                Self::Nor,
                Self::Not,
            ],
            Self::Ton | Self::Tof | Self::Tp => &[Self::Ton, Self::Tof, Self::Tp],
            Self::Ctu | Self::Ctd => &[Self::Ctu, Self::Ctd],
            Self::Ctud => &[],
            Self::Sr | Self::Rs => &[Self::Sr, Self::Rs],
            Self::Rising | Self::Falling => &[Self::Rising, Self::Falling],
            Self::Limit | Self::Sel | Self::Mux | Self::Abs | Self::Sqrt => &[],
            Self::Min | Self::Max => &[Self::Min, Self::Max],
            Self::Add | Self::Sub | Self::Mul | Self::Div | Self::Mod => {
                &[Self::Add, Self::Sub, Self::Mul, Self::Div, Self::Mod]
            }
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge => {
                &[Self::Eq, Self::Ne, Self::Lt, Self::Le, Self::Gt, Self::Ge]
            }
            Self::Input
            | Self::Output
            | Self::BoolToInt
            | Self::IntToBool
            | Self::IntToReal
            | Self::RealToInt
            | Self::IntToDint
            | Self::DintToReal
            | Self::RealToDint
            | Self::DintToInt
            | Self::UserFb
            | Self::Execute => &[],
            Self::Jump | Self::Return => &[Self::Jump, Self::Return],
        }
    }
    /// A block with no output: it writes a variable or changes the program flow.
    pub fn sink(self) -> bool {
        matches!(self, Self::Output | Self::Jump | Self::Return)
    }
    /// Changes the program flow (IEC 61131-3 table 75).
    pub fn flow(self) -> bool {
        matches!(self, Self::Jump | Self::Return)
    }
    /// Can have EN/ENO (IEC 61131-3 table 18): every function and function block. Variables,
    /// jumps and returns cannot, and the ST block has its own.
    pub fn takes_en_eno(self) -> bool {
        !matches!(self, Self::Input | Self::Output | Self::Jump | Self::Return | Self::Execute)
    }
    pub fn variable_inputs(self) -> bool {
        matches!(
            self,
            Self::And
                | Self::Or
                | Self::Xor
                | Self::Nand
                | Self::Nor
                | Self::Add
                | Self::Mul
                | Self::Min
                | Self::Max
                | Self::Mux
        )
    }
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Eq => "=",
            Self::Ne => "<>",
            Self::Lt => "<",
            Self::Le => "<=",
            Self::Gt => ">",
            Self::Ge => ">=",
            Self::Add => "+",
            Self::Sub => "-",
            Self::Mul => "*",
            Self::Div => "/",
            Self::And | Self::Nand => "&",
            Self::Or | Self::Nor => "≥1",
            Self::Xor => "=1",
            Self::Not => "1",
            Self::Rising => "↑",
            Self::Falling => "↓",
            // A short pictogram: the block runs ST code.
            Self::Execute => "ST",
            Self::Jump => ">>",
            Self::Return => "RET",
            _ => self.label(),
        }
    }
    pub fn input_name(self, pin: usize) -> &'static str {
        if self.comparison() {
            return if pin == 0 { "IN1" } else { "IN2" };
        }
        match self {
            Self::Sel => match pin {
                0 => "G",
                1 => "IN0",
                _ => "IN1",
            },
            Self::Limit => match pin {
                0 => "MN",
                1 => "IN",
                _ => "MX",
            },
            Self::Execute => "EN",
            Self::Sr => {
                if pin == 0 {
                    "S1"
                } else {
                    "R"
                }
            }
            Self::Rs => {
                if pin == 0 {
                    "S"
                } else {
                    "R1"
                }
            }
            Self::Rising | Self::Falling => "CLK",
            Self::Ton | Self::Tof | Self::Tp => if pin==1 {"PT"}else{"IN"},
            Self::Ctud => match pin {0=>"CU",1=>"CD",2=>"R",3=>"LD",_=>"PV"},
            Self::Ctu => {
                if pin == 2 {
                    "PV"
                } else if pin == 0 {
                    "CU"
                } else {
                    "R"
                }
            }
            Self::Ctd => {
                if pin == 2 {
                    "PV"
                } else if pin == 0 {
                    "CD"
                } else {
                    "LD"
                }
            }
            Self::And
            | Self::Or
            | Self::Xor
            | Self::Nand
            | Self::Nor
            | Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div => {
                if pin == 0 {
                    "IN1"
                } else {
                    "IN2"
                }
            }
            _ => "IN",
        }
    }
    pub fn output_name(self) -> &'static str {
        match self {
            Self::Ctud => "QU",
            Self::Execute => "ENO",
            Self::Sr | Self::Rs => "Q1",
            Self::Ton
            | Self::Tof
            | Self::Tp
            | Self::Ctu
            | Self::Ctd
            | Self::Rising
            | Self::Falling => "Q",
            _ => "OUT",
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Execute => "execute",
            Self::UserFb => "user_fb",
            Self::BoolToInt => "bool_to_int",
            Self::IntToBool => "int_to_bool",
            Self::IntToReal => "int_to_real",
            Self::RealToInt => "real_to_int",
            Self::IntToDint => "int_to_dint",
            Self::DintToInt => "dint_to_int",
            Self::DintToReal => "dint_to_real",
            Self::RealToDint => "real_to_dint",
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Le => "le",
            Self::Gt => "gt",
            Self::Ge => "ge",
            Self::Add => "add",
            Self::Sub => "sub",
            Self::Mul => "mul",
            Self::Div => "div",
            Self::Mod => "mod",
            Self::Abs => "abs",
            Self::Sqrt => "sqrt",
            Self::Min => "min",
            Self::Max => "max",
            Self::Limit => "limit",
            Self::Sel => "sel",
            Self::Mux => "mux",
            Self::Input => "input",
            Self::And => "and",
            Self::Or => "or",
            Self::Not => "not",
            Self::Output => "output",
            Self::Xor => "xor",
            Self::Nand => "nand",
            Self::Nor => "nor",
            Self::Sr => "sr",
            Self::Rs => "rs",
            Self::Rising => "r_trig",
            Self::Falling => "f_trig",
            Self::Ton => "ton",
            Self::Tof => "tof",
            Self::Tp => "tp",
            Self::Ctu => "ctu",
            Self::Ctd => "ctd",
            Self::Ctud => "ctud",
            Self::Jump => "jump",
            Self::Return => "return",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Execute => "Execute",
            Self::UserFb => "FB",
            Self::BoolToInt => "BOOL_TO_INT",
            Self::IntToBool => "INT_TO_BOOL",
            Self::IntToReal => "INT_TO_REAL",
            Self::RealToInt => "REAL_TO_INT",
            Self::IntToDint => "INT_TO_DINT",
            Self::DintToInt => "DINT_TO_INT",
            Self::DintToReal => "DINT_TO_REAL",
            Self::RealToDint => "REAL_TO_DINT",
            Self::Eq => "EQ",
            Self::Ne => "NE",
            Self::Lt => "LT",
            Self::Le => "LE",
            Self::Gt => "GT",
            Self::Ge => "GE",
            Self::Add => "ADD",
            Self::Sub => "SUB",
            Self::Mul => "MUL",
            Self::Div => "DIV",
            Self::Mod => "MOD",
            Self::Abs => "ABS",
            Self::Sqrt => "SQRT",
            Self::Min => "MIN",
            Self::Max => "MAX",
            Self::Limit => "LIMIT",
            Self::Sel => "SEL",
            Self::Mux => "MUX",
            Self::Input => "BOOL IN",
            Self::And => "AND",
            Self::Or => "OR",
            Self::Not => "NOT",
            Self::Output => "BOOL OUT",
            Self::Xor => "XOR",
            Self::Nand => "NAND",
            Self::Nor => "NOR",
            Self::Sr => "SR",
            Self::Rs => "RS",
            Self::Rising => "R_TRIG",
            Self::Falling => "F_TRIG",
            Self::Ton => "TON",
            Self::Tof => "TOF",
            Self::Tp => "TP",
            Self::Ctu => "CTU",
            Self::Ctd => "CTD",
            Self::Ctud => "CTUD",
            Self::Jump => "JMP",
            Self::Return => "RETURN",
        }
    }
    pub fn inputs(self) -> usize {
        match self {
            Self::Ctud => 4,
            Self::Input => 0,
            Self::Limit | Self::Sel | Self::Mux => 3,
            Self::Eq
            | Self::Ne
            | Self::Lt
            | Self::Le
            | Self::Gt
            | Self::Ge
            | Self::Add
            | Self::Sub
            | Self::Mul
            | Self::Div
            | Self::Mod
            | Self::Min
            | Self::Max
            | Self::And
            | Self::Or
            | Self::Xor
            | Self::Nand
            | Self::Nor
            | Self::Sr
            | Self::Rs
            | Self::Ctu
            | Self::Ctd => 2,
            _ => 1,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub execute_code: String,
    #[serde(default, skip_serializing_if = "crate::fbd_types::SignalType::is_bool")]
    pub signal_type: crate::fbd_types::SignalType,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub int_value: i16,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub numeric_value: String,
    pub id: u64,
    pub kind: BlockKind,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub comment: String,
    pub x: f32,
    pub y: f32,
    pub value: bool,
    #[serde(default = "default_delay")]
    pub delay_ms: u32,
    #[serde(default = "default_preset")]
    pub preset: u16,
    #[serde(default)]
    pub binding: String,
    #[serde(default = "default_inputs")]
    pub input_count: usize,
    /// The I/O module a project FB drives through `Inputs`/`Outputs` (`S8`, `R1_S3`).
    /// A plain value, so before the tables below (TOML).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub module: String,
    /// The label of the network a jump goes to. A plain value, so before the tables (TOML).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// EN and ENO pins (IEC 61131-3 table 18): EN is the last input and ENO the last output, so
    /// the other pins keep their numbers. FALSE on EN skips the block and gives FALSE on ENO.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub en_eno: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_fb: Option<crate::user_fb::Definition>,
    /// Port name → declared variable, for a project FB's variable-bound ports.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub port_bindings: std::collections::BTreeMap<String, String>,
    /// Input name → constant or declared variable, for an input without a wire.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub input_values: std::collections::BTreeMap<String, String>,
    /// Output name → declared variable the output is copied to.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub output_values: std::collections::BTreeMap<String, String>,
}
fn is_first_output(pin: &usize) -> bool {
    *pin == 0
}
pub fn default_inputs() -> usize {
    2
}
fn is_zero(value: &i16) -> bool {
    *value == 0
}
impl Block {
    pub fn timer_pt_pin(&self) -> Option<usize> {matches!(self.kind,BlockKind::Ton|BlockKind::Tof|BlockKind::Tp).then_some(1)}
    pub fn counter_pv_pin(&self) -> Option<usize> {match self.kind {BlockKind::Ctu|BlockKind::Ctd=>Some(2),BlockKind::Ctud=>Some(4),_=>None}}
    pub fn constant_literal(&self) -> Result<String, String> {
        use crate::fbd_types::SignalType;
        let text = self.numeric_value.trim();
        let fallback = self.int_value.to_string();
        let text = if text.is_empty() {
            fallback.as_str()
        } else {
            text
        };
        if text.len() > 128 {
            return Err(procerion_i18n::tr("Numeric constant is too long.").into());
        }
        match self.signal_type {
            SignalType::Bool => Ok(if self.value { "TRUE" } else { "FALSE" }.into()),
            SignalType::Int => Ok(self.int_value.to_string()),
            SignalType::Dint => text
                .parse::<i32>()
                .map(|value| value.to_string())
                .map_err(|_| procerion_i18n::tr("DINT requires a whole number from -2147483648 to 2147483647.").into()),
            SignalType::Time => text
                .parse::<u32>()
                .ok()
                .filter(|v| *v <= 86_400_000)
                .map(|v| format!("T#{v}ms"))
                .ok_or_else(|| {
                    procerion_i18n::tr("TIME constant requires whole milliseconds from 0 to 86400000.").into()
                }),
            SignalType::Real => {
                let value = text.parse::<f64>().map_err(|_| {
                    procerion_i18n::tr("REAL requires a decimal number (use a dot), optionally with an exponent.")
                        .to_string()
                })?;
                let real = value as f32;
                let significand = text.split(['e', 'E']).next().unwrap_or(text);
                let underflow =
                    value == 0. && significand.chars().any(|ch| matches!(ch, '1'..='9'));
                if underflow
                    || !value.is_finite()
                    || !real.is_finite()
                    || (value != 0. && real == 0.)
                {
                    return Err(procerion_i18n::tr("REAL constant is outside the finite 32-bit range.").into());
                }
                Ok(format!("{real:?}"))
            }
        }
    }

    /// The EN input, after the block's own inputs.
    pub fn en_pin(&self) -> Option<usize> {
        self.en_eno.then(|| self.inputs())
    }
    /// The ENO output, after the block's own outputs.
    pub fn eno_pin(&self) -> Option<usize> {
        self.en_eno.then(|| self.outputs())
    }
    /// Inputs to draw and wire, EN included.
    pub fn pin_inputs(&self) -> usize {
        self.inputs() + usize::from(self.en_eno)
    }
    /// Outputs to draw and wire, ENO included.
    pub fn pin_outputs(&self) -> usize {
        self.outputs() + usize::from(self.en_eno)
    }
    pub fn input_name(&self, pin: usize) -> String {
        if self.en_pin() == Some(pin) {
            return "EN".into();
        }
        if let Some(definition) = &self.user_fb {
            return definition
                .inputs
                .get(pin)
                .map_or("?".into(), |port| port.name.clone());
        }
        if self.kind == BlockKind::Mux {
            return if pin == 0 {
                "K".into()
            } else {
                format!("IN{}", pin - 1)
            };
        }
        if self.kind.variable_inputs() {
            format!("IN{}", pin + 1)
        } else {
            self.kind.input_name(pin).into()
        }
    }
    pub fn outputs(&self) -> usize {
        self.user_fb.as_ref().map_or(
            if self.kind==BlockKind::Ctud {3} else if matches!(
                self.kind,
                BlockKind::Ctu | BlockKind::Ctd | BlockKind::Ton | BlockKind::Tof | BlockKind::Tp
            ) {
                2
            } else {
                usize::from(!self.kind.sink())
            },
            |definition| definition.outputs().count(),
        )
    }
    #[doc(hidden)]
    pub fn output_name(&self) -> String {
        self.output_name_at(0)
    }
    pub fn output_name_at(&self, pin: usize) -> String {
        if self.eno_pin() == Some(pin) {
            return "ENO".into();
        }
        self.user_fb.as_ref().map_or_else(
            || {
                if self.kind==BlockKind::Ctud {
                    match pin {0=>"QU",1=>"QD",2=>"CV",_=>"?"}.into()
                } else if pin == 1 && matches!(self.kind, BlockKind::Ctu | BlockKind::Ctd) {
                    "CV".into()
                } else if pin == 1
                    && matches!(self.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp)
                {
                    "ET".into()
                } else {
                    self.kind.output_name().into()
                }
            },
            |definition| {
                definition
                    .output_at(pin)
                    .map_or("?".into(), |port| port.name.clone())
            },
        )
    }
    pub fn output_type_at(&self, pin: usize) -> Option<crate::fbd_types::SignalType> {
        if self.eno_pin() == Some(pin) {
            Some(SignalType::Bool)
        } else if let Some(definition) = &self.user_fb {
            definition.output_at(pin).map(|port| port.kind)
        } else if self.kind==BlockKind::Ctud {
            match pin {0|1=>Some(SignalType::Bool),2=>Some(SignalType::Int),_=>None}
        } else if pin == 1 && matches!(self.kind, BlockKind::Ctu | BlockKind::Ctd) {
            Some(crate::fbd_types::SignalType::Int)
        } else if pin == 1 && matches!(self.kind, BlockKind::Ton | BlockKind::Tof | BlockKind::Tp) {
            Some(crate::fbd_types::SignalType::Time)
        } else if pin == 0 {
            self.output_type()
        } else {
            None
        }
    }

    pub fn label(&self) -> String {
        match self.kind {
            BlockKind::UserFb => self
                .user_fb
                .as_ref()
                .map_or("FB".into(), |definition| definition.type_name.clone()),
            BlockKind::Input => format!("{} IN", self.signal_type.name()),
            BlockKind::Output => format!("{} OUT", self.signal_type.name()),
            kind if (kind.numeric_operation()
                || matches!(kind, BlockKind::Sel | BlockKind::Mux))
                && self.signal_type != crate::fbd_types::SignalType::Int =>
            {
                format!("{} · {}", kind.label(), self.signal_type.name())
            }
            _ => self.kind.label().into(),
        }
    }
    pub fn input_type(&self, pin: usize) -> Option<crate::fbd_types::SignalType> {
        if self.en_pin() == Some(pin) {return Some(SignalType::Bool);}
        if self.timer_pt_pin()==Some(pin) {return Some(SignalType::Time);}
        if self.counter_pv_pin()==Some(pin) {
            return Some(SignalType::Int);
        }
        if self.kind == BlockKind::UserFb {
            return self.user_fb.as_ref()?.inputs.get(pin).map(|port| port.kind);
        }
        if self.kind == BlockKind::Mux && pin == 0 {
            return Some(SignalType::Int);
        }
        if self.kind == BlockKind::Sel && pin == 0 {
            return Some(SignalType::Bool);
        }
        (pin < self.inputs()).then_some(self.signal_type)
    }
    pub fn output_type(&self) -> Option<crate::fbd_types::SignalType> {
        use crate::fbd_types::SignalType;
        match self.kind {
            BlockKind::UserFb => self
                .user_fb
                .as_ref()
                .map(|definition| definition.output.kind),
            BlockKind::Output => None,
            kind if kind.conversion_types().is_some() => {
                kind.conversion_types().map(|(_, target)| target)
            }
            kind if kind.comparison() || kind == BlockKind::IntToBool => Some(SignalType::Bool),
            _ => Some(self.signal_type),
        }
    }
    pub fn numeric_ports(&self) -> bool {
        matches!(
            self.kind,
            BlockKind::UserFb | BlockKind::Execute | BlockKind::Mux
        ) || !self.signal_type.is_bool()
            || self.output_type().is_some_and(|kind| !kind.is_bool())
    }
    pub fn binding_type(&self) -> Option<crate::fbd_types::SignalType> {
        match self.kind {
            BlockKind::Input => self.output_type(),
            BlockKind::Output => self.input_type(0),
            _ => None,
        }
    }
    /// Pins without a wire need a value; a project FB's inputs fall back to the FB's own
    /// initial values, as in CODESYS.
    pub fn input_required(&self, pin: usize) -> bool {
        pin < self.inputs()
            && self.kind != BlockKind::UserFb
            && self.counter_pv_pin() != Some(pin)
            && self.timer_pt_pin() != Some(pin)
            && self.input_value(pin).is_none()
    }
    /// Input and output blocks carry their variable in `binding` instead.
    pub fn has_pin_values(&self) -> bool {
        !matches!(self.kind, BlockKind::Input | BlockKind::Output)
    }
    pub fn input_value(&self, pin: usize) -> Option<&str> {
        if pin >= self.inputs() {
            return None;
        }
        self.input_values
            .get(&self.input_name(pin))
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
    }
    pub fn output_value(&self, pin: usize) -> Option<&str> {
        if pin >= self.outputs() {
            return None;
        }
        self.output_values
            .get(&self.output_name_at(pin))
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
    }
    /// Set or clear (empty text) the value on an input or output pin.
    pub fn set_pin_value(&mut self, output: bool, pin: usize, text: &str) {
        let (name, values) = if output {
            (self.output_name_at(pin), &mut self.output_values)
        } else {
            (self.input_name(pin), &mut self.input_values)
        };
        if text.trim().is_empty() {
            values.remove(&name);
        } else {
            values.insert(name, text.trim().into());
        }
    }
    /// Pin values whose port no longer exists (after an interface or input count change).
    pub fn stale_pin_values(&self) -> Vec<String> {
        let inputs: Vec<_> = (0..self.inputs()).map(|pin| self.input_name(pin)).collect();
        let outputs: Vec<_> = (0..self.outputs()).map(|pin| self.output_name_at(pin)).collect();
        self.input_values
            .keys()
            .filter(|name| !inputs.contains(name))
            .chain(self.output_values.keys().filter(|name| !outputs.contains(name)))
            .cloned()
            .collect()
    }
    pub fn inputs(&self) -> usize {
        if self.timer_pt_pin().is_some() {return 2;}
        if self.kind==BlockKind::Ctud {return 5;}
        if matches!(self.kind, BlockKind::Ctu | BlockKind::Ctd) {
            return 3;
        }
        if self.kind == BlockKind::UserFb {
            return self
                .user_fb
                .as_ref()
                .map_or(0, |definition| definition.inputs.len());
        }
        if self.kind == BlockKind::Mux {
            return self.input_count + 1;
        }
        if self.kind.variable_inputs() {
            self.input_count
        } else {
            self.kind.inputs()
        }
    }
    pub fn height(&self) -> f32 {
        120.0_f32.max(96. + self.pin_inputs().max(self.pin_outputs()).saturating_sub(1) as f32 * 24.)
    }
}
pub fn default_delay() -> u32 {
    1000
}
pub fn default_preset() -> u16 {
    10
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wire {
    pub from: u64,
    #[serde(default, skip_serializing_if = "is_first_output")]
    pub from_pin: usize,
    pub to: u64,
    pub pin: usize,
    #[serde(default)]
    pub feedback: bool,
    #[serde(default)]
    pub inverted: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub schema_version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocks: Vec<Block>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wires: Vec<Wire>,
}
impl Default for Graph {
    fn default() -> Self {
        Self {
            schema_version: 1,
            blocks: vec![
                Block {
                    execute_code: String::new(),
                    user_fb: None,
                    port_bindings: Default::default(),
                    input_values: Default::default(),
                    output_values: Default::default(),
                    module: String::new(),
                    target: String::new(),
                    en_eno: false,
                    signal_type: Default::default(),
                    int_value: 0,
                    numeric_value: String::new(),
                    id: 1,
                    kind: BlockKind::Input,
                    name: "Enable".into(),
                    x: 40.,
                    y: 70.,
                    value: false,
                    delay_ms: crate::fbd::default_delay(),
                    preset: crate::fbd::default_preset(),
                    binding: String::new(),
                    input_count: crate::fbd::default_inputs(),
                    comment: String::new(),
                },
                Block {
                    execute_code: String::new(),
                    user_fb: None,
                    port_bindings: Default::default(),
                    input_values: Default::default(),
                    output_values: Default::default(),
                    module: String::new(),
                    target: String::new(),
                    en_eno: false,
                    signal_type: Default::default(),
                    int_value: 0,
                    numeric_value: String::new(),
                    id: 2,
                    kind: BlockKind::Not,
                    name: "Invert".into(),
                    x: 280.,
                    y: 70.,
                    value: false,
                    delay_ms: crate::fbd::default_delay(),
                    preset: crate::fbd::default_preset(),
                    binding: String::new(),
                    input_count: crate::fbd::default_inputs(),
                    comment: String::new(),
                },
                Block {
                    execute_code: String::new(),
                    user_fb: None,
                    port_bindings: Default::default(),
                    input_values: Default::default(),
                    output_values: Default::default(),
                    module: String::new(),
                    target: String::new(),
                    en_eno: false,
                    signal_type: Default::default(),
                    int_value: 0,
                    numeric_value: String::new(),
                    id: 3,
                    kind: BlockKind::Output,
                    name: "Lamp".into(),
                    x: 520.,
                    y: 70.,
                    value: false,
                    delay_ms: crate::fbd::default_delay(),
                    preset: crate::fbd::default_preset(),
                    binding: String::new(),
                    input_count: crate::fbd::default_inputs(),
                    comment: String::new(),
                },
            ],
            wires: vec![
                Wire {
                    from_pin: 0,
                    from: 1,
                    to: 2,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                },
                Wire {
                    from_pin: 0,
                    from: 2,
                    to: 3,
                    pin: 0,
                    feedback: false,
                    inverted: false,
                },
            ],
        }
    }
}
impl Graph {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1 || self.blocks.len() > 512 || self.wires.len() > 1024 {
            return Err(procerion_i18n::tr("Ukjent skjema eller for stort diagram").into());
        }
        let mut ids = BTreeSet::new();
        for b in &self.blocks {
            if b.kind == BlockKind::UserFb {
                b.user_fb
                    .as_ref()
                    .ok_or(procerion_i18n::tr("Missing project FB interface."))?
                    .validate()?;
            } else if b.user_fb.is_some() {
                return Err(procerion_i18n::tr("Unexpected project FB interface.").into());
            }
            let valid_type = match b.kind {
                BlockKind::UserFb => true,
                BlockKind::Execute => b.signal_type.is_bool(),
                BlockKind::Input | BlockKind::Output => true,
                BlockKind::Sel | BlockKind::Mux => b.kind.numeric_types().contains(&b.signal_type),
                kind if kind.numeric_operation() => kind.numeric_types().contains(&b.signal_type),
                kind if kind.conversion_types().is_some() => {
                    Some(b.signal_type) == kind.conversion_types().map(|(source, _)| source)
                }
                _ => b.signal_type.is_bool(),
            };
            if !valid_type {
                return Err(procerion_i18n::tr("Unsupported signal type for this block.").into());
            }
            if b.id == 0
                || b.id == u64::MAX
                || !ids.insert(b.id)
                || b.name.trim().is_empty()
                || b.numeric_value.len() > 128
                || b.delay_ms > 86_400_000
                || b.preset > 32767
                || !(2..=16).contains(&b.input_count)
                || !b.x.is_finite()
                || !b.y.is_finite()
                || !(0. ..=4000.).contains(&b.x)
                || !(0. ..=3000.).contains(&b.y)
            {
                return Err(procerion_i18n::tr("Ugyldig blokk-ID, navn eller posisjon").into());
            }
            if b.en_eno && !b.kind.takes_en_eno() {
                return Err(procerion_i18n::tr("This block cannot have EN/ENO.").into());
            }
            let values = b.input_values.iter().chain(&b.output_values);
            if (!b.has_pin_values() && values.clone().next().is_some())
                || b.input_values.len() + b.output_values.len() > 256
                || (!b.module.is_empty() && (b.kind != BlockKind::UserFb || b.module.len() > 32))
                || values.clone().any(|(port, text)| {
                    port.len() > 64 || text.len() > crate::pin_values::MAX_LENGTH
                })
            {
                return Err(procerion_i18n::tr("Ugyldig pinneverdi").into());
            }
        }
        let mut inputs = BTreeSet::new();
        for w in &self.wires {
            let from = self
                .blocks
                .iter()
                .find(|b| b.id == w.from)
                .ok_or(procerion_i18n::tr("Kobling mangler kilde"))?;
            let to = self
                .blocks
                .iter()
                .find(|b| b.id == w.to)
                .ok_or(procerion_i18n::tr("Kobling mangler mål"))?;
            if from.output_type_at(w.from_pin).is_none()
                || to.input_type(w.pin).is_none()
                || !inputs.insert((w.to, w.pin))
            {
                return Err(procerion_i18n::tr("Ugyldig port eller flere kilder på samme inngang").into());
            }
            if to.input_value(w.pin).is_some() {
                return Err(procerion_i18n::format(
                    "Inngang {} har både kobling og verdi.",
                    &[&to.input_name(w.pin)],
                ));
            }
            crate::fbd_types::connection(
                from.output_type_at(w.from_pin).unwrap(),
                to.input_type(w.pin).unwrap(),
                w.inverted,
            )?;
        }
        self.evaluate_order(&BTreeMap::new()).map(|_| ())
    }
    pub fn evaluate(&self) -> Result<BTreeMap<u64, bool>, String> {
        self.evaluate_scan(&BTreeMap::new())
    }
    pub fn evaluate_scan(
        &self,
        previous: &BTreeMap<u64, bool>,
    ) -> Result<BTreeMap<u64, bool>, String> {
        if self.blocks.iter().any(|block| block.numeric_ports()) {
            return Err(procerion_i18n::tr("Numeric FBD preview is unavailable. Use runtime Watch.").into());
        }
        self.evaluate_order(previous)
    }
    fn evaluate_order(
        &self,
        previous: &BTreeMap<u64, bool>,
    ) -> Result<BTreeMap<u64, bool>, String> {
        // Kahn ordering avoids repeated graph scans for visually reversed chains.
        let blocks: BTreeMap<_, _> = self.blocks.iter().map(|b| (b.id, b)).collect();
        let mut dependencies: BTreeMap<u64, usize> =
            self.blocks.iter().map(|b| (b.id, 0)).collect();
        let mut outgoing: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        let mut incoming = BTreeMap::new();
        for wire in &self.wires {
            if !blocks.contains_key(&wire.from) {
                return Err(procerion_i18n::tr("Kobling mangler kilde").into());
            }
            if !wire.feedback {
                *dependencies
                    .get_mut(&wire.to)
                    .ok_or(procerion_i18n::tr("Kobling mangler mål"))? += 1;
                outgoing.entry(wire.from).or_default().push(wire.to);
            }
            incoming.insert(
                (wire.to, wire.pin),
                (wire.from, wire.feedback, wire.inverted),
            );
        }
        let mut ready: std::collections::VecDeque<_> = dependencies
            .iter()
            .filter(|(_, n)| **n == 0)
            .map(|(id, _)| *id)
            .collect();
        let mut values = BTreeMap::new();
        while let Some(id) = ready.pop_front() {
            let block = blocks[&id];
            let arg = |pin| {
                if !incoming.contains_key(&(id, pin)) {
                    // A constant on the pin; a variable reads FALSE in the preview.
                    return block.input_value(pin).is_some_and(|text| {
                        crate::pin_values::parse(crate::fbd_types::SignalType::Bool, text)
                            == Ok(crate::pin_values::Value::Literal("TRUE".into()))
                    });
                }
                incoming
                    .get(&(id, pin))
                    .is_some_and(|(from, feedback, inverted)| {
                        let value = if *feedback {
                            previous.get(from)
                        } else {
                            values.get(from)
                        }
                        .copied()
                        .unwrap_or(false);
                        value ^ *inverted
                    })
            };
            let value = match block.kind {
                BlockKind::UserFb | BlockKind::Execute | BlockKind::Mux | BlockKind::Jump | BlockKind::Return => false,
                BlockKind::BoolToInt
                | BlockKind::IntToBool
                | BlockKind::IntToReal
                | BlockKind::RealToInt
                | BlockKind::IntToDint
                | BlockKind::DintToReal
                | BlockKind::RealToDint
                | BlockKind::DintToInt => false,
                // Numeric values are never exposed by the BOOL-only preview.
                BlockKind::Eq
                | BlockKind::Ne
                | BlockKind::Lt
                | BlockKind::Le
                | BlockKind::Gt
                | BlockKind::Ge => false,
                BlockKind::Add
                | BlockKind::Sub
                | BlockKind::Mul
                | BlockKind::Div
                | BlockKind::Mod
                | BlockKind::Abs
                | BlockKind::Sqrt
                | BlockKind::Min
                | BlockKind::Max
                | BlockKind::Limit => false,
                BlockKind::Sel => {
                    if arg(0) {
                        arg(2)
                    } else {
                        arg(1)
                    }
                }
                BlockKind::Input => block.value,
                BlockKind::And => (0..block.inputs()).all(arg),
                BlockKind::Or => (0..block.inputs()).any(arg),
                BlockKind::Not => !arg(0),
                BlockKind::Output => arg(0),
                BlockKind::Xor => (0..block.inputs()).fold(false, |value, pin| value ^ arg(pin)),
                BlockKind::Nand => !(0..block.inputs()).all(arg),
                BlockKind::Nor => !(0..block.inputs()).any(arg),
                BlockKind::Sr => arg(0) || (block.value && !arg(1)),
                BlockKind::Rs => (block.value || arg(0)) && !arg(1),
                BlockKind::Rising => arg(0),
                BlockKind::Falling => false,
                BlockKind::Ton
                | BlockKind::Tof
                | BlockKind::Tp
                | BlockKind::Ctu
                | BlockKind::Ctd | BlockKind::Ctud => false,
            };
            // A block whose EN is FALSE does not run and keeps its value.
            let value = match block.en_pin() {
                Some(en) if incoming.contains_key(&(id, en)) && !arg(en) => previous.get(&id).copied().unwrap_or(false),
                _ => value,
            };
            values.insert(id, value);
            if let Some(targets) = outgoing.get(&id) {
                for target in targets {
                    let remaining = dependencies.get_mut(target).ok_or(procerion_i18n::tr("Kobling mangler mål"))?;
                    *remaining -= 1;
                    if *remaining == 0 {
                        ready.push_back(*target);
                    }
                }
            }
        }
        if values.len() == self.blocks.len() {
            Ok(values)
        } else {
            Err(procerion_i18n::tr("Cyclic connections must use previous-scan feedback").into())
        }
    }
    pub fn connect(&mut self, wire: Wire) -> Result<(), String> {
        let mut candidate = self.clone();
        candidate
            .wires
            .retain(|w| (w.to, w.pin) != (wire.to, wire.pin));
        // A wire replaces the value written on the pin.
        if let Some(block) = candidate.blocks.iter_mut().find(|b| b.id == wire.to) {
            block.set_pin_value(false, wire.pin, "");
        }
        candidate.wires.push(wire);
        candidate.validate()?;
        *self = candidate;
        Ok(())
    }
    /// A wire that fails only on its type, where one end is an IN or OUT block that can take
    /// the type of the other end: the block and its new type. The OUT block is preferred; an IN
    /// block follows only when it has no other wires.
    pub fn adoption(&self, wire: &Wire) -> Option<(u64, crate::fbd_types::SignalType)> {
        let from = self.blocks.iter().find(|b| b.id == wire.from)?;
        let to = self.blocks.iter().find(|b| b.id == wire.to)?;
        let source = from.output_type_at(wire.from_pin)?;
        let target = to.input_type(wire.pin)?;
        if source == target {
            return None;
        }
        if to.kind == BlockKind::Output {
            return Some((to.id, source));
        }
        let alone = !self
            .wires
            .iter()
            .any(|w| w.from == from.id && (w.to, w.pin) != (wire.to, wire.pin));
        (from.kind == BlockKind::Input && alone).then_some((from.id, target))
    }
    /// Gives an IN or OUT block another type: its variable and constant no longer fit.
    pub fn retype(&mut self, id: u64, kind: crate::fbd_types::SignalType) {
        if let Some(block) = self.blocks.iter_mut().find(|b| b.id == id) {
            block.signal_type = kind;
            block.binding.clear();
            block.value = false;
            block.int_value = 0;
            block.numeric_value.clear();
        }
    }
    pub fn remove(&mut self, id: u64) {
        self.blocks.retain(|b| b.id != id);
        self.wires.retain(|w| w.from != id && w.to != id);
    }
    pub fn collapse_not(&mut self, id: u64) -> Result<(), String> {
        if !self
            .blocks
            .iter()
            .any(|b| b.id == id && b.kind == BlockKind::Not)
        {
            return Err(procerion_i18n::tr("Select a NOT block").into());
        }
        let input = self
            .wires
            .iter()
            .find(|w| w.to == id && w.pin == 0)
            .ok_or(procerion_i18n::tr("NOT input is not connected"))?;
        let outputs: Vec<_> = self
            .wires
            .iter()
            .filter(|w| w.from == id)
            .cloned()
            .collect();
        if outputs.is_empty() {
            return Err(procerion_i18n::tr("NOT output is not connected").into());
        }
        if input.feedback || outputs.iter().any(|w| w.feedback) {
            return Err(procerion_i18n::tr("Conversion requires ordinary connections; feedback timing is preserved by keeping the block").into());
        }
        let source = input.from;
        let source_pin = input.from_pin;
        let inverted = input.inverted;
        let mut candidate = self.clone();
        candidate.remove(id);
        for mut wire in outputs {
            wire.from = source;
            wire.from_pin = source_pin;
            wire.inverted ^= !inverted;
            candidate.connect(wire)?;
        }
        *self = candidate;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_diagram_ports_have_explicit_bool_types_without_format_changes() {
        use crate::fbd_types::SignalType;
        let graph = super::Graph::default();
        let text = toml::to_string(&graph).unwrap();
        let restored: super::Graph = toml::from_str(&text).unwrap();
        assert_eq!(restored, graph);
        assert_eq!(graph.blocks[0].input_type(0), None);
        assert_eq!(graph.blocks[0].output_type(), Some(SignalType::Bool));
        assert_eq!(graph.blocks[1].input_type(0), Some(SignalType::Bool));
        assert_eq!(graph.blocks[1].input_type(1), None);
        assert_eq!(graph.blocks[2].output_type(), None);
        assert_eq!(graph.blocks[2].binding_type(), Some(SignalType::Bool));
        assert!(!text.contains("signal_type"));
        assert!(restored.validate().is_ok());
    }
    use super::*;
    #[test]
    fn roundtrip_preserves_wires_and_logic() {
        let graph = Graph::default();
        let loaded: Graph = toml::from_str(&toml::to_string_pretty(&graph).unwrap()).unwrap();
        loaded.validate().unwrap();
        assert!(loaded.evaluate().unwrap()[&3]);
        assert_eq!(loaded.wires, graph.wires);
    }
    #[test]
    fn cycle_is_rejected_without_losing_existing_connection() {
        let mut graph = Graph::default();
        let before = graph.wires.clone();
        assert!(graph
            .connect(Wire {
                from_pin: 0,
                from: 2,
                to: 2,
                pin: 0,
                feedback: false,
                inverted: false,
            })
            .is_err());
        assert_eq!(graph.wires, before);
    }
    #[test]
    fn invalid_ports_and_duplicate_drivers_are_rejected() {
        let mut graph = Graph::default();
        assert!(graph
            .connect(Wire {
                from_pin: 0,
                from: 3,
                to: 2,
                pin: 0,
                feedback: false,
                inverted: false,
            })
            .is_err());
        assert!(graph
            .connect(Wire {
                from_pin: 0,
                from: 1,
                to: 2,
                pin: 9,
                feedback: false,
                inverted: false,
            })
            .is_err());
        graph.wires.push(Wire {
            from_pin: 0,
            from: 1,
            to: 2,
            pin: 0,
            feedback: false,
            inverted: false,
        });
        assert!(graph.validate().is_err());
    }
    #[test]
    fn deleting_block_removes_attached_wires() {
        let mut graph = Graph::default();
        graph.remove(2);
        assert!(graph.wires.is_empty());
        graph.validate().unwrap();
    }
    #[test]
    fn evaluation_uses_topology_and_input_values_not_block_order() {
        let mut graph = Graph::default();
        graph.blocks[0].value = true;
        graph.blocks.reverse();
        graph.validate().unwrap();
        assert!(!graph.evaluate().unwrap()[&3]);
    }
    #[test]
    fn import_rejects_duplicate_ids_nonfinite_positions_and_missing_nodes() {
        let mut graph = Graph::default();
        graph.blocks[1].id = 1;
        assert!(graph.validate().is_err());
        graph = Graph::default();
        graph.blocks[0].x = f32::NAN;
        assert!(graph.validate().is_err());
        graph = Graph::default();
        graph.wires[0].from = 999;
        assert!(graph.validate().is_err());
    }
    #[test]
    fn typed_numeric_constants_cover_limits_and_reject_invalid_or_nonfinite_input() {
        use crate::fbd_types::SignalType;
        let mut block = Graph::default().blocks.remove(0);
        block.signal_type = SignalType::Dint;
        for value in ["-2147483648", "2147483647", " +42 "] {
            block.numeric_value = value.into();
            assert!(block.constant_literal().unwrap().parse::<i32>().is_ok());
        }
        for value in ["2147483648", "-2147483649", "1.5", "1; END_PROGRAM"] {
            block.numeric_value = value.into();
            assert!(block.constant_literal().is_err());
        }
        block.signal_type = SignalType::Real;
        for value in ["-1.25", "12.5", "1e-3", "3.4e38", "-0.0"] {
            block.numeric_value = value.into();
            assert!(block.constant_literal().unwrap().parse::<f32>().is_ok());
        }
        for value in ["NaN", "inf", "1e99", "1e-99", "1e-999", "12,5", "-", "TRUE"] {
            block.numeric_value = value.into();
            assert!(block.constant_literal().is_err(), "{value}");
        }
        block.numeric_value.clear();
        assert_eq!(block.constant_literal().unwrap(), "0.0");
    }
}
