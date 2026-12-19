//! A flickermeter after IEC 61000-4-15 for the 230 V lamp (Studio 0.999.165): the voltage's
//! waveform in, the instantaneous flicker sensation Pinst out, and Pst and Plt from it.
//!
//! 1. The voltage is scaled by its own RMS (a running mean of the square, over 27.3 s once that
//!    much is there), so the result does not depend on the level.
//! 2. Squared, which brings the fluctuation down from the carrier.
//! 3. A high-pass of 0.05 Hz, a 6th order Butterworth low-pass at 35 Hz (42 Hz on 60 Hz mains)
//!    and the lamp-eye weighting filter of the standard.
//! 4. Squared and averaged over 300 ms, scaled so that 8.8 Hz sinusoidal modulation of
//!    ΔV/V = 0.25 % gives Pinst 1. The scale is found by running that very signal through the
//!    meter at the same sample rate, so the digital filters' small errors are calibrated out.
//! 5. Pst from the levels Pinst exceeds for 0.1, 0.7 … 80 % of the time; Plt from 12 Pst.

/// A second order section (transposed direct form II).
#[derive(Clone, Copy, Debug, Default)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    /// The analog `(b0 + b1 s + b2 s²) / (a0 + a1 s + a2 s²)` through the bilinear transform.
    fn analog(b: [f64; 3], a: [f64; 3], dt: f64) -> Self {
        let k = 2. / dt;
        let z = |c: [f64; 3]| [c[0] + c[1] * k + c[2] * k * k, 2. * c[0] - 2. * c[2] * k * k, c[0] - c[1] * k + c[2] * k * k];
        let (n, d) = (z(b), z(a));
        Biquad { b: [n[0] / d[0], n[1] / d[0], n[2] / d[0]], a: [d[1] / d[0], d[2] / d[0]], z: [0.; 2] }
    }

    fn next(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }

    /// As if `x` had come in for ever: no start-up step.
    fn settle(&mut self, x: f64) {
        let gain = (self.b[0] + self.b[1] + self.b[2]) / (1. + self.a[0] + self.a[1]);
        let y = gain * x;
        self.z[1] = self.b[2] * x - self.a[1] * y;
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
    }
}

/// Seconds before Pinst counts: the filters and the level settle.
pub const SETTLE: f64 = 2.;

/// The meter, for one voltage sampled every `dt` seconds on mains of `mains` Hz.
#[derive(Clone, Debug)]
pub struct Flickermeter {
    dt: f64,
    filters: Vec<Biquad>,
    /// The mean square so far, and how long it has run.
    square: f64,
    elapsed: f64,
    started: bool,
    mean: f64,
    alpha: f64,
    scale: f64,
}

thread_local! {
    /// The scale found for a sample time and mains frequency, so a meter starts at once.
    static SCALES: std::cell::RefCell<std::collections::HashMap<(u64, u64), f64>> = Default::default();
}

impl Flickermeter {
    /// None when the samples are too far apart for the carrier (fewer than 8 a period).
    pub fn new(dt: f64, mains: f64) -> Option<Self> {
        if !(dt > 0. && mains > 0.) || dt > 1. / (8. * mains) {
            return None;
        }
        let mut meter = Self::raw(dt, mains);
        let key = (dt.to_bits(), mains.to_bits());
        meter.scale = match SCALES.with(|s| s.borrow().get(&key).copied()) {
            Some(scale) => scale,
            None => {
                let scale = Self::calibrate(dt, mains);
                SCALES.with(|s| s.borrow_mut().insert(key, scale));
                scale
            }
        };
        Some(meter)
    }

    fn raw(dt: f64, mains: f64) -> Self {
        use std::f64::consts::{PI, TAU};
        let mut filters = vec![Biquad::analog([0., 1., 0.], [TAU * 0.05, 1., 0.], dt)];
        // 6th order Butterworth: three sections.
        let wc = TAU * if mains > 55. { 42. } else { 35. };
        for k in 1..=3 {
            let q = 1. / (2. * ((2 * k - 1) as f64 * PI / 12.).sin());
            filters.push(Biquad::analog([wc * wc, 0., 0.], [wc * wc, wc / q, 1.], dt));
        }
        // The lamp and the eye (230 V lamp).
        let (k, lambda, w1, w2, w3, w4) = (1.74802, TAU * 4.05981, TAU * 9.15494, TAU * 2.27979, TAU * 1.22535, TAU * 21.9);
        filters.push(Biquad::analog([0., k * w1, 0.], [w1 * w1, 2. * lambda, 1.], dt));
        filters.push(Biquad::analog([1., 1. / w2, 0.], [1., 1. / w3 + 1. / w4, 1. / (w3 * w4)], dt));
        Flickermeter { dt, filters, square: 0., elapsed: 0., started: false, mean: 0., alpha: 1. - (-dt / 0.3).exp(), scale: 1. }
    }

    /// The scale that gives Pinst 1 for 8.8 Hz sinusoidal modulation of 0.25 % (peak to peak).
    fn calibrate(dt: f64, mains: f64) -> f64 {
        let mut meter = Self::raw(dt, mains);
        let (seconds, last) = (12., 4.);
        let steps = (seconds / dt) as usize;
        let (mut sum, mut count) = (0., 0usize);
        for n in 0..steps {
            let t = n as f64 * dt;
            let u = (1. + 0.0025 / 2. * (std::f64::consts::TAU * 8.8 * t).sin()) * (std::f64::consts::TAU * mains * t).sin();
            let p = meter.next(u);
            if t > seconds - last && p.is_finite() {
                sum += p;
                count += 1;
            }
        }
        if count > 0 && sum > 0. { count as f64 / sum } else { 1. }
    }

    /// Pinst for the next sample; none while settling.
    pub fn next(&mut self, u: f64) -> f64 {
        self.elapsed += self.dt;
        // The level: the mean square so far, over 27.3 s once that much is there.
        let window = self.elapsed.min(27.3);
        self.square += (u * u - self.square) * (self.dt / window).min(1.);
        let x = if self.square > 0. { u * u / self.square } else { 0. };
        if !self.started {
            // The squared, scaled voltage averages 1: start every filter as if it always had.
            self.filters[0].settle(1.);
            for filter in &mut self.filters[1..] {
                filter.settle(0.);
            }
            self.started = true;
        }
        let weighted = self.filters.iter_mut().fold(x, |v, f| f.next(v));
        self.mean += (weighted * weighted - self.mean) * self.alpha;
        if self.elapsed < SETTLE { f64::NAN } else { self.mean * self.scale }
    }
}

/// The short-term flicker severity from Pinst (sampled evenly, settled values only); none with
/// fewer than 100 values.
pub fn pst(pinst: &[f64]) -> Option<f64> {
    let mut values: Vec<f64> = pinst.iter().copied().filter(|v| v.is_finite()).collect();
    if values.len() < 100 {
        return None;
    }
    // Highest first: the level exceeded for `percent` of the time.
    values.sort_by(|a, b| b.total_cmp(a));
    let last = (values.len() - 1) as f64;
    let p = |percent: f64| values[((percent / 100.) * last).round() as usize];
    let mean = |percents: &[f64]| percents.iter().map(|x| p(*x)).sum::<f64>() / percents.len() as f64;
    let sum = 0.0314 * p(0.1) + 0.0525 * mean(&[0.7, 1., 1.5]) + 0.0657 * mean(&[2.2, 3., 4.]) + 0.28 * mean(&[6., 8., 10., 13., 17.]) + 0.08 * mean(&[30., 50., 80.]);
    Some(sum.max(0.).sqrt())
}

/// The long-term flicker severity from Pst values (12 of them make two hours).
pub fn plt(psts: &[f64]) -> Option<f64> {
    (!psts.is_empty()).then(|| (psts.iter().map(|p| p.powi(3)).sum::<f64>() / psts.len() as f64).cbrt())
}

/// What a flicker function keeps from sample to sample (scope_expr's `pinst`, `pst`, `plt`).
#[derive(Clone, Debug, Default)]
pub struct FlickerState {
    /// The first samples, until the sample time and the mains frequency are known.
    first: Vec<(f64, f64)>,
    meter: Option<Flickermeter>,
    /// The mains could not be found, or the samples are too far apart.
    failed: bool,
    pinst: f64,
    /// Pinst of the block so far, about 100 a second, and when the block began.
    block: Vec<f64>,
    block_start: Option<f64>,
    stored_at: f64,
    psts: std::collections::VecDeque<f64>,
    held_pst: Option<f64>,
    held_plt: Option<f64>,
}

/// What a flicker function gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Measure {
    Pinst,
    Pst,
    Plt,
}

impl FlickerState {
    /// The next sample `u` at `t` seconds; Pst over blocks of `block` seconds.
    pub fn next(&mut self, measure: Measure, t: f64, u: f64, block: f64) -> f64 {
        if u.is_nan() || t.is_nan() {
            // A gap: what the meter knew is not this signal's any more.
            *self = FlickerState::default();
            return f64::NAN;
        }
        if self.failed {
            return f64::NAN;
        }
        if self.meter.is_none() {
            self.first.push((t, u));
            let (t0, t1) = (self.first[0].0, t);
            if t1 - t0 < 0.3 {
                return f64::NAN;
            }
            let dt = (t1 - t0) / (self.first.len() - 1) as f64;
            let values: Vec<f64> = self.first.iter().map(|s| s.1).collect();
            let found = crate::scope_math::crossings(&values, dt);
            let mains = (found.len() >= 3).then(|| (found.len() - 1) as f64 / (found[found.len() - 1] - found[0])).filter(|f| (40.0..=70.).contains(f)).map(|f| if f > 55. { 60. } else { 50. });
            match mains.and_then(|m| Flickermeter::new(dt, m)) {
                Some(meter) => self.meter = Some(meter),
                None => {
                    self.failed = true;
                    return f64::NAN;
                }
            }
            for (t, u) in std::mem::take(&mut self.first) {
                self.feed(t, u, block);
            }
        } else {
            self.feed(t, u, block);
        }
        match measure {
            Measure::Pinst => self.pinst,
            Measure::Pst => self.held_pst.unwrap_or(f64::NAN),
            Measure::Plt => self.held_plt.unwrap_or(f64::NAN),
        }
    }

    fn feed(&mut self, t: f64, u: f64, block: f64) {
        let Some(meter) = &mut self.meter else { return };
        self.pinst = meter.next(u);
        if !self.pinst.is_finite() || block.is_nan() || block <= 0. {
            return;
        }
        let start = *self.block_start.get_or_insert(t);
        if t - self.stored_at >= 0.01 {
            self.block.push(self.pinst);
            self.stored_at = t;
        }
        if t - start >= block {
            if let Some(value) = pst(&self.block) {
                self.held_pst = Some(value);
                self.psts.push_back(value);
                while self.psts.len() > 12 {
                    self.psts.pop_front();
                }
                if self.psts.len() == 12 {
                    self.held_plt = plt(&self.psts.iter().copied().collect::<Vec<_>>());
                }
            }
            self.block.clear();
            self.block_start = Some(t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 50 Hz voltage of 230 V modulated by `shape` (−1 to 1) with ΔV/V `change` peak to peak.
    fn run(seconds: f64, dt: f64, change: f64, shape: impl Fn(f64) -> f64) -> Vec<f64> {
        let mut meter = Flickermeter::new(dt, 50.).unwrap();
        (0..(seconds / dt) as usize)
            .map(|n| {
                let t = n as f64 * dt;
                meter.next(230. * 2_f64.sqrt() * (1. + change / 2. * shape(t)) * (std::f64::consts::TAU * 50. * t).sin())
            })
            .collect()
    }

    fn settled_mean(values: &[f64], dt: f64, from: f64) -> f64 {
        let skip = (from / dt) as usize;
        let tail: Vec<f64> = values[skip..].iter().copied().filter(|v| v.is_finite()).collect();
        tail.iter().sum::<f64>() / tail.len() as f64
    }

    /// Sinusoidal modulation for Pinst 1 (230 V lamp, 50 Hz): 8.8 Hz calibrates, 5 and 20 Hz follow
    /// from the weighting filter.
    #[test]
    fn sinusoidal_modulation_of_the_table_gives_pinst_one() {
        let dt = 1e-3;
        for (hz, percent) in [(8.8, 0.250), (5., 0.396), (20., 0.704)] {
            let pinst = run(12., dt, percent / 100., |t| (std::f64::consts::TAU * hz * t).sin());
            assert!(pinst[(1.5 / dt) as usize].is_nan(), "nothing while settling");
            let mean = settled_mean(&pinst, dt, 6.);
            assert!((mean - 1.).abs() < 0.05, "{hz} Hz: {mean}");
        }
        // Twice the change, four times the sensation.
        let mean = settled_mean(&run(12., dt, 0.005, |t| (std::f64::consts::TAU * 8.8 * t).sin()), dt, 6.);
        assert!((mean - 4.).abs() < 0.1, "{mean}");
        // Steady: nothing.
        assert!(settled_mean(&run(8., dt, 0., |_| 0.), dt, 4.) < 1e-3);
        // Too few samples a period: no meter.
        assert!(Flickermeter::new(4e-3, 50.).is_none());
    }

    /// Rectangular changes from the standard's table for Pst 1 (230 V lamp, 50 Hz), the check of the
    /// whole meter: 7, 110 and 1620 changes a minute (from 1 to 1620 all came within 3 %).
    #[test]
    fn rectangular_changes_of_the_table_give_pst_one() {
        let dt = 2e-3;
        for (per_minute, percent) in [(7., 1.459), (110., 0.725), (1620., 0.402)] {
            let square = |t: f64| if ((t - SETTLE + 30. / per_minute) * per_minute / 120.).fract() < 0.5 { 1. } else { -1. };
            let pinst = run(600. + SETTLE, dt, percent / 100., square);
            // About 100 a second, as the scope's functions keep them.
            let sampled: Vec<f64> = pinst.iter().copied().skip((SETTLE / dt) as usize).step_by(5).collect();
            let value = pst(&sampled).unwrap();
            assert!((value - 1.).abs() < 0.06, "{per_minute} a minute: {value}");
        }
        assert!((plt(&[1.; 12]).unwrap() - 1.).abs() < 1e-12);
        assert!((plt(&[2., 0., 0., 0., 0., 0., 0., 0.]).unwrap() - 1.).abs() < 1e-12);
        assert!(pst(&[1.; 10]).is_none());
    }
}
