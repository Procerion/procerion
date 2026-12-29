//! Commissioning (Studio 0.999.373): what is measured while a plant is set right, kept with the
//! PLC in the project. A sensor is checked against a reference instrument at one or more points
//! ([`Sensor`]), and the airflow of each valve of a system is set beside what it was designed for
//! ([`System`]). This module has the data and the arithmetic; `commissioning_ui.rs` has the panels
//! of the scope and `commissioning_report.rs` the report. Nothing here writes to the PLC.
use serde::{Deserialize, Serialize};

pub const MAX_SENSORS: usize = 200;
pub const MAX_SYSTEMS: usize = 50;
pub const MAX_OUTLETS: usize = 300;
pub const MAX_POINTS: usize = 30;
pub const MAX_EQUIPMENT: usize = 30;

/// Plain values come before the tables (TOML).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    /// How many seconds a reading is the mean of.
    pub average_s: f64,
    /// Who measured.
    pub by: String,
    pub notes: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub equipment: Vec<Equipment>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sensors: Vec<Sensor>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub systems: Vec<System>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            average_s: 10.,
            by: String::new(),
            notes: String::new(),
            equipment: Vec::new(),
            sensors: Vec::new(),
            systems: Vec::new(),
        }
    }
}

impl Plan {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Why a plan from a project file is refused.
    pub fn check(&self) -> Result<(), String> {
        let sound = |v: f64| v.is_finite();
        let ok = sound(self.average_s)
            && self.equipment.len() <= MAX_EQUIPMENT
            && self.sensors.len() <= MAX_SENSORS
            && self.systems.len() <= MAX_SYSTEMS
            && self.sensors.iter().all(|s| {
                s.points.len() <= MAX_POINTS
                    && [s.tolerance, s.uncertainty].into_iter().all(sound)
                    && s.range.is_none_or(|r| r.into_iter().all(sound))
                    && s.points
                        .iter()
                        .all(|p| sound(p.sensor) && sound(p.reference))
            })
            && self.systems.iter().all(|s| {
                s.outlets.len() <= MAX_OUTLETS
                    && [s.tolerance, s.total_tolerance, s.uncertainty]
                        .into_iter()
                        .all(sound)
                    && s.outlets.iter().all(|o| {
                        o.readings.len() <= MAX_POINTS
                            && sound(o.design)
                            && sound(o.k)
                            && o.readings.iter().all(|r| sound(r.flow))
                    })
            });
        if ok {
            Ok(())
        } else {
            Err("The commissioning in the project has too much in it, or values that are no numbers".into())
        }
    }
}

/// An instrument that was used, for the report.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Equipment {
    pub name: String,
    pub serial: String,
    /// When it was calibrated, as written.
    pub calibrated: String,
}

/// A sensor of the plant beside a reference.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sensor {
    pub name: String,
    /// The sensor's channel in the scope.
    pub channel: String,
    /// The reference's; empty: read off the instrument and typed.
    pub reference: String,
    pub unit: String,
    /// How far from the reference the sensor may be, in its unit.
    pub tolerance: f64,
    /// How far wrong the reference itself may be.
    pub uncertainty: f64,
    /// What the PLC scales the sensor to now, from its lowest to its highest signal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub range: Option<[f64; 2]>,
    pub note: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<Point>,
}

impl Default for Sensor {
    fn default() -> Self {
        Self {
            name: String::new(),
            channel: String::new(),
            reference: String::new(),
            unit: String::new(),
            tolerance: 0.5,
            uncertainty: 0.,
            range: None,
            note: String::new(),
            points: Vec::new(),
        }
    }
}

/// The sensor and the reference at the same time.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    /// The computer's local time when it was taken.
    pub at: String,
    pub sensor: f64,
    pub reference: f64,
    /// How many seconds they are the mean of.
    pub seconds: f64,
    /// The recording it was read from, when that was a file.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
}

impl Point {
    pub fn deviation(&self) -> f64 {
        self.sensor - self.reference
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Within,
    /// The uncertainty of the instrument reaches over the limit.
    Unsure,
    Outside,
}

/// Whether a deviation is within the tolerance when the instrument itself may be `uncertainty`
/// wrong: only what is within, or outside, whichever way the instrument is wrong is sure.
pub fn verdict(deviation: f64, tolerance: f64, uncertainty: f64) -> Verdict {
    let (d, u) = (deviation.abs(), uncertainty.abs());
    // What is written with decimals should not fall outside on the last bit.
    let slack = 1e-9 * (d + tolerance.abs() + 1.);
    if d + u <= tolerance + slack {
        Verdict::Within
    } else if d - u > tolerance + slack {
        Verdict::Outside
    } else {
        Verdict::Unsure
    }
}

/// `sensor * gain + offset` comes as near the reference as the points allow.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    pub gain: f64,
    pub offset: f64,
    /// The furthest any point is from the reference afterwards.
    pub left: f64,
    /// A gain was worked out, not an offset alone.
    pub line: bool,
    /// There are more points than the correction needs, so `left` says something about it.
    pub tested: bool,
}

/// A gain needs points this many tolerances apart: nearer, it says more about the noise.
pub const LINE_SPAN: f64 = 10.;

impl Sensor {
    /// The verdict on every point together: the worst one.
    pub fn verdict(&self) -> Option<Verdict> {
        let each = self
            .points
            .iter()
            .map(|p| verdict(p.deviation(), self.tolerance, self.uncertainty));
        each.max_by_key(|v| *v as u8)
    }

    /// How far apart the sensor's lowest and highest point are.
    pub fn span(&self) -> f64 {
        let of = |pick: fn(f64, f64) -> f64, start| {
            self.points.iter().map(|p| p.sensor).fold(start, pick)
        };
        if self.points.is_empty() {
            0.
        } else {
            of(f64::max, f64::NEG_INFINITY) - of(f64::min, f64::INFINITY)
        }
    }

    pub fn correction(&self) -> Option<Correction> {
        let n = self.points.len() as f64;
        if self.points.is_empty() {
            return None;
        }
        let mean = |of: fn(&Point) -> f64| self.points.iter().map(of).sum::<f64>() / n;
        let (sensor, reference) = (mean(|p| p.sensor), mean(|p| p.reference));
        let line =
            self.points.len() >= 2 && self.span() > 0. && self.span() >= LINE_SPAN * self.tolerance;
        let gain = if line {
            let both: f64 = self
                .points
                .iter()
                .map(|p| (p.sensor - sensor) * (p.reference - reference))
                .sum();
            let own: f64 = self
                .points
                .iter()
                .map(|p| (p.sensor - sensor).powi(2))
                .sum();
            both / own
        } else {
            1.
        };
        let offset = reference - gain * sensor;
        let left = self
            .points
            .iter()
            .map(|p| (p.sensor * gain + offset - p.reference).abs())
            .fold(0., f64::max);
        Some(Correction {
            gain,
            offset,
            left,
            line,
            tested: self.points.len() > if line { 2 } else { 1 },
        })
    }

    /// Why the correction should not be used, although there is one.
    pub fn doubt(&self, correction: &Correction) -> bool {
        !(0.5..=2.).contains(&correction.gain)
            || (correction.tested && correction.left > self.tolerance)
    }

    /// The range to scale the sensor to instead of [`Sensor::range`].
    pub fn new_range(&self, correction: &Correction) -> Option<[f64; 2]> {
        self.range
            .map(|r| r.map(|v| v * correction.gain + correction.offset))
    }

    /// The correction as a line of ST, to stand after the program has scaled the sensor.
    pub fn statement(&self, correction: &Correction) -> String {
        let name = if self.channel.is_empty() {
            &self.name
        } else {
            &self.channel
        };
        let name = name.rsplit('.').next().unwrap_or(name);
        let gain = if correction.line {
            format!(" * {}", real(correction.gain, 5))
        } else {
            String::new()
        };
        let sign = if correction.offset < 0. { '-' } else { '+' };
        format!(
            "{name} := {name}{gain} {sign} {};",
            real(correction.offset.abs(), decimals(self.tolerance) + 1)
        )
    }
}

/// A REAL literal.
fn real(value: f64, decimals: usize) -> String {
    format!("{value:.0$}", decimals.max(1))
}

/// The decimals that show a tenth of `step`: 0.5 → 2, 10 → 0.
pub fn decimals(step: f64) -> usize {
    if step.is_finite() && step > 0. {
        (1. - step.log10().floor()).clamp(0., 5.) as usize
    } else {
        2
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowUnit {
    #[default]
    CubicMetresPerHour,
    LitresPerSecond,
}

impl FlowUnit {
    pub const ALL: [Self; 2] = [Self::CubicMetresPerHour, Self::LitresPerSecond];
    pub fn text(self) -> &'static str {
        match self {
            Self::CubicMetresPerHour => "m³/h",
            Self::LitresPerSecond => "l/s",
        }
    }
    fn of(unit: &str) -> Option<Self> {
        let plain: String = unit
            .to_lowercase()
            .replace('³', "3")
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect();
        match plain.as_str() {
            "m3h" | "m3hr" | "m3t" | "cmh" => Some(Self::CubicMetresPerHour),
            "ls" | "lsec" => Some(Self::LitresPerSecond),
            _ => None,
        }
    }
    /// `flow` in this unit as `other`.
    pub fn to(self, other: Self, flow: f64) -> f64 {
        match (self, other) {
            (Self::CubicMetresPerHour, Self::LitresPerSecond) => flow / 3.6,
            (Self::LitresPerSecond, Self::CubicMetresPerHour) => flow * 3.6,
            _ => flow,
        }
    }
}

/// A channel's airflow in `unit`; one without a unit (a variable of the PLC) is taken to be in it
/// already. None: the channel measures something else.
pub fn flow_in(unit: FlowUnit, value: f64, given: &str) -> Option<f64> {
    if given.trim().is_empty() {
        return Some(value);
    }
    Some(FlowUnit::of(given)?.to(unit, value))
}

/// A channel's pressure in Pa, as [`flow_in`].
pub fn pascal(value: f64, given: &str) -> Option<f64> {
    Some(
        value
            * match given.trim() {
                "" | "Pa" => 1.,
                "hPa" | "mbar" => 100.,
                "kPa" => 1000.,
                "bar" => 100_000.,
                _ => return None,
            },
    )
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// The instrument gives the airflow (a flow hood, a vane, a VAV damper).
    #[default]
    Flow,
    /// The pressure over the valve and its k-factor: q = k · √Δp.
    Pressure,
}

/// The valves on one fan or branch.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct System {
    pub name: String,
    pub unit: FlowUnit,
    pub method: Method,
    /// The channel the instrument measures in; empty: typed.
    pub channel: String,
    /// How far each valve, and all of them together, may be from the design, in %.
    pub tolerance: f64,
    pub total_tolerance: f64,
    /// How far wrong the instrument may be, in % of what it shows.
    pub uncertainty: f64,
    pub note: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub outlets: Vec<Outlet>,
}

impl Default for System {
    fn default() -> Self {
        Self {
            name: String::new(),
            unit: FlowUnit::default(),
            method: Method::default(),
            channel: String::new(),
            tolerance: 10.,
            total_tolerance: 5.,
            uncertainty: 0.,
            note: String::new(),
            outlets: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outlet {
    pub name: String,
    pub room: String,
    pub design: f64,
    /// 0: not known.
    pub k: f64,
    /// How the valve or damper stands, as written.
    pub position: String,
    /// The first is what was found, the last what was left.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub readings: Vec<Reading>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub at: String,
    pub flow: f64,
    pub seconds: f64,
    /// The pressure and the k-factor the flow was worked out from; the k-factor often follows
    /// the valve's opening, so each reading keeps its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pressure: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub k: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
}

impl Outlet {
    pub fn found(&self) -> Option<&Reading> {
        self.readings.first()
    }
    pub fn left(&self) -> Option<&Reading> {
        self.readings.last()
    }
    /// Measured over designed; 1 is right.
    pub fn ratio(&self) -> Option<f64> {
        self.ratio_of(self.left()?)
    }
    pub fn ratio_of(&self, reading: &Reading) -> Option<f64> {
        (self.design > 0.).then(|| reading.flow / self.design)
    }
    /// Adds a reading. The first and the newest are always kept.
    pub fn take(&mut self, reading: Reading) {
        if self.readings.len() >= MAX_POINTS {
            self.readings.remove(1);
        }
        self.readings.push(reading);
    }
}

/// What to do next with a system.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Next {
    /// So many valves have no reading, or no design.
    Measure(usize),
    /// This valve gets the most beside its design: close it towards `aim`.
    Close {
        outlet: usize,
        aim: f64,
    },
    /// This valve alone gets too little, while the others are near each other: it is closed, or
    /// something in the duct is.
    Open(usize),
    /// The valves share the air as designed; the fan should go this many times as fast.
    Fan(f64),
    Done,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Balance {
    /// Of the valves that have both.
    pub design: f64,
    pub flow: f64,
    /// All the air over all of the design: what every valve would have if they shared as designed
    /// and the fan gave what it gives now.
    pub common: f64,
    /// The valve that gets least beside its design: it stays fully open.
    pub index: usize,
    pub total: Verdict,
    pub next: Next,
}

impl System {
    pub fn verdict(&self, outlet: &Outlet) -> Option<Verdict> {
        let ratio = outlet.ratio()?;
        Some(verdict(
            (ratio - 1.) * 100.,
            self.tolerance,
            self.uncertainty * ratio.abs(),
        ))
    }

    /// None before a valve with a design has been measured.
    pub fn balance(&self) -> Option<Balance> {
        let measured: Vec<(usize, f64)> = self
            .outlets
            .iter()
            .enumerate()
            .filter_map(|(n, o)| Some((n, o.ratio()?)))
            .collect();
        let (index, _) = *measured.iter().min_by(|a, b| a.1.total_cmp(&b.1))?;
        let (most, highest) = *measured.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let design: f64 = measured.iter().map(|(n, _)| self.outlets[*n].design).sum();
        let flow: f64 = measured
            .iter()
            .filter_map(|(n, _)| self.outlets[*n].left())
            .map(|r| r.flow)
            .sum();
        let common = flow / design;
        let limit = self.tolerance / 100.;
        let missing = self.outlets.len() - measured.len();
        let total = verdict(
            (common - 1.) * 100.,
            self.total_tolerance,
            self.uncertainty * common.abs(),
        );
        let right = measured.iter().all(|(_, r)| (r - 1.).abs() <= limit)
            && (common - 1.).abs() * 100. <= self.total_tolerance;
        let shared = common > 0.
            && measured
                .iter()
                .all(|(_, r)| (r / common - 1.).abs() <= limit);
        let next = if missing > 0 {
            Next::Measure(missing)
        } else if right {
            Next::Done
        } else if shared || highest <= common || common <= 0. {
            Next::Fan(if common > 0. { 1. / common } else { 1. })
        } else if highest / common - 1. <= limit {
            Next::Open(index)
        } else {
            Next::Close {
                outlet: most,
                aim: self.outlets[most].design * common,
            }
        };
        Some(Balance {
            design,
            flow,
            common,
            index,
            total,
            next,
        })
    }
}

/// Outlets from lines pasted from a spreadsheet: valve, room, design and, when there is one, the
/// k-factor, with a tab or `;` between them. A heading is skipped.
pub fn pasted(text: &str) -> Result<Vec<Outlet>, String> {
    let mut outlets = Vec::new();
    let mut wrong = Vec::new();
    for (n, line) in text
        .lines()
        .enumerate()
        .filter(|(_, l)| !l.trim().is_empty())
    {
        let cut = if line.contains('\t') { '\t' } else { ';' };
        let cells: Vec<&str> = line.split(cut).map(str::trim).collect();
        let at = |i: usize| cells.get(i).copied().unwrap_or("");
        match (number(at(2)), at(3)) {
            (Some(design), k)
                if !at(0).is_empty() && design >= 0. && (k.is_empty() || number(k).is_some()) =>
            {
                outlets.push(Outlet {
                    name: at(0).into(),
                    room: at(1).into(),
                    design,
                    k: number(k).unwrap_or(0.),
                    ..Default::default()
                })
            }
            // The heading of the table.
            _ if outlets.is_empty()
                && wrong.is_empty()
                && !at(2).is_empty()
                && !at(2).chars().any(|c| c.is_ascii_digit()) => {}
            _ => wrong.push((n + 1).to_string()),
        }
    }
    if !wrong.is_empty() {
        wrong.truncate(8);
        return Err(crate::i18n::format(
            "These lines have no valve, room and airflow: {}",
            &[&wrong.join(", ")],
        ));
    }
    if outlets.is_empty() {
        return Err(
            crate::i18n::tr("Paste at least one line with valve, room and airflow.").into(),
        );
    }
    Ok(outlets)
}

/// A number as people write it: `1 250`, `12,5`.
pub fn number(text: &str) -> Option<f64> {
    let plain: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    plain.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn sensor(points: &[(f64, f64)]) -> Sensor {
        Sensor {
            channel: "MainInstance.SupplyTemp".into(),
            tolerance: 0.5,
            points: points
                .iter()
                .map(|&(sensor, reference)| Point {
                    sensor,
                    reference,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    pub(crate) fn system(valves: &[(f64, f64)]) -> System {
        let outlet = |(n, &(design, flow)): (usize, &(f64, f64))| Outlet {
            name: format!("TV-{:02}", n + 1),
            design,
            readings: vec![Reading {
                flow,
                ..Default::default()
            }],
            ..Default::default()
        };
        System {
            outlets: valves.iter().enumerate().map(outlet).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn one_point_gives_an_offset_and_points_far_apart_a_line() {
        let one = sensor(&[(21.4, 20.6)]);
        let c = one.correction().unwrap();
        assert!(!c.line && !c.tested && c.gain == 1. && (c.offset + 0.8).abs() < 1e-9);
        assert_eq!(one.statement(&c), "SupplyTemp := SupplyTemp - 0.800;");
        // 4 K apart is too near for a gain with this tolerance.
        assert!(
            !sensor(&[(18., 18.2), (22., 22.6)])
                .correction()
                .unwrap()
                .line
        );
        // The sensor shows 1.02 · t + 0.3.
        let shown = |t: f64| (1.02 * t + 0.3, t);
        let mut three = sensor(&[shown(5.), shown(20.), shown(45.)]);
        three.range = Some([-50., 50.]);
        let c = three.correction().unwrap();
        assert!(c.line && c.tested && c.left < 1e-9 && !three.doubt(&c));
        assert!((c.gain - 1. / 1.02).abs() < 1e-9 && (c.offset + 0.3 / 1.02).abs() < 1e-9);
        let [low, high] = three.new_range(&c).unwrap();
        assert!((1.02 * low + 0.3 + 50.).abs() < 1e-9 && (1.02 * high + 0.3 - 50.).abs() < 1e-9);
        assert_eq!(
            three.statement(&c),
            "SupplyTemp := SupplyTemp * 0.98039 - 0.294;"
        );
        // No line goes through these: the sensor is not to be corrected but looked at.
        let bent = sensor(&[(0., 0.), (20., 25.), (40., 40.)]);
        assert!(bent.doubt(&bent.correction().unwrap()));
    }

    #[test]
    fn the_uncertainty_of_the_instrument_makes_a_verdict_unsure() {
        assert_eq!(verdict(0.3, 0.5, 0.2), Verdict::Within);
        assert_eq!(verdict(-0.4, 0.5, 0.2), Verdict::Unsure);
        assert_eq!(verdict(0.6, 0.5, 0.2), Verdict::Unsure);
        assert_eq!(verdict(-0.8, 0.5, 0.2), Verdict::Outside);
        let mut s = sensor(&[(20.1, 20.), (30.9, 30.)]);
        assert_eq!(s.verdict(), Some(Verdict::Outside));
        s.points.pop();
        assert_eq!(s.verdict(), Some(Verdict::Within));
    }

    #[test]
    fn a_system_is_led_from_the_valve_with_most_air_to_the_fan() {
        // 120 of 100, 150 of 200 and 90 of 100: 90 % together.
        let mut s = system(&[(100., 120.), (200., 150.), (100., 90.)]);
        let b = s.balance().unwrap();
        assert!((b.common - 0.9).abs() < 1e-9 && b.index == 1);
        assert_eq!(
            b.next,
            Next::Close {
                outlet: 0,
                aim: 90.
            }
        );
        // Shared as designed, the fan is what is left.
        for (outlet, flow) in s.outlets.iter_mut().zip([90., 180., 90.]) {
            outlet.take(Reading {
                flow,
                ..Default::default()
            });
        }
        let Next::Fan(times) = s.balance().unwrap().next else {
            panic!("the fan")
        };
        assert!((times - 1. / 0.9).abs() < 1e-9);
        for (outlet, flow) in s.outlets.iter_mut().zip([101., 198., 99.]) {
            outlet.take(Reading {
                flow,
                ..Default::default()
            });
        }
        let b = s.balance().unwrap();
        assert_eq!((b.next, b.total), (Next::Done, Verdict::Within));
        assert_eq!(s.outlets[0].found().unwrap().flow, 120.);
        s.outlets.push(Outlet {
            design: 50.,
            ..Default::default()
        });
        assert_eq!(s.balance().unwrap().next, Next::Measure(1));
        // One closed valve among many right ones: closing the others is no help.
        let mut many = [(100., 100.); 20];
        many[7].1 = 40.;
        assert_eq!(system(&many).balance().unwrap().next, Next::Open(7));
        // Nothing measured, no air and no design are no trouble.
        assert!(System::default().balance().is_none());
        assert_eq!(system(&[(100., 0.)]).balance().unwrap().next, Next::Fan(1.));
        assert!(system(&[(0., 10.)]).balance().is_none());
    }

    #[test]
    fn units_are_converted_and_others_refused() {
        assert_eq!(flow_in(FlowUnit::LitresPerSecond, 36., "m³/h"), Some(10.));
        assert_eq!(flow_in(FlowUnit::CubicMetresPerHour, 10., "l/s"), Some(36.));
        assert_eq!(flow_in(FlowUnit::CubicMetresPerHour, 10., ""), Some(10.));
        assert_eq!(flow_in(FlowUnit::CubicMetresPerHour, 10., "m/s"), None);
        assert_eq!((pascal(0.5, "hPa"), pascal(1., "°C")), (Some(50.), None));
    }

    #[test]
    fn a_list_is_pasted_from_a_spreadsheet() {
        let list = pasted(
            "Ventil\tRom\tLuftmengde\tk\nTV-01\tKontor 101\t1 250\t12,5\n\nTV-02\tGang\t80\n",
        )
        .unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!((list[0].design, list[0].k, list[1].k), (1250., 12.5, 0.));
        assert_eq!(pasted("TV-01;Kontor;90").unwrap()[0].room, "Kontor");
        assert!(pasted("TV-01;Kontor;90\nTV-02;Gang")
            .unwrap_err()
            .contains('2'));
        assert!(pasted("  ").is_err());
    }

    #[test]
    fn the_plan_goes_through_toml_and_the_first_reading_stays() {
        let mut plan = Plan {
            equipment: vec![Equipment {
                name: "Hood".into(),
                ..Default::default()
            }],
            sensors: vec![sensor(&[(1., 2.)])],
            systems: vec![system(&[(1., 1.)])],
            ..Default::default()
        };
        plan.sensors[0].range = Some([0., 100.]);
        plan.systems[0].outlets[0].readings[0].pressure = Some(20.);
        for n in 0..50 {
            plan.systems[0].outlets[0].take(Reading {
                flow: f64::from(n),
                ..Default::default()
            });
        }
        let readings = &plan.systems[0].outlets[0].readings;
        assert_eq!(
            (
                readings.len(),
                readings[0].flow,
                readings[MAX_POINTS - 1].flow
            ),
            (MAX_POINTS, 1., 49.)
        );
        let back: Plan = toml::from_str(&toml::to_string(&plan).unwrap()).unwrap();
        assert_eq!(back, plan);
        assert!(plan.check().is_ok() && !plan.is_default() && Plan::default().is_default());
        plan.sensors[0].tolerance = f64::NAN;
        assert!(plan.check().is_err());
    }
}
