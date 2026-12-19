//! A scope channel's scale and smoothing (Studio 0.999.205): how it is shown, not what the PLC
//! records. The scale turns the raw value into a unit between two points; the smoothing is a
//! centred median or mean over a window, or a first-order low-pass.

use serde::{Deserialize, Serialize};

/// At most this many samples in a window.
pub const MAX_WINDOW: usize = 100_001;
/// At most this long a window or time constant, in seconds.
pub const MAX_SECONDS: f64 = 3600.;

/// Two points of a straight line: `raw_low` is shown as `low`, `raw_high` as `high`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub raw_low: f64,
    pub raw_high: f64,
    pub low: f64,
    pub high: f64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
}

impl Default for Scale {
    /// The usual range of an analog input module, as it is, for the user to change.
    fn default() -> Self {
        Self {
            raw_low: 0.,
            raw_high: 32767.,
            low: 0.,
            high: 32767.,
            unit: String::new(),
        }
    }
}

impl Scale {
    pub fn valid(&self) -> bool {
        [self.raw_low, self.raw_high, self.low, self.high]
            .iter()
            .all(|v| v.is_finite())
            && self.raw_high != self.raw_low
    }

    pub fn apply(&self, raw: f64) -> f64 {
        self.low + (raw - self.raw_low) * (self.high - self.low) / (self.raw_high - self.raw_low)
    }

    /// The raw value shown as `value` (for a trigger level the PLC compares with raw values).
    pub fn inverse(&self, value: f64) -> f64 {
        if self.high == self.low {
            return f64::NAN;
        }
        self.raw_low + (value - self.low) * (self.raw_high - self.raw_low) / (self.high - self.low)
    }

    /// A unit only when the text is short and on one line.
    pub fn clean_unit(text: &str) -> String {
        text.chars()
            .filter(|c| !c.is_control())
            .take(16)
            .collect::<String>()
            .trim()
            .to_owned()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    /// The middle value of the window: removes short spikes and dips, keeps steps sharp.
    #[default]
    Median,
    /// The mean of the window.
    Mean,
    /// A first-order low-pass with `seconds` as its time constant; follows only what came before.
    Lowpass,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::Median, Filter::Mean, Filter::Lowpass];

    pub fn label(self) -> &'static str {
        match self {
            Filter::Median => "Median",
            Filter::Mean => "Moving average",
            Filter::Lowpass => "Low-pass",
        }
    }

    /// Whether a sample depends on the ones after it (the window is centred).
    pub fn centred(self) -> bool {
        self != Filter::Lowpass
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Smoothing {
    pub filter: Filter,
    /// The window (median, mean) or the time constant (low-pass), in seconds.
    pub seconds: f64,
    /// The raw curve is drawn faintly behind the smoothed one.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub show_raw: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(v: &bool) -> bool {
    *v
}

impl Default for Smoothing {
    fn default() -> Self {
        Self {
            filter: Filter::Median,
            seconds: 1.,
            show_raw: true,
        }
    }
}

impl Smoothing {
    pub fn valid(&self) -> bool {
        self.seconds.is_finite() && self.seconds > 0. && self.seconds <= MAX_SECONDS
    }

    /// The window in samples for a sample period `dt` (odd, at least 1).
    pub fn window(&self, dt: f64) -> usize {
        if !(dt.is_finite() && dt > 0.) {
            return 1;
        }
        (((self.seconds / dt).round() as usize).clamp(1, MAX_WINDOW)) | 1
    }

    /// How many samples before a new one a centred window reaches back, and so must be worked
    /// out again when samples come.
    pub fn reach(&self, dt: f64) -> usize {
        if self.filter.centred() {
            self.window(dt) / 2
        } else {
            0
        }
    }
}

/// The smoothed values of rows `from..` of `values` (sampled at `times`, seconds), the earlier
/// rows serving as the window's past. `previous` is the low-pass's output before `from` (NaN:
/// start from the first value). A row without a value stays without one; the windows leave out
/// the rows without values.
pub fn smooth(
    smoothing: &Smoothing,
    dt: f64,
    times: &[f64],
    values: &[f64],
    from: usize,
    previous: f64,
) -> Vec<f64> {
    let from = from.min(values.len());
    match smoothing.filter {
        Filter::Lowpass => {
            let mut y = previous;
            (from..values.len())
                .map(|i| {
                    let x = values[i];
                    if !x.is_finite() {
                        return f64::NAN;
                    }
                    let step = if i > 0 {
                        times
                            .get(i)
                            .zip(times.get(i - 1))
                            .map_or(dt, |(a, b)| a - b)
                    } else {
                        dt
                    };
                    y = if y.is_finite() && step.is_finite() && step > 0. {
                        y + (1. - (-step / smoothing.seconds).exp()) * (x - y)
                    } else {
                        x
                    };
                    y
                })
                .collect()
        }
        Filter::Median | Filter::Mean => {
            centred(smoothing.filter, smoothing.window(dt) / 2, values, from)
        }
    }
}

/// A centred median or mean over `half` rows each side, for rows `from..`.
fn centred(filter: Filter, half: usize, values: &[f64], from: usize) -> Vec<f64> {
    let len = values.len();
    if from >= len {
        return Vec::new();
    }
    // The window of row `from`, then one row in and one out per step.
    let mut sorted: Vec<f64> = Vec::new();
    let mut sum = 0.;
    let add = |sorted: &mut Vec<f64>, sum: &mut f64, v: f64| {
        if v.is_finite() {
            let at = sorted.partition_point(|&x| x < v);
            sorted.insert(at, v);
            *sum += v;
        }
    };
    let take = |sorted: &mut Vec<f64>, sum: &mut f64, v: f64| {
        if v.is_finite() {
            let at = sorted.partition_point(|&x| x < v);
            if sorted.get(at) == Some(&v) {
                sorted.remove(at);
                *sum -= v;
            }
        }
    };
    let low = from.saturating_sub(half);
    let high = (from + half).min(len - 1);
    for &v in &values[low..=high] {
        add(&mut sorted, &mut sum, v);
    }
    let mut out = Vec::with_capacity(len - from);
    for i in from..len {
        if i > from {
            if let Some(gone) = (i - 1).checked_sub(half) {
                take(&mut sorted, &mut sum, values[gone]);
            }
            if let Some(&new) = values.get(i + half) {
                add(&mut sorted, &mut sum, new);
            }
        }
        out.push(if !values[i].is_finite() || sorted.is_empty() {
            f64::NAN
        } else {
            match filter {
                // The upper middle: always one of the samples, so a quantised input stays on its steps.
                Filter::Median => sorted[sorted.len() / 2],
                _ => {
                    // Summed again now and then, so rounding does not build up.
                    if i % 4096 == 0 {
                        sum = sorted.iter().sum();
                    }
                    sum / sorted.len() as f64
                }
            }
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(n: usize, dt: f64) -> Vec<f64> {
        (0..n).map(|i| i as f64 * dt).collect()
    }

    #[test]
    fn a_scale_is_a_straight_line_through_two_points_and_back() {
        let scale = Scale {
            raw_low: 0.,
            raw_high: 32760.,
            low: 0.,
            high: 2000.,
            unit: "ppm".into(),
        };
        assert!(scale.valid());
        assert!((scale.apply(14300.) - 873.016).abs() < 1e-3);
        assert!((scale.inverse(scale.apply(14300.)) - 14300.).abs() < 1e-9);
        assert!(!Scale {
            raw_high: 0.,
            ..scale.clone()
        }
        .valid());
        assert_eq!(Scale::clean_unit(" m³/h\n"), "m³/h");
    }

    #[test]
    fn a_median_removes_short_dips_and_keeps_steps_sharp_and_on_time() {
        // 14296 with a dip of three samples, then a step to 14256 at row 50.
        let mut values: Vec<f64> = (0..100)
            .map(|i| if i < 50 { 14296. } else { 14256. })
            .collect();
        for v in &mut values[20..23] {
            *v = 14256.;
        }
        let smoothing = Smoothing {
            filter: Filter::Median,
            seconds: 0.11,
            show_raw: true,
        };
        assert_eq!(smoothing.window(0.01), 11);
        let out = smooth(&smoothing, 0.01, &times(100, 0.01), &values, 0, f64::NAN);
        assert!(out[..50].iter().all(|&v| v == 14296.), "{out:?}");
        assert!(
            out[50..].iter().all(|&v| v == 14256.),
            "the step stays at row 50: {out:?}"
        );
        // A mean smears both.
        let mean = smooth(
            &Smoothing {
                filter: Filter::Mean,
                ..smoothing
            },
            0.01,
            &times(100, 0.01),
            &values,
            0,
            f64::NAN,
        );
        assert!(mean[21] < 14296. && mean[49] < 14296. && mean[50] > 14256.);
    }

    #[test]
    fn worked_out_in_parts_it_is_the_same_as_at_once() {
        let values: Vec<f64> = (0..500)
            .map(|i| ((i * 37) % 23) as f64 + if i % 50 < 3 { -40. } else { 0. })
            .collect();
        let t = times(500, 0.01);
        for filter in Filter::ALL {
            let smoothing = Smoothing {
                filter,
                seconds: 0.2,
                show_raw: true,
            };
            let whole = smooth(&smoothing, 0.01, &t, &values, 0, f64::NAN);
            // The first 300 as if they had come first, then the rest from where a centred window
            // reaches back (the low-pass from where it stopped).
            let first = smooth(&smoothing, 0.01, &t[..300], &values[..300], 0, f64::NAN);
            let from = 300 - smoothing.reach(0.01);
            let rest = smooth(&smoothing, 0.01, &t, &values, from, first[from - 1]);
            let joined: Vec<f64> = first[..from].iter().chain(&rest).copied().collect();
            for (a, b) in whole.iter().zip(&joined) {
                assert!((a - b).abs() < 1e-9, "{filter:?}: {a} {b}");
            }
        }
    }

    #[test]
    fn a_low_pass_follows_a_step_with_its_time_constant_and_gaps_stay_gaps() {
        let values: Vec<f64> = (0..400)
            .map(|i| {
                if i < 100 {
                    0.
                } else if i == 200 {
                    f64::NAN
                } else {
                    1.
                }
            })
            .collect();
        let out = smooth(
            &Smoothing {
                filter: Filter::Lowpass,
                seconds: 0.5,
                show_raw: true,
            },
            0.01,
            &times(400, 0.01),
            &values,
            0,
            f64::NAN,
        );
        assert_eq!(out[99], 0.);
        // One time constant after the step: 1 − 1/e.
        assert!(
            (out[149] - (1. - (-1_f64).exp())).abs() < 0.01,
            "{}",
            out[149]
        );
        assert!(out[200].is_nan() && out[201] > out[199]);
        let median = smooth(
            &Smoothing::default(),
            0.01,
            &times(400, 0.01),
            &values,
            0,
            f64::NAN,
        );
        assert!(median[200].is_nan() && median[201] == 1.);
    }

    #[test]
    fn the_window_follows_the_sample_period() {
        let smoothing = Smoothing {
            seconds: 5.,
            ..Smoothing::default()
        };
        assert_eq!(smoothing.window(0.01), 501);
        assert_eq!(smoothing.reach(0.01), 250);
        assert_eq!(
            Smoothing {
                filter: Filter::Lowpass,
                ..smoothing
            }
            .reach(0.01),
            0
        );
        assert_eq!(
            Smoothing {
                seconds: 1e9,
                ..smoothing
            }
            .window(1e-6),
            MAX_WINDOW
        );
        assert!(!Smoothing {
            seconds: 0.,
            ..smoothing
        }
        .valid());
    }
}
