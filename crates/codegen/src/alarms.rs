//! The Structured Text of the alarm configuration (moved from Studio's alarm_config in Studio
//! 0.999.262): per alarm the variables `Alarm_<Name>_Active/_Unacked/_Ack/_Count/_Raw` (and
//! `_Timer` with a delay), and the totals `Alarms_Active/_Unacked/_Highest/_AckAll`. Studio
//! keeps the configuration itself, its checks and the editor.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0
use serde::{Deserialize, Serialize};

/// When an alarm is raised.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Condition {
    /// The BOOL is TRUE.
    #[default]
    On,
    /// The BOOL is FALSE.
    Off,
    /// The value is above the limit (back below limit − hysteresis to clear).
    Above,
    /// The value is below the limit (back above limit + hysteresis to clear).
    Below,
    /// An ST expression in the program's scope.
    Expression,
}

impl Condition {
    pub const ALL: [Self; 5] = [
        Self::On,
        Self::Off,
        Self::Above,
        Self::Below,
        Self::Expression,
    ];

    pub fn label(self) -> &'static str {
        procerion_i18n::tr(match self {
            Self::On => "Is TRUE",
            Self::Off => "Is FALSE",
            Self::Above => "Above limit",
            Self::Below => "Below limit",
            Self::Expression => "ST expression",
        })
    }

    /// Whether the condition compares with a limit.
    pub fn has_limit(self) -> bool {
        matches!(self, Self::Above | Self::Below)
    }
}

/// One alarm as the generator needs it; the caller has checked the names, paths and numbers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmCode {
    pub name: String,
    pub condition: Condition,
    /// The variable (as written in the program), or the expression.
    pub variable: String,
    /// A number or a variable (Above/Below).
    pub limit: String,
    /// A number ≥ 0 (Above/Below); empty: none.
    pub hysteresis: String,
    pub delay_ms: u32,
    /// The alarm stays unacknowledged until the operator acknowledges it.
    pub acknowledge: bool,
    /// What `Alarms_Highest` becomes while the alarm is active: 4 high … 1 info.
    pub rank: u8,
}

/// The name of an alarm's variable `part` (`Active`, `Unacked`, `Ack`, `Count`, `Raw`, `Timer`).
pub fn variable(alarm: &str, part: &str) -> String {
    format!("Alarm_{}_{part}", alarm.trim())
}

/// The declarations (`VAR`, one line per variable, `END_VAR`) and the statements of the alarms.
pub fn generate(alarms: &[AlarmCode]) -> (Vec<String>, Vec<String>) {
    let mut declarations = vec!["VAR".to_owned()];
    let mut code = vec!["(* Alarms from the alarm configuration (Procerion Studio). *)".to_owned()];
    code.push("Alarms_Active := 0; Alarms_Unacked := 0; Alarms_Highest := 0;".into());
    for alarm in alarms {
        let id = |part: &str| variable(&alarm.name, part);
        let (active, unacked, ack, count, raw) = (id("Active"), id("Unacked"), id("Ack"), id("Count"), id("Raw"));
        for (name, kind) in [
            (&active, "BOOL"),
            (&unacked, "BOOL"),
            (&ack, "BOOL"),
            (&count, "DINT"),
            (&raw, "BOOL"),
        ] {
            declarations.push(format!("    {name} : {kind};"));
        }
        let variable = alarm.variable.trim();
        let limit = alarm.limit.trim();
        let hysteresis = alarm.hysteresis.trim();
        let condition = match alarm.condition {
            Condition::On => format!("({variable})"),
            Condition::Off => format!("(NOT ({variable}))"),
            Condition::Expression => format!("({variable})"),
            Condition::Above if hysteresis.is_empty() => format!("({variable} > {limit})"),
            Condition::Below if hysteresis.is_empty() => format!("({variable} < {limit})"),
            Condition::Above => format!("(({variable} > {limit}) OR ({raw} AND ({variable} > ({limit}) - ({hysteresis}))))"),
            Condition::Below => format!("(({variable} < {limit}) OR ({raw} AND ({variable} < ({limit}) + ({hysteresis}))))"),
        };
        code.push(format!("{raw} := {condition};"));
        let on = if alarm.delay_ms > 0 {
            let timer = id("Timer");
            declarations.push(format!("    {timer} : TON;"));
            code.push(format!("{timer}(IN := {raw}, PT := T#{}ms);", alarm.delay_ms));
            format!("{timer}.Q")
        } else {
            raw.clone()
        };
        let raise = if alarm.acknowledge { format!("{unacked} := TRUE; ") } else { String::new() };
        code.push(format!("IF {on} AND NOT {active} THEN {raise}{count} := {count} + 1; END_IF;"));
        code.push(format!("{active} := {on};"));
        code.push(format!("IF {ack} OR Alarms_AckAll THEN {unacked} := FALSE; {ack} := FALSE; END_IF;"));
        let level = alarm.rank;
        code.push(format!("IF {active} THEN Alarms_Active := Alarms_Active + 1; IF Alarms_Highest < {level} THEN Alarms_Highest := {level}; END_IF; END_IF;"));
        code.push(format!("IF {unacked} THEN Alarms_Unacked := Alarms_Unacked + 1; END_IF;"));
    }
    code.push("Alarms_AckAll := FALSE;".into());
    for (name, kind) in [
        ("Alarms_Active", "DINT"),
        ("Alarms_Unacked", "DINT"),
        ("Alarms_Highest", "INT"),
        ("Alarms_AckAll", "BOOL"),
    ] {
        declarations.push(format!("    {name} : {kind};"));
    }
    declarations.push("END_VAR".into());
    (declarations, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delayed_alarm_with_hysteresis_has_a_timer_and_counts_into_the_totals() {
        let (declarations, code) = generate(&[AlarmCode {
            name: "HighTemp".into(),
            condition: Condition::Above,
            variable: "Temp".into(),
            limit: "80".into(),
            hysteresis: "2".into(),
            delay_ms: 5000,
            acknowledge: true,
            rank: 4,
        }]);
        assert!(declarations.contains(&"    Alarm_HighTemp_Timer : TON;".to_owned()));
        assert_eq!(declarations.last().unwrap(), "END_VAR");
        assert!(code.contains(&"Alarm_HighTemp_Raw := ((Temp > 80) OR (Alarm_HighTemp_Raw AND (Temp > (80) - (2))));".to_owned()));
        assert!(code.contains(&"Alarm_HighTemp_Timer(IN := Alarm_HighTemp_Raw, PT := T#5000ms);".to_owned()));
        assert!(code.iter().any(|line| line.contains("Alarms_Highest := 4;")));
        assert_eq!(code.last().unwrap(), "Alarms_AckAll := FALSE;");
    }
}
