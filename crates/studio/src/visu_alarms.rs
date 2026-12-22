use crate::visu_design::{DataRow, Design, Kind};
use crate::visu_native::{SignalSource, WidgetSignal};
use crate::visu_widgets::state_on;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AlarmStatus {
    Active,
    Acknowledged,
    /// Returned to normal but not yet acknowledged.
    Cleared,
}

impl AlarmStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "Active",
            Self::Acknowledged => "Acknowledged",
            Self::Cleared => "Cleared",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmEntry {
    pub since: String,
    pub status: AlarmStatus,
}

/// Signal path and message of an alarm row.
pub type AlarmKey = (String, String);

pub fn key(row: &DataRow) -> AlarmKey {
    (row.binding.trim().to_owned(), row.label.clone())
}

/// The paths of a PLC alarm whose row is bound to `<signal>_Active`: (`_Unacked`, `_Ack`).
pub fn plc_paths(binding: &str) -> Option<(String, String)> {
    let binding = binding.trim();
    let base = binding.len().checked_sub("_Active".len())?;
    binding.get(base..).filter(|end| end.eq_ignore_ascii_case("_Active"))?;
    let base = &binding[..base];
    (!base.is_empty()).then(|| (format!("{base}_Unacked"), format!("{base}_Ack")))
}

/// Remembers when alarms became active and whether the operator acknowledged them.
/// An alarm stays listed until it is both normal again and acknowledged. A PLC alarm (a row
/// marked `plc`) mirrors the PLC's state instead: active and unacknowledged come from the
/// program, and acknowledging is a write the caller makes (`plc_acknowledgements`).
#[derive(Clone, Debug, Default)]
pub struct AlarmTracker {
    entries: BTreeMap<AlarmKey, AlarmEntry>,
    plc: BTreeSet<AlarmKey>,
}

impl AlarmTracker {
    /// Whether the alarm mirrors the PLC's alarm configuration (a row marked `plc`).
    pub fn is_plc(&self, key: &AlarmKey) -> bool {
        self.plc.contains(key)
    }

    pub fn update(&mut self, design: &Design, signals: &dyn SignalSource, now: &str) {
        let mut seen = BTreeSet::new();
        let rows = design
            .widgets
            .iter()
            .filter(|widget| widget.preset.kind == Kind::AlarmList)
            .flat_map(|widget| &widget.preset.rows);
        self.plc.clear();
        for row in rows {
            let key = key(row);
            if key.0.is_empty() || !seen.insert(key.clone()) {
                continue;
            }
            if row.plc {
                self.mirror(key, signals, now);
                continue;
            }
            let on = matches!(
                signals.signal(&key.0),
                WidgetSignal::Text(value) if state_on(value) == Some(true)
            );
            match (self.entries.get(&key).map(|entry| entry.status), on) {
                (None | Some(AlarmStatus::Cleared), true) => {
                    self.entries.insert(
                        key,
                        AlarmEntry {
                            since: now.to_owned(),
                            status: AlarmStatus::Active,
                        },
                    );
                }
                (Some(AlarmStatus::Active), false) => {
                    if let Some(entry) = self.entries.get_mut(&key) {
                        entry.status = AlarmStatus::Cleared;
                    }
                }
                (Some(AlarmStatus::Acknowledged), false) => {
                    self.entries.remove(&key);
                }
                _ => {}
            }
        }
        self.entries.retain(|key, _| seen.contains(key));
    }

    /// A PLC alarm's state from its `_Active` and `_Unacked` values; unchanged while either
    /// value is missing.
    fn mirror(&mut self, key: AlarmKey, signals: &dyn SignalSource, now: &str) {
        self.plc.insert(key.clone());
        let Some((unacked, _)) = plc_paths(&key.0) else { return };
        let read = |path: &str| match signals.signal(path) {
            WidgetSignal::Text(value) => Some(state_on(value) == Some(true)),
            _ => None,
        };
        let (Some(active), Some(unacked)) = (read(&key.0), read(&unacked)) else { return };
        let status = match (active, unacked) {
            (false, false) => {
                self.entries.remove(&key);
                return;
            }
            (true, true) => AlarmStatus::Active,
            (true, false) => AlarmStatus::Acknowledged,
            (false, true) => AlarmStatus::Cleared,
        };
        let since = match self.entries.get(&key) {
            Some(entry) if !(status == AlarmStatus::Active && entry.status == AlarmStatus::Cleared) => entry.since.clone(),
            _ => now.to_owned(),
        };
        self.entries.insert(key, AlarmEntry { since, status });
    }

    /// Acknowledges the alarms among `keys`, for example those one HMI shows. PLC alarms are
    /// left to the PLC: see [`Self::plc_acknowledgements`].
    pub fn acknowledge(&mut self, keys: &BTreeSet<AlarmKey>) {
        let plc = &self.plc;
        self.entries.retain(|key, entry| {
            !keys.contains(key) || plc.contains(key) || entry.status != AlarmStatus::Cleared
        });
        for (_, entry) in self
            .entries
            .iter_mut()
            .filter(|(key, _)| keys.contains(*key) && !plc.contains(*key))
        {
            entry.status = AlarmStatus::Acknowledged;
        }
    }

    pub fn acknowledge_all(&mut self) {
        let plc = &self.plc;
        self.entries
            .retain(|key, entry| plc.contains(key) || entry.status != AlarmStatus::Cleared);
        for (_, entry) in self.entries.iter_mut().filter(|(key, _)| !plc.contains(*key)) {
            entry.status = AlarmStatus::Acknowledged;
        }
    }

    /// The `_Ack` paths to write TRUE to, for the unacknowledged PLC alarms among `keys`.
    pub fn plc_acknowledgements(&self, keys: &BTreeSet<AlarmKey>) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(key, entry)| {
                keys.contains(*key) && self.plc.contains(*key) && entry.status != AlarmStatus::Acknowledged
            })
            .filter_map(|(key, _)| plc_paths(&key.0).map(|(_, ack)| ack))
            .collect()
    }

    pub fn unacknowledged(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| entry.status != AlarmStatus::Acknowledged)
            .count()
    }

    pub fn entry(&self, row: &DataRow) -> Option<&AlarmEntry> {
        self.entries.get(&key(row))
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn entries(&self) -> &BTreeMap<AlarmKey, AlarmEntry> {
        &self.entries
    }

    /// Mirrors alarm state owned elsewhere, such as an HMI gateway.
    pub fn replace(&mut self, entries: BTreeMap<AlarmKey, AlarmEntry>) {
        self.entries = entries;
    }
}

/// An alarm change as a note in the PLC's recordings (the HMI gateway, and from Studio
/// 0.999.144 Studio's own live preview), e.g. `raised: Tank high (TANK.HIGH)`.
pub fn note_text(event: &str, (binding, label): &AlarmKey, by: Option<&str>) -> String {
    let what = if label.is_empty() { binding.clone() } else { format!("{label} ({binding})") };
    match by {
        Some(by) => format!("{event} by {by}: {what}"),
        None => format!("{event}: {what}"),
    }
}

/// Journal events between two alarm states.
pub fn transitions(
    before: &BTreeMap<AlarmKey, AlarmEntry>,
    after: &BTreeMap<AlarmKey, AlarmEntry>,
) -> Vec<(&'static str, AlarmKey)> {
    use AlarmStatus::*;
    let keys: BTreeSet<_> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let event = match (
                before.get(key).map(|e| e.status),
                after.get(key).map(|e| e.status),
            ) {
                (None | Some(Cleared), Some(Active)) => "raised",
                (Some(Active), Some(Cleared)) => "cleared",
                (Some(Active | Cleared), Some(Acknowledged)) | (Some(Cleared), None) => {
                    "acknowledged"
                }
                (Some(Acknowledged), None) => "normal",
                _ => return None,
            };
            Some((event, key.clone()))
        })
        .collect()
}

/// Local wall-clock time as `HH:MM:SS`.
pub fn local_clock() -> String {
    let [_, _, _, hour, minute, second] = local_time();
    format!("{hour:02}:{minute:02}:{second:02}")
}

/// Local date and time as `YYYY-MM-DD HH:MM:SS`.
pub fn local_timestamp() -> String {
    let [year, month, day, hour, minute, second] = local_time();
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

#[cfg(windows)]
fn local_time() -> [u16; 6] {
    use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};
    let mut time = SYSTEMTIME {
        wYear: 0,
        wMonth: 0,
        wDayOfWeek: 0,
        wDay: 0,
        wHour: 0,
        wMinute: 0,
        wSecond: 0,
        wMilliseconds: 0,
    };
    // SAFETY: GetLocalTime only writes the provided, properly aligned SYSTEMTIME.
    unsafe { GetLocalTime(&mut time) };
    [
        time.wYear,
        time.wMonth,
        time.wDay,
        time.wHour,
        time.wMinute,
        time.wSecond,
    ]
}

#[cfg(unix)]
fn local_time() -> [u16; 6] {
    // SAFETY: localtime_r writes only the provided tm and is thread-safe; a zeroed tm is valid.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed::<libc::tm>();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return [1970, 1, 1, 0, 0, 0];
        }
        [
            (tm.tm_year + 1900) as u16,
            (tm.tm_mon + 1) as u16,
            tm.tm_mday as u16,
            tm.tm_hour as u16,
            tm.tm_min as u16,
            tm.tm_sec as u16,
        ]
    }
}

#[cfg(not(any(windows, unix)))]
fn local_time() -> [u16; 6] {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    // Days since 1970-01-01 to a proleptic Gregorian date (UTC).
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    [
        year as u16,
        month as u16,
        day as u16,
        (seconds / 3600 % 24) as u16,
        (seconds / 60 % 60) as u16,
        (seconds % 60) as u16,
    ]
}

/// Days since 1970-01-01 of a proleptic Gregorian date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// `YYYY-MM-DD HH:MM:SS` of seconds since 1970 (as UTC).
fn civil_text(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400) + 719_468;
    let rest = seconds.rem_euclid(86_400);
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// The local time zone's offset from UTC now, in seconds (to the quarter hour).
pub fn local_offset() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64);
    let [year, month, day, hour, minute, second] = local_time().map(i64::from);
    let local = days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second;
    ((local - now) as f64 / 900.).round() as i64 * 900
}

/// A time in ms since 1970 (UTC) as local `YYYY-MM-DD HH:MM:SS`, with today's offset from UTC
/// (Studio 0.999.198: the PLC's alarm history).
pub fn local_text_of(ms: u64) -> String {
    civil_text((ms / 1000) as i64 + local_offset())
}

/// The name of the PLC alarm whose row is bound to `<instance>.Alarm_<Name>_Active`, as the
/// PLC's alarm history names it (Studio 0.999.199).
pub fn plc_alarm_name(binding: &str) -> Option<String> {
    let last = binding.trim().rsplit('.').next()?;
    let upper = last.to_ascii_uppercase();
    (upper.starts_with("ALARM_") && upper.ends_with("_ACTIVE") && last.len() > "ALARM__ACTIVE".len())
        .then(|| last["Alarm_".len()..last.len() - "_Active".len()].to_owned())
}

/// One event of the PLC's alarm history as the HMI gateway sends it to an HMI (Studio
/// 0.999.199): `binding` is the alarm row's `_Active` path, so a client shows the row's
/// message in its own language; a `suppressed` event has neither binding nor alarm.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryEvent {
    pub seq: u64,
    /// When, in ms since 1970 (UTC), as the PLC's clock has it.
    pub time_ms: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub binding: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub alarm: String,
    /// `raised`, `cleared`, `acknowledged` or `suppressed`.
    pub event: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<crate::visu_design::Severity>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl HistoryEvent {
    /// An event of the PLC's alarm history (runtime v0.43.0) for the alarm row bound to
    /// `binding` (empty for the note that changes were left out).
    pub fn from_plc(event: &plc_runtime_client::alarms::AlarmEvent, binding: String) -> Self {
        use crate::visu_design::Severity;
        let severity = match event.severity {
            4 => Some(Severity::High),
            3 => Some(Severity::Medium),
            2 => Some(Severity::Low),
            1 => Some(Severity::Info),
            _ => None,
        };
        Self {
            seq: event.seq,
            time_ms: event.time_ms,
            binding,
            alarm: event.alarm.clone(),
            event: event.event.clone(),
            severity,
            message: event.message.clone(),
        }
    }

    /// The event for a design whose PLC alarms are `alarms` (upper-case name → row binding):
    /// none when it is another design's alarm.
    pub fn for_alarms(
        event: &plc_runtime_client::alarms::AlarmEvent,
        alarms: &BTreeMap<String, String>,
    ) -> Option<Self> {
        let binding = if event.alarm.is_empty() {
            if alarms.is_empty() {
                return None;
            }
            String::new()
        } else {
            alarms.get(&event.alarm.to_ascii_uppercase())?.clone()
        };
        Some(Self::from_plc(event, binding))
    }

    /// The event in the words of the HMI.
    pub fn event_label(&self) -> &'static str {
        match self.event.as_str() {
            "raised" => "Raised",
            "cleared" => "Cleared",
            "acknowledged" => "Acknowledged",
            "suppressed" => "Left out",
            "erased" => "Erased",
            _ => "Unknown",
        }
    }

    /// The message shown: the alarm row's in `language`, else the PLC's message, else the name.
    pub fn text<'a>(&'a self, rows: &'a [DataRow], language: &str) -> &'a str {
        let row = (!self.binding.is_empty())
            .then(|| rows.iter().find(|row| row.binding.trim().eq_ignore_ascii_case(&self.binding)))
            .flatten();
        match row {
            Some(row) => row.label_in(language),
            None if !self.message.is_empty() => &self.message,
            None => &self.alarm,
        }
    }

    /// Whether an alarm list with these rows shows the event: its own alarms, and the note
    /// that changes were left out.
    pub fn shown_with(&self, rows: &[DataRow]) -> bool {
        self.binding.is_empty()
            || rows
                .iter()
                .any(|row| row.plc && row.binding.trim().eq_ignore_ascii_case(&self.binding))
    }
}

/// The PLC's alarm history as an HMI client holds it, and whether its alarm lists show it in
/// place of the current alarms.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlcHistory {
    pub shown: bool,
    /// The gateway reads a history from the PLC.
    pub available: bool,
    /// Why there is none, or what is going on.
    pub message: Option<String>,
    /// Oldest first, at most [`PlcHistory::KEPT`].
    pub events: Vec<HistoryEvent>,
}

impl PlcHistory {
    /// Events a client keeps and the gateway sends at once.
    pub const KEPT: usize = 500;

    /// The newest event's `seq` (0: none), for asking only what is new.
    pub fn after(&self) -> u64 {
        self.events.last().map_or(0, |event| event.seq)
    }

    /// Takes a `history` message: `full` replaces what is held, else the events are added.
    pub fn apply(&mut self, available: bool, full: bool, events: Vec<HistoryEvent>, message: Option<String>) {
        self.available = available;
        self.message = message;
        if full {
            self.events.clear();
        }
        let after = self.after();
        self.events.extend(events.into_iter().filter(|event| full || event.seq > after));
        // The history was erased on the PLC: what came before is gone there too.
        if let Some(erased) = self.events.iter().rposition(|event| event.event == "erased") {
            self.events.drain(..erased);
        }
        let over = self.events.len().saturating_sub(Self::KEPT);
        self.events.drain(..over);
    }

    /// The events an alarm list with these rows shows, newest first.
    pub fn shown_with<'a>(&'a self, rows: &'a [DataRow]) -> impl Iterator<Item = &'a HistoryEvent> {
        self.events.iter().rev().filter(move |event| event.shown_with(rows))
    }
}

/// The PLC alarms of a design's alarm lists by their name in the PLC's alarm history (upper
/// case), with the row's binding.
pub fn plc_alarms_of(design: &Design) -> BTreeMap<String, String> {
    design
        .widgets
        .iter()
        .filter(|widget| widget.preset.kind == Kind::AlarmList)
        .flat_map(|widget| &widget.preset.rows)
        .filter(|row| row.plc)
        .filter_map(|row| plc_alarm_name(&row.binding).map(|name| (name.to_ascii_uppercase(), row.binding.trim().to_owned())))
        .collect()
}

/// A history time as the HMI shows it: `MM-DD HH:MM:SS` in local time.
pub fn history_time(ms: u64) -> String {
    local_text_of(ms).get(5..).unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visu_design::{Preset, Widget};

    #[test]
    fn dates_go_both_ways_and_local_text_is_a_timestamp() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2026, 12, 7), 20_794);
        assert_eq!(civil_text(20_794 * 86_400 + 3661), "2026-12-07 01:01:01");
        assert_eq!(civil_text(days_from_civil(2024, 2, 29) * 86_400), "2024-02-29 00:00:00");
        let now = local_text_of(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64);
        // Within a couple of seconds of the local clock (the minute may tick over).
        assert_eq!(&now[..13], &local_timestamp()[..13]);
    }
    use std::cell::RefCell;

    struct Signals(RefCell<BTreeMap<&'static str, &'static str>>);

    impl SignalSource for Signals {
        fn signal(&self, binding: &str) -> WidgetSignal<'_> {
            match self.0.borrow().get(binding) {
                Some(value) => WidgetSignal::Text(value),
                None => WidgetSignal::Missing,
            }
        }

        fn live(&self) -> bool {
            true
        }
    }

    #[test]
    fn alarms_latch_until_normal_and_acknowledged() {
        let mut design = Design::default();
        let mut list = Widget::new(Preset::builtin(Kind::AlarmList), 0, design.canvas);
        list.preset.rows = ["Tank", "Pump", ""]
            .map(|binding| DataRow {
                label: format!("{binding} alarm"),
                binding: binding.into(),
                ..Default::default()
            })
            .to_vec();
        design.widgets.push(list);
        let row = |index: usize| design.widgets[0].preset.rows[index].clone();
        let signals = Signals(RefCell::new(BTreeMap::from([
            ("Tank", "On"),
            ("Pump", "Off"),
        ])));
        let mut tracker = AlarmTracker::default();
        let status = |tracker: &AlarmTracker, index| {
            tracker
                .entry(&row(index))
                .map(|entry| (entry.since.clone(), entry.status))
        };

        tracker.update(&design, &signals, "10:00:00");
        assert_eq!(
            status(&tracker, 0),
            Some(("10:00:00".into(), AlarmStatus::Active))
        );
        assert_eq!(status(&tracker, 1), None);
        assert_eq!(status(&tracker, 2), None);
        tracker.update(&design, &signals, "10:00:05");
        assert_eq!(status(&tracker, 0).unwrap().0, "10:00:00");

        signals.0.borrow_mut().insert("Tank", "Off");
        tracker.update(&design, &signals, "10:01:00");
        assert_eq!(status(&tracker, 0).unwrap().1, AlarmStatus::Cleared);
        signals.0.borrow_mut().insert("Tank", "1");
        tracker.update(&design, &signals, "10:02:00");
        assert_eq!(
            status(&tracker, 0),
            Some(("10:02:00".into(), AlarmStatus::Active))
        );
        assert_eq!(tracker.unacknowledged(), 1);

        tracker.acknowledge_all();
        assert_eq!(status(&tracker, 0).unwrap().1, AlarmStatus::Acknowledged);
        assert_eq!(tracker.unacknowledged(), 0);
        signals.0.borrow_mut().insert("Tank", "Off");
        tracker.update(&design, &signals, "10:03:00");
        assert_eq!(status(&tracker, 0), None);

        signals.0.borrow_mut().insert("Pump", "On");
        tracker.update(&design, &signals, "10:04:00");
        signals.0.borrow_mut().insert("Pump", "Off");
        tracker.update(&design, &signals, "10:05:00");
        tracker.acknowledge_all();
        assert_eq!(status(&tracker, 1), None);

        signals.0.borrow_mut().insert("Pump", "On");
        tracker.update(&design, &signals, "10:06:00");
        design.widgets.clear();
        tracker.update(&design, &signals, "10:07:00");
        assert_eq!(tracker.unacknowledged(), 0);
    }

    #[test]
    fn local_clock_is_formatted_as_hours_minutes_and_seconds() {
        let clock = local_clock();
        let parts: Vec<u32> = clock.split(':').map(|part| part.parse().unwrap()).collect();
        assert_eq!(clock.len(), 8);
        assert!(parts[0] < 24 && parts[1] < 60 && parts[2] < 61);
        let stamp = local_timestamp();
        assert_eq!(stamp.len(), 19);
        assert!(stamp.starts_with("20") && &stamp[4..5] == "-" && &stamp[10..11] == " ");
    }
}
