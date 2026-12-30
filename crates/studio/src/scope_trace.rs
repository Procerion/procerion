//! Trace objects (Studio 0.999.192): a scope setup kept in the project under its PLC, as the
//! Trace object of CODESYS. It holds what to record (the channels with their math and limits,
//! the task, every how many runs and how many samples), the trigger and the view; the samples
//! themselves stay in `.pscope` files. Opening a trace sets the scope up; «Save to trace» writes
//! the scope's setup back.
use crate::scope::{Limits, ViewMode};
use crate::scope_math::Math;
use plc_runtime_client::scope::Edge;
use serde::{Deserialize, Serialize};

/// At most this many traces per PLC.
pub const MAX_TRACES: usize = 64;

/// A trace as the project keeps it. Plain values come before the tables (TOML).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub name: String,
    /// The task to record after; none: the bus cycle task.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    #[serde(default = "one")]
    pub every: u32,
    #[serde(default = "samples")]
    pub buffer: u32,
    /// The view: «time», «xy», «fft» or «spectrogram».
    #[serde(default = "time", skip_serializing_if = "is_time")]
    pub mode: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub channels: Vec<TraceChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<TraceTrigger>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<crate::scope::ScopeView>,
}

/// A channel of a trace: a variable of the program, or a math channel over those before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceChannel {
    pub path: String,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub visible: bool,
    /// The measuring instrument it comes from, and its unit (Studio 0.999.371). Before the
    /// tables: a channel with limits and a unit could not be saved until 0.999.379.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instrument: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub math: Option<Math>,
    #[serde(default, skip_serializing_if = "Limits::is_none")]
    pub limits: Limits,
    /// How the channel is shown (Studio 0.999.205).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<crate::scope_filter::Scale>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smoothing: Option<crate::scope_filter::Smoothing>,
}

/// The trigger of a trace, its channel by path.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceTrigger {
    pub channel: String,
    pub edge: Edge,
    pub level: f64,
    /// Percent of the window before the trigger.
    pub pre: u32,
    /// The window in samples.
    pub window: u32,
    /// One window, then the recording ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single: bool,
    /// On an overrun of the task instead of the channel (0.999.244).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub overrun: bool,
    /// A window also when nothing triggers for one (0.999.244).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto: bool,
}

fn one() -> u32 {
    1
}
fn samples() -> u32 {
    100_000
}
fn time() -> String {
    "time".into()
}
fn is_time(mode: &str) -> bool {
    mode == "time"
}
fn yes() -> bool {
    true
}
fn is_yes(value: &bool) -> bool {
    *value
}

/// The key a view is kept under.
pub fn mode_key(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Time => "time",
        ViewMode::Xy => "xy",
        ViewMode::Fft => "fft",
        ViewMode::Spectrogram => "spectrogram",
    }
}

/// The view of a key; an unknown one is the plot over time.
pub fn mode_of(key: &str) -> ViewMode {
    match key {
        "xy" => ViewMode::Xy,
        "fft" => ViewMode::Fft,
        "spectrogram" => ViewMode::Spectrogram,
        _ => ViewMode::Time,
    }
}

/// Whether `name` can be a new trace's name among `traces` (`except`: the one being renamed).
pub fn check_name(name: &str, traces: &[Trace], except: Option<usize>) -> Result<(), &'static str> {
    let name = name.trim();
    if name.is_empty() {
        return Err(crate::i18n::tr("Enter a name."));
    }
    if name.chars().count() > 64 || name.chars().any(char::is_control) {
        return Err(crate::i18n::tr(
            "A name has at most 64 characters and no control characters.",
        ));
    }
    if traces
        .iter()
        .enumerate()
        .any(|(i, t)| Some(i) != except && t.name.eq_ignore_ascii_case(name))
    {
        return Err(crate::i18n::tr("Another trace has that name."));
    }
    Ok(())
}

/// A free name «base», «base 2», … among `traces`.
pub fn free_name(base: &str, traces: &[Trace]) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            }
        })
        .find(|name| check_name(name, traces, None).is_ok())
        .unwrap_or_else(|| base.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_survives_toml_with_math_limits_trigger_and_view() {
        let trace = Trace {
            name: "Pump start".into(),
            task: Some("Fast".into()),
            every: 2,
            buffer: 5000,
            mode: "fft".into(),
            channels: vec![
                TraceChannel {
                    path: "MAININSTANCE.FLOW".into(),
                    kind: "REAL".into(),
                    visible: true,
                    math: None,
                    limits: Limits {
                        low: Some(0.),
                        high: Some(80.),
                    },
                    // 0.999.205: kept with the trace, in the project file.
                    scale: Some(crate::scope_filter::Scale {
                        raw_low: 0.,
                        raw_high: 32760.,
                        low: 0.,
                        high: 2000.,
                        unit: "ppm".into(),
                    }),
                    smoothing: Some(crate::scope_filter::Smoothing {
                        filter: crate::scope_filter::Filter::Median,
                        seconds: 2.5,
                        show_raw: false,
                    }),
                    instrument: Some("Meter".into()),
                    unit: "m³/h".into(),
                },
                TraceChannel {
                    path: "MAININSTANCE.RUN".into(),
                    kind: "BOOL".into(),
                    visible: false,
                    math: None,
                    limits: Limits::default(),
                    scale: None,
                    smoothing: None,
                    instrument: None,
                    unit: String::new(),
                },
                TraceChannel {
                    path: "rms(FLOW, 1)".into(),
                    kind: "LREAL".into(),
                    visible: true,
                    math: Some(Math {
                        a: String::new(),
                        op: crate::scope_math::MathOp::Expr,
                        b: String::new(),
                        gain: 1.,
                        offset: 0.,
                        expr: "rms(\"MAININSTANCE.FLOW\", 1)".into(),
                    }),
                    limits: Limits::default(),
                    scale: None,
                    smoothing: None,
                    instrument: None,
                    unit: String::new(),
                },
            ],
            trigger: Some(TraceTrigger {
                channel: "MAININSTANCE.RUN".into(),
                edge: Edge::Rising,
                level: 0.5,
                pre: 20,
                window: 1000,
                single: true,
                overrun: false,
                auto: true,
            }),
            view: Some(crate::scope::ScopeView {
                fft_bars: true,
                ..Default::default()
            }),
        };
        #[derive(Serialize, Deserialize)]
        struct Holder {
            traces: Vec<Trace>,
        }
        let text = toml::to_string(&Holder {
            traces: vec![trace.clone()],
        })
        .unwrap();
        let back: Holder = toml::from_str(&text).unwrap();
        assert_eq!(back.traces, vec![trace]);
        // The defaults are left out.
        let small: Trace = toml::from_str("name = \"A\"").unwrap();
        assert_eq!(
            (small.every, small.buffer, small.mode.as_str()),
            (1, 100_000, "time")
        );
        assert!(!toml::to_string(&small).unwrap().contains("mode"));
    }

    /// The black box is kept in the project file beside the traces (Studio 0.999.379: one with a
    /// task or a trigger could not be saved).
    #[test]
    fn a_black_box_with_a_task_and_a_trigger_survives_toml() {
        let config = plc_runtime_client::blackbox::BlackBoxConfig::parse(
            r#"{"format":1,"channels":[{"path":"A.X","type":"BOOL"}],"task":"Fast","every":2,"window":500,"pre":40,"trigger":{"channel":0,"edge":"rising"},"on_alarm":true}"#,
        )
        .unwrap();
        let text = toml::to_string(&config).unwrap();
        assert_eq!(
            toml::from_str::<plc_runtime_client::blackbox::BlackBoxConfig>(&text).unwrap(),
            config
        );
    }

    #[test]
    fn names_are_checked_and_free_names_found() {
        let traces = vec![Trace {
            name: "Trace".into(),
            task: None,
            every: 1,
            buffer: 10,
            mode: time(),
            channels: vec![],
            trigger: None,
            view: None,
        }];
        assert!(check_name("", &traces, None).is_err());
        assert!(check_name("trace", &traces, None).is_err());
        assert!(check_name("trace", &traces, Some(0)).is_ok());
        assert!(check_name("a\nb", &traces, None).is_err());
        assert_eq!(free_name("Trace", &traces), "Trace 2");
        assert_eq!(free_name("Other", &traces), "Other");
        for mode in [
            ViewMode::Time,
            ViewMode::Xy,
            ViewMode::Fft,
            ViewMode::Spectrogram,
        ] {
            assert_eq!(mode_of(mode_key(mode)), mode);
        }
    }
}
