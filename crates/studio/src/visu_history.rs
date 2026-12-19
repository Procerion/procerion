//! Recent values of live signals, so a Trend widget bound to a single variable draws a
//! curve. The gateway sends one value per path; the HMI and the designer's live preview
//! keep the history themselves, since the same path may also feed a Numeric widget.
use crate::visu_alarms::AlarmEntry;
use crate::visu_design::DataRow;
use crate::visu_native::{SignalSource, WidgetSignal};
use crate::visu_signals::{Signal, Signals};
use std::collections::{BTreeMap, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct History {
    series: BTreeMap<String, VecDeque<f64>>,
    /// Contiguous copies for drawing, rebuilt after each sample.
    views: BTreeMap<String, Vec<f64>>,
    interval: Duration,
    capacity: usize,
    last: Option<Instant>,
    /// The values at the last sample, so a change is recorded at once.
    previous: Signals,
}

impl History {
    /// Samples at most once per `interval` and keeps `capacity` values per path.
    pub fn new(interval: Duration, capacity: usize) -> Self {
        Self {
            series: BTreeMap::new(),
            views: BTreeMap::new(),
            interval,
            capacity: capacity.clamp(2, crate::visu_signals::MAX_SERIES),
            last: None,
            previous: Signals::new(),
        }
    }

    /// Records the numeric values of `signals` (TRUE/On count as 1) when the interval has
    /// passed or a value has changed, so short pulses are kept. Paths that are gone are
    /// forgotten.
    pub fn sample(&mut self, signals: &Signals, now: Instant) {
        let due = self.last.is_none_or(|last| now.duration_since(last) >= self.interval);
        if !due && *signals == self.previous {
            return;
        }
        self.last = Some(now);
        self.previous = signals.clone();
        self.series.retain(|path, _| signals.contains_key(path));
        for (path, signal) in signals {
            let Signal::Text(text) = signal else { continue };
            let Some(value) = number(text) else { continue };
            let series = self.series.entry(path.clone()).or_default();
            series.push_back(value);
            while series.len() > self.capacity {
                series.pop_front();
            }
        }
        self.views = self
            .series
            .iter()
            .map(|(path, values)| (path.clone(), values.iter().copied().collect()))
            .collect();
    }

    /// The recorded values of `path`, once there are at least two.
    pub fn get(&self, path: &str) -> Option<&[f64]> {
        self.views
            .get(path.trim())
            .map(Vec::as_slice)
            .filter(|values| values.len() >= 2)
    }

    pub fn clear(&mut self) {
        self.series.clear();
        self.views.clear();
        self.last = None;
        self.previous.clear();
    }
}

impl Default for History {
    /// Four samples a second for a minute.
    fn default() -> Self {
        Self::new(Duration::from_millis(250), 240)
    }
}

fn number(text: &str) -> Option<f64> {
    let text = text.trim();
    match text.to_ascii_uppercase().as_str() {
        "TRUE" | "ON" => Some(1.),
        "FALSE" | "OFF" => Some(0.),
        _ => crate::visu_design::parse_number(text),
    }
}

/// Live values with their history, for the designer's live preview, and (Studio 0.999.144) the
/// alarms it tracks.
pub struct LiveWithHistory<'a> {
    pub values: &'a Signals,
    pub history: &'a History,
    pub alarms: Option<&'a crate::visu_alarms::AlarmTracker>,
    /// The PLC's alarm history, when the connected runtime keeps one (Studio 0.999.200).
    pub plc_history: Option<&'a crate::visu_alarms::PlcHistory>,
}

impl SignalSource for LiveWithHistory<'_> {
    fn signal(&self, binding: &str) -> WidgetSignal<'_> {
        self.values
            .get(binding.trim())
            .map_or(WidgetSignal::Missing, Signal::as_widget)
    }

    fn live(&self) -> bool {
        true
    }

    fn history(&self, binding: &str) -> Option<&[f64]> {
        self.history.get(binding)
    }

    fn alarm(&self, row: &DataRow) -> Option<&AlarmEntry> {
        self.alarms?.entry(row)
    }

    fn plc_history(&self) -> Option<&crate::visu_alarms::PlcHistory> {
        self.plc_history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_booleans_are_recorded_at_the_interval_and_capped() {
        let mut history = History::new(Duration::from_millis(100), 3);
        let start = Instant::now();
        let mut signals = Signals::new();
        signals.insert("T".into(), Signal::Text("17.8".into()));
        signals.insert("B".into(), Signal::Text("TRUE".into()));
        signals.insert("S".into(), Signal::Text("Run".into()));
        history.sample(&signals, start);
        assert_eq!(history.get("T"), None, "one value is not a curve");
        history.sample(&signals, start + Duration::from_millis(50));
        assert_eq!(history.get("T"), None, "unchanged before the interval");
        signals.insert("T".into(), Signal::Text("17.9".into()));
        history.sample(&signals, start + Duration::from_millis(60));
        assert_eq!(history.get("T"), Some(&[17.8, 17.9][..]), "a change is kept at once");
        history.sample(&signals, start + Duration::from_millis(100));
        assert_eq!(history.get("T"), Some(&[17.8, 17.9][..]), "unchanged before the interval");
        history.sample(&signals, start + Duration::from_millis(160));
        assert_eq!(history.get("T"), Some(&[17.8, 17.9, 17.9][..]), "sampled at the interval");
        assert_eq!(history.get(" B "), Some(&[1., 1., 1.][..]));
        assert_eq!(history.get("S"), None);
        for (step, value) in [(2, "18"), (3, "19")] {
            signals.insert("T".into(), Signal::Text(value.into()));
            history.sample(&signals, start + Duration::from_millis(100 * step));
        }
        assert_eq!(history.get("T"), Some(&[17.9, 18., 19.][..]));
        signals.remove("B");
        history.sample(&signals, start + Duration::from_millis(400));
        assert_eq!(history.get("B"), None);
    }
}
