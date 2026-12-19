//! Calculations for Procerion Scope (Studio 0.999.137): math channels from recorded ones, the
//! amplitude spectrum (FFT) of a stretch of samples, and (0.999.140) the mean, RMS, extremes and
//! frequency of each channel between the cursors.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MathOp {
    Add,
    Sub,
    Mul,
    Div,
    /// Only A: gain · A + offset.
    Scale,
    /// A formula of one's own (0.999.148, [`crate::scope_expr`]).
    Expr,
}

impl MathOp {
    pub const ALL: [MathOp; 6] = [MathOp::Sub, MathOp::Add, MathOp::Mul, MathOp::Div, MathOp::Scale, MathOp::Expr];

    pub fn symbol(self) -> &'static str {
        match self {
            MathOp::Add => "+",
            MathOp::Sub => "−",
            MathOp::Mul => "×",
            MathOp::Div => "÷",
            MathOp::Scale | MathOp::Expr => "",
        }
    }
}

/// A channel worked out from others: `gain · (A op B) + offset`, A and B named by path; or
/// (0.999.148) an expression over the channels before it, without gain and offset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Math {
    pub a: String,
    pub op: MathOp,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub b: String,
    #[serde(default = "one")]
    pub gain: f64,
    #[serde(default)]
    pub offset: f64,
    /// The expression of [`MathOp::Expr`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub expr: String,
}

fn one() -> f64 {
    1.
}

impl Math {
    /// The value from A's and B's; NaN when either is missing or the division has no answer.
    pub fn apply(&self, a: f64, b: f64) -> f64 {
        let value = match self.op {
            MathOp::Add => a + b,
            MathOp::Sub => a - b,
            MathOp::Mul => a * b,
            MathOp::Div if b != 0. => a / b,
            MathOp::Div => f64::NAN,
            MathOp::Scale | MathOp::Expr => a,
        };
        let value = self.gain * value + self.offset;
        if value.is_finite() { value } else { f64::NAN }
    }

    /// A name that says what it is, e.g. `MAIN.A − MAIN.B` or `2 · MAIN.A + 1`.
    pub fn label(&self) -> String {
        if self.op == MathOp::Expr {
            return self.expr.split_whitespace().collect::<Vec<_>>().join(" ");
        }
        let core = match self.op {
            MathOp::Scale => self.a.clone(),
            op => format!("{} {} {}", self.a, op.symbol(), self.b),
        };
        let scaled = if self.gain == 1. {
            core
        } else if self.op == MathOp::Scale {
            format!("{} · {core}", number(self.gain))
        } else {
            format!("{} · ({core})", number(self.gain))
        };
        if self.offset == 0. {
            scaled
        } else if self.offset < 0. {
            format!("{scaled} − {}", number(-self.offset))
        } else {
            format!("{scaled} + {}", number(self.offset))
        }
    }
}

fn number(value: f64) -> String {
    format!("{}", (value * 1e6).round() / 1e6)
}

/// An in-place radix-2 FFT; `re.len()` must be a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -std::f64::consts::TAU / len as f64;
        let (w_re, w_im) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut c_re, mut c_im) = (1., 0.);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let t_re = re[b] * c_re - im[b] * c_im;
                let t_im = re[b] * c_im + im[b] * c_re;
                re[b] = re[a] - t_re;
                im[b] = im[a] - t_im;
                re[a] += t_re;
                im[a] += t_im;
                let next = c_re * w_re - c_im * w_im;
                c_im = c_re * w_im + c_im * w_re;
                c_re = next;
            }
        }
        len <<= 1;
    }
}

/// At most this many samples go into a spectrum.
pub const MAX_FFT: usize = 65_536;

/// The single-sided amplitude spectrum of `values`, sampled every `dt` seconds: the newest
/// power of two of them (at most [`MAX_FFT`]), mean removed, through a Hann window. Gives
/// the bin width in Hz and an amplitude per bin from 0 Hz (a sine of amplitude 5 peaks near
/// 5). A missing value counts as the mean. None with fewer than 16 samples.
pub fn spectrum(values: &[f64], dt: f64) -> Option<(f64, Vec<f64>)> {
    if values.len() < 16 || dt <= 0. || !dt.is_finite() {
        return None;
    }
    let n = (values.len().min(MAX_FFT) + 1).next_power_of_two() / 2;
    let values = &values[values.len() - n..];
    let window = hann(n);
    Some((1. / (n as f64 * dt), amplitudes(values, &window)?))
}

/// A Hann window of `n` points.
fn hann(n: usize) -> Vec<f64> {
    (0..n).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos()).collect()
}

/// The single-sided amplitudes of `values` (as long as `window`, a power of two) through
/// the window, the mean removed; none without a value.
fn amplitudes(values: &[f64], window: &[f64]) -> Option<Vec<f64>> {
    let n = window.len();
    let gain: f64 = window.iter().sum();
    // The mean as the window weighs it, so 0 Hz is empty; a missing value counts as it.
    let (sum, weight) = values.iter().zip(window).filter(|(v, _)| v.is_finite()).fold((0., 0.), |(s, g), (v, w)| (s + v * w, g + w));
    if weight <= 0. {
        return None;
    }
    let mean = sum / weight;
    let mut re: Vec<f64> = values.iter().zip(window).map(|(v, w)| if v.is_finite() { (v - mean) * w } else { 0. }).collect();
    let mut im = vec![0.; n];
    fft(&mut re, &mut im);
    Some(
        (0..=n / 2)
            .map(|k| {
                let magnitude = (re[k] * re[k] + im[k] * im[k]).sqrt();
                if k == 0 || k == n / 2 { magnitude / gain } else { 2. * magnitude / gain }
            })
            .collect(),
    )
}

/// The spectrum over time (Studio 0.999.150): spectra of `size` samples each, overlapping by
/// half or spread wider so there are at most `columns` of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrogram {
    /// Bin width in Hz.
    pub df: f64,
    pub size: usize,
    /// Samples from one spectrum's start to the next.
    pub hop: usize,
    /// One per spectrum, oldest first: an amplitude per bin from 0 Hz; none (empty) where the
    /// samples had no value.
    pub columns: Vec<Vec<f64>>,
}

/// The spectrogram of `values` sampled every `dt` seconds; `size` is a power of two of at least
/// 16. None with fewer samples than one spectrum.
pub fn spectrogram(values: &[f64], dt: f64, size: usize, columns: usize) -> Option<Spectrogram> {
    if size < 16 || !size.is_power_of_two() || values.len() < size || dt <= 0. || !dt.is_finite() || columns == 0 {
        return None;
    }
    let room = values.len() - size;
    let hop = (size / 2).max(room.div_ceil(columns.max(2) - 1)).max(1);
    let window = hann(size);
    let columns = (0..=room / hop).map(|i| amplitudes(&values[i * hop..i * hop + size], &window).unwrap_or_default()).collect();
    Some(Spectrogram { df: 1. / (size as f64 * dt), size, hop, columns })
}

/// The bin with the highest amplitude above 0 Hz, and that amplitude.
pub fn peak(amplitudes: &[f64]) -> Option<(usize, f64)> {
    amplitudes.iter().copied().enumerate().skip(1).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// What a channel did over a stretch of samples (Studio 0.999.140): the cursors' readout.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stats {
    /// Samples with a value.
    pub samples: usize,
    pub mean: f64,
    /// The square root of the mean square, the mean included.
    pub rms: f64,
    /// The RMS around the mean (the standard deviation): what a sine of amplitude A gives as
    /// A/√2 whatever its offset.
    pub ac_rms: f64,
    pub min: f64,
    pub max: f64,
    /// Rising crossings of the mid level per second, from the first to the last; none with
    /// fewer than two.
    pub frequency: Option<f64>,
    /// A BOOL's share of samples that are TRUE, 0 to 1.
    pub high: Option<f64>,
}

/// The stats of `values` at `times` (seconds); missing values are left out. The frequency
/// counts rising crossings of the mean (a BOOL's 0.5) with a hysteresis of a tenth of the
/// span, so noise on a slow signal does not count; each crossing is placed between its two
/// samples. None without two values.
pub fn stats(times: &[f64], values: &[f64], boolean: bool) -> Option<Stats> {
    let (mut samples, mut sum, mut squares, mut min, mut max) = (0usize, 0., 0., f64::INFINITY, f64::NEG_INFINITY);
    for &v in values.iter().filter(|v| v.is_finite()) {
        samples += 1;
        sum += v;
        squares += v * v;
        min = min.min(v);
        max = max.max(v);
    }
    if samples < 2 {
        return None;
    }
    let mean = sum / samples as f64;
    let variance = values.iter().filter(|v| v.is_finite()).map(|v| (v - mean) * (v - mean)).sum::<f64>() / samples as f64;
    let level = if boolean { 0.5 } else { mean };
    let band = (max - min) * 0.1;
    let mut crossings: Vec<f64> = Vec::new();
    if max > min {
        // Armed below level − band; a crossing once above level + band, at the mid level.
        let (mut armed, mut below): (bool, Option<usize>) = (false, None);
        for (i, (&t, &v)) in times.iter().zip(values).enumerate() {
            if !v.is_finite() {
                continue;
            }
            if v < level {
                below = Some(i);
            }
            if v < level - band {
                armed = true;
            } else if armed && v > level + band {
                armed = false;
                if let Some(j) = below {
                    let (t0, v0) = (times[j], values[j]);
                    let (t1, v1) = times.get(j + 1).zip(values.get(j + 1)).map_or((t, v), |(a, b)| (*a, *b));
                    let at = if v1 != v0 && v1.is_finite() { t0 + (t1 - t0) * (level - v0) / (v1 - v0) } else { t1 };
                    crossings.push(at);
                }
            }
        }
    }
    let frequency = match (crossings.first(), crossings.last()) {
        (Some(first), Some(last)) if crossings.len() >= 2 && last > first => Some((crossings.len() - 1) as f64 / (last - first)),
        _ => None,
    };
    Some(Stats {
        samples,
        mean,
        rms: (squares / samples as f64).sqrt(),
        ac_rms: variance.sqrt(),
        min,
        max,
        frequency,
        high: boolean.then_some(mean),
    })
}

/// One harmonic of a voltage and a current (Studio 0.999.155): RMS values, the phase of the
/// voltage over the current in degrees (positive: the current lags), and the active and
/// reactive power it carries.
#[derive(Clone, Debug, PartialEq)]
pub struct Harmonic {
    pub order: usize,
    pub u: f64,
    pub i: f64,
    pub phase: f64,
    pub p: f64,
    pub q: f64,
}

/// The harmonics of a voltage and a current over whole periods of the voltage.
#[derive(Clone, Debug, PartialEq)]
pub struct Harmonics {
    /// Hz, from the voltage's crossings.
    pub fundamental: f64,
    pub periods: usize,
    pub samples: usize,
    /// From the fundamental up, to half a fundamental under half the sample rate.
    pub list: Vec<Harmonic>,
    /// The distortion of each: the RMS of the harmonics over the fundamental's.
    pub thd_u: f64,
    pub thd_i: f64,
}

/// What one phase carries in all (0.999.157): RMS voltage and current over its harmonics,
/// active and reactive power summed over them, apparent power and power factor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Totals {
    pub u: f64,
    pub i: f64,
    pub p: f64,
    pub q: f64,
    pub s: f64,
    pub pf: f64,
}

impl Harmonics {
    pub fn totals(&self) -> Totals {
        let rms = |of: fn(&Harmonic) -> f64| self.list.iter().map(|h| of(h) * of(h)).sum::<f64>().sqrt();
        let (u, i) = (rms(|h| h.u), rms(|h| h.i));
        let (p, q) = (self.list.iter().map(|h| h.p).sum(), self.list.iter().map(|h| h.q).sum());
        let s = u * i;
        Totals { u, i, p, q, s, pf: if s > 0. { p / s } else { f64::NAN } }
    }
}

/// The largest departure from the mean, over the mean (0.999.157): the unbalance of the
/// phases' RMS values; none when the mean is not above 0.
pub fn unbalance(values: &[f64]) -> f64 {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    if mean.is_nan() || mean <= 0. {
        return f64::NAN;
    }
    values.iter().map(|v| (v - mean).abs()).fold(0., f64::max) / mean
}

/// The rising crossings of the mean of `values` (every `dt` s), with a hysteresis of a tenth
/// of the span, each placed between its two samples; in seconds from the first sample.
pub fn crossings(values: &[f64], dt: f64) -> Vec<f64> {
    let mean = values.iter().sum::<f64>() / values.len() as f64;
    let (lo, hi) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
    let band = (hi - lo) * 0.1;
    let mut found = Vec::new();
    let mut armed = false;
    let mut below = None;
    for (n, v) in values.iter().enumerate() {
        if *v < mean {
            below = Some(n);
        }
        if *v < mean - band {
            armed = true;
        } else if armed && *v > mean + band {
            armed = false;
            // Between the last sample under the mean and the next.
            if let Some(b) = below {
                let (v0, v1) = (values[b], values[b + 1]);
                let part = if v1 != v0 { ((mean - v0) / (v1 - v0)).clamp(0., 1.) } else { 0. };
                found.push((b as f64 + part) * dt);
            }
        }
    }
    found
}

/// Power per harmonic of voltage `u` and current `i`, sampled together every `dt` seconds,
/// up to `orders`: the fundamental from the voltage's crossings, then a Fourier coefficient
/// at each multiple of it over the newest whole periods. None with a missing value, fewer
/// than two periods or fewer than 8 samples a period.
pub fn harmonics(u: &[f64], i: &[f64], dt: f64, orders: usize) -> Option<Harmonics> {
    let len = u.len().min(i.len());
    if len < 16 || dt <= 0. || !dt.is_finite() || u[..len].iter().chain(&i[..len]).any(|v| !v.is_finite()) {
        return None;
    }
    let (u, i) = (&u[len - len.min(MAX_FFT)..len], &i[len - len.min(MAX_FFT)..len]);
    let found = crossings(u, dt);
    if found.len() < 3 {
        return None;
    }
    let fundamental = (found.len() - 1) as f64 / (found[found.len() - 1] - found[0]);
    let per_period = 1. / (fundamental * dt);
    if per_period < 8. {
        return None;
    }
    let periods = ((u.len() - 1) as f64 / per_period).floor() as usize;
    let samples = ((periods as f64 * per_period).round() as usize).min(u.len());
    if periods < 2 {
        return None;
    }
    let (u, i) = (&u[u.len() - samples..], &i[i.len() - samples..]);
    // The coefficient at h times the fundamental: amplitude and angle, by a rotating phasor.
    let coefficient = |values: &[f64], h: usize| -> (f64, f64) {
        let step = -std::f64::consts::TAU * h as f64 * fundamental * dt;
        let (w_re, w_im) = (step.cos(), step.sin());
        let (mut c_re, mut c_im, mut re, mut im) = (1., 0., 0., 0.);
        for (n, v) in values.iter().enumerate() {
            re += v * c_re;
            im += v * c_im;
            let next = c_re * w_re - c_im * w_im;
            c_im = c_re * w_im + c_im * w_re;
            c_re = next;
            // Now and then exact again, so the rounding does not add up.
            if n % 1024 == 1023 {
                let angle = step * (n + 1) as f64;
                (c_re, c_im) = (angle.cos(), angle.sin());
            }
        }
        let scale = 2. / values.len() as f64;
        ((re * re + im * im).sqrt() * scale, im.atan2(re))
    };
    let mut list = Vec::new();
    // Half a fundamental under half the sample rate, where a coefficient still means something.
    for order in (1..=orders).take_while(|h| (*h as f64 + 0.5) * fundamental < 0.5 / dt) {
        let ((ua, uphi), (ia, iphi)) = (coefficient(u, order), coefficient(i, order));
        let (ur, ir) = (ua / 2_f64.sqrt(), ia / 2_f64.sqrt());
        let mut phase = (uphi - iphi).to_degrees();
        while phase > 180. {
            phase -= 360.;
        }
        while phase <= -180. {
            phase += 360.;
        }
        let angle = phase.to_radians();
        list.push(Harmonic { order, u: ur, i: ir, phase, p: ur * ir * angle.cos(), q: ur * ir * angle.sin() });
    }
    let thd = |of: fn(&Harmonic) -> f64| -> f64 {
        let first = list.first().map_or(0., of);
        if first > 0. { list.iter().skip(1).map(|h| of(h) * of(h)).sum::<f64>().sqrt() / first } else { f64::NAN }
    };
    let (thd_u, thd_i) = (thd(|h| h.u), thd(|h| h.i));
    Some(Harmonics { fundamental, periods, samples, list, thd_u, thd_i })
}

#[cfg(test)]
mod tests {
    /// Studio 0.999.155: a voltage with 5 % fifth harmonic, a current lagging 30° with a third
    /// and a fifth harmonic; sampled every 1 ms, not on whole periods.
    /// Studio 0.999.157: a phase's totals and the unbalance of three.
    #[test]
    fn totals_of_a_phase_and_unbalance() {
        let wave = |t: f64, rms: f64, h: f64, lag: f64| rms * 2_f64.sqrt() * (std::f64::consts::TAU * 50. * h * t - lag.to_radians()).sin();
        let times: Vec<f64> = (0..1000).map(|n| n as f64 * 1e-3).collect();
        let u: Vec<f64> = times.iter().map(|t| wave(*t, 230., 1., 0.)).collect();
        let i: Vec<f64> = times.iter().map(|t| wave(*t, 8., 1., 60.) + wave(*t, 6., 3., 0.)).collect();
        let totals = harmonics(&u, &i, 1e-3, 15).unwrap().totals();
        assert!((totals.u - 230.).abs() < 0.2 && (totals.i - 10.).abs() < 0.02, "{totals:?}");
        assert!((totals.p - 920.).abs() < 1. && (totals.q - 1593.5).abs() < 1.5 && (totals.s - 2300.).abs() < 3.);
        assert!((totals.pf - 0.4).abs() < 1e-3);
        assert!((unbalance(&[10., 8., 12.]) - 0.2).abs() < 1e-12);
        assert_eq!(unbalance(&[5., 5., 5.]), 0.);
        assert!(unbalance(&[0., 0., 0.]).is_nan());
    }

    #[test]
    fn power_per_harmonic_of_voltage_and_current() {
        let wave = |t: f64, rms: f64, h: f64, lag: f64| rms * 2_f64.sqrt() * (std::f64::consts::TAU * 50. * h * t - lag.to_radians()).sin();
        let times: Vec<f64> = (0..1234).map(|n| n as f64 * 1e-3 + 0.0037).collect();
        let u: Vec<f64> = times.iter().map(|t| wave(*t, 230., 1., 0.) + wave(*t, 11.5, 5., 0.)).collect();
        let i: Vec<f64> = times.iter().map(|t| wave(*t, 10., 1., 30.) + wave(*t, 3., 3., -20.) + wave(*t, 2., 5., 0.)).collect();
        let h = harmonics(&u, &i, 1e-3, 15).unwrap();
        assert!((h.fundamental - 50.).abs() < 0.01, "{}", h.fundamental);
        assert_eq!(h.periods, 61);
        // Up to 450 Hz, under half of 1 kHz.
        assert_eq!(h.list.len(), 9);
        let near = |got: f64, want: f64, tolerance: f64| assert!((got - want).abs() < tolerance, "{got} {want}");
        let first = &h.list[0];
        near(first.u, 230., 0.2);
        near(first.i, 10., 0.02);
        near(first.phase, 30., 0.2);
        near(first.p, 2300. * 30_f64.to_radians().cos(), 2.);
        near(first.q, 1150., 2.);
        // The third: current but no voltage, so no power; leading by 20°.
        near(h.list[2].i, 3., 0.02);
        near(h.list[2].p, 0., 0.1);
        // The fifth: in phase, 11.5 · 2 = 23 W.
        near(h.list[4].phase, 0., 0.5);
        near(h.list[4].p, 23., 0.2);
        near(h.list[1].i, 0., 0.02);
        near(h.thd_u, 0.05, 1e-3);
        near(h.thd_i, (9_f64 + 4.).sqrt() / 10., 2e-3);
        // The sum is the mean of u·i over the same periods.
        let n = h.samples;
        let mean: f64 = u[u.len() - n..].iter().zip(&i[i.len() - n..]).map(|(a, b)| a * b).sum::<f64>() / n as f64;
        near(h.list.iter().map(|x| x.p).sum::<f64>(), mean, 2.);
        // Too few samples a period, a gap, or less than two periods: none.
        assert!(harmonics(&u.iter().step_by(15).copied().collect::<Vec<_>>(), &i.iter().step_by(15).copied().collect::<Vec<_>>(), 15e-3, 15).is_none());
        let mut gap = u.clone();
        gap[100] = f64::NAN;
        assert!(harmonics(&gap, &i, 1e-3, 15).is_none());
        assert!(harmonics(&u[..30], &i[..30], 1e-3, 15).is_none());
    }

    use super::*;

    #[test]
    fn math_channels_work_out_and_name_themselves() {
        let difference = Math { a: "MAIN.A".into(), op: MathOp::Sub, b: "MAIN.B".into(), gain: 1., offset: 0., expr: String::new() };
        assert_eq!(difference.apply(5., 3.), 2.);
        assert_eq!(difference.label(), "MAIN.A − MAIN.B");
        let scaled = Math { a: "MAIN.RAW".into(), op: MathOp::Scale, b: String::new(), gain: 0.1, offset: -5., expr: String::new() };
        assert_eq!(scaled.apply(100., f64::NAN), 5.);
        assert_eq!(scaled.label(), "0.1 · MAIN.RAW − 5");
        let ratio = Math { a: "A".into(), op: MathOp::Div, b: "B".into(), gain: 100., offset: 0., expr: String::new() };
        assert!(ratio.apply(1., 0.).is_nan());
        assert_eq!(ratio.label(), "100 · (A ÷ B)");
        assert!(difference.apply(1., f64::NAN).is_nan());
        // Saved in a file: defaults left out come back.
        let back: Math = serde_json::from_str(r#"{"a": "A", "op": "scale"}"#).unwrap();
        assert_eq!((back.gain, back.offset, back.b.as_str()), (1., 0., ""));
        // An expression is its own name (0.999.148).
        let formula: Math = serde_json::from_str(r#"{"a": "", "op": "expr", "expr": "  MAIN.A  *\t 2 "}"#).unwrap();
        assert_eq!(formula.label(), "MAIN.A * 2");
        assert!(!serde_json::to_string(&difference).unwrap().contains("expr"), "left out when empty");
    }

    #[test]
    fn a_sine_peaks_at_its_frequency_and_amplitude() {
        // 3 Hz of amplitude 5 on an offset of 100, every 1 ms, for 5 s.
        let values: Vec<f64> = (0..5000).map(|i| 100. + 5. * (std::f64::consts::TAU * 3. * i as f64 * 1e-3).sin()).collect();
        let (df, amplitudes) = spectrum(&values, 1e-3).unwrap();
        assert_eq!(amplitudes.len(), 4096 / 2 + 1, "the newest 4096");
        assert!((df - 1. / 4.096).abs() < 1e-9);
        let (bin, amplitude) = peak(&amplitudes).unwrap();
        assert!((bin as f64 * df - 3.).abs() <= df, "{} Hz", bin as f64 * df);
        assert!((amplitude - 5.).abs() < 1.5, "{amplitude}");
        assert!(amplitudes[0] < 1e-9, "the mean is removed: {}", amplitudes[0]);
        // An exact bin gives the amplitude exactly.
        let exact: Vec<f64> = (0..1024).map(|i| 2. * (std::f64::consts::TAU * 64. * i as f64 / 1024.).cos()).collect();
        let (_, amplitudes) = spectrum(&exact, 1. / 1024.).unwrap();
        assert!((amplitudes[64] - 2.).abs() < 1e-9, "{}", amplitudes[64]);
        assert!(spectrum(&values[..10], 1e-3).is_none());
    }

    #[test]
    fn the_spectrogram_follows_a_change_of_frequency() {
        // 50 Hz for a second, then 150 Hz, every 1 ms; a gap in the middle.
        let mut values: Vec<f64> = (0..2000).map(|i| {
            let t = i as f64 * 1e-3;
            (std::f64::consts::TAU * if i < 1000 { 50. } else { 150. } * t).sin()
        }).collect();
        values[1000..1300].fill(f64::NAN);
        let s = spectrogram(&values, 1e-3, 128, 1000).unwrap();
        assert_eq!((s.hop, s.size, s.columns.len()), (64, 128, (2000 - 128) / 64 + 1), "half overlapping");
        assert!((s.df - 1000. / 128.).abs() < 1e-9);
        let top = |c: &Vec<f64>| peak(c).unwrap().0 as f64 * s.df;
        assert!((top(&s.columns[2]) - 50.).abs() <= s.df);
        assert!((top(s.columns.last().unwrap()) - 150.).abs() <= s.df);
        assert!(s.columns.iter().any(|c| c.is_empty()), "no value, no spectrum");
        // Spread wider for at most so many columns.
        let few = spectrogram(&values, 1e-3, 128, 10).unwrap();
        assert!(few.columns.len() <= 10 && few.hop > 64, "{} {}", few.columns.len(), few.hop);
        assert!(spectrogram(&values[..100], 1e-3, 128, 10).is_none());
        assert!(spectrogram(&values, 1e-3, 100, 10).is_none());
    }

    #[test]
    fn stats_give_rms_and_the_frequency_between_the_cursors() {
        // 2.5 Hz of amplitude 4 on an offset of 10, every 1 ms, for 2 s, with a little noise.
        let times: Vec<f64> = (0..2000).map(|i| i as f64 * 1e-3).collect();
        let noise = |i: usize| if i.is_multiple_of(2) { 0.05 } else { -0.05 };
        let values: Vec<f64> = times.iter().enumerate().map(|(i, t)| 10. + 4. * (std::f64::consts::TAU * 2.5 * t).sin() + noise(i)).collect();
        let s = stats(&times, &values, false).unwrap();
        assert_eq!(s.samples, 2000);
        assert!((s.mean - 10.).abs() < 0.01, "{}", s.mean);
        assert!((s.ac_rms - 4. / 2_f64.sqrt()).abs() < 0.01, "{}", s.ac_rms);
        assert!((s.rms - (100_f64 + 8.).sqrt()).abs() < 0.01, "{}", s.rms);
        assert!((s.min - 6.).abs() < 0.1 && (s.max - 14.).abs() < 0.1);
        let f = s.frequency.unwrap();
        assert!((f - 2.5).abs() < 0.01, "the noise does not count: {f}");
        assert_eq!(s.high, None);
        // A BOOL: its share of TRUE and the rate of its rising edges (every 100 ms, 30 high).
        let pulses: Vec<f64> = (0..1000).map(|i| if i % 100 < 30 { 1. } else { 0. }).collect();
        let s = stats(&times[..1000], &pulses, true).unwrap();
        assert!((s.high.unwrap() - 0.3).abs() < 1e-9);
        assert!((s.frequency.unwrap() - 10.).abs() < 0.01, "{:?}", s.frequency);
        // Flat, missing values, too few.
        let flat = stats(&times[..10], &[5.; 10], false).unwrap();
        assert_eq!((flat.frequency, flat.ac_rms, flat.rms), (None, 0., 5.));
        let gaps = stats(&times[..4], &[1., f64::NAN, 3., f64::NAN], false).unwrap();
        assert_eq!((gaps.samples, gaps.mean), (2, 2.));
        assert!(stats(&times[..1], &[1.], false).is_none());
    }
}
