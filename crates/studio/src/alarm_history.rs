//! The PLC's alarm history in Studio (Studio 0.999.198, runtime v0.43.0): the events the
//! runtime keeps for the alarms of the Alarm Configuration, fetched over the connection and
//! shown in the alarm editor, newest first. Only what is new is asked for after the first
//! read (`after` = the last `seq` seen), every few seconds while the editor shows it.
use plc_runtime_client::alarms::{
    AlarmErase, AlarmEvent, AlarmHistory, ALARM_ERASE_METHOD, ALARM_HISTORY_METHOD, EVENT_ERASED,
    MAX_KEEP,
};
use plc_studio::visu_alarms::{HistoryEvent, PlcHistory};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How often the history is asked again while it is shown.
pub const REFRESH: Duration = Duration::from_secs(5);
/// A request without an answer after this long is given up.
const TIMEOUT: Duration = Duration::from_secs(10);

/// The history as Studio last read it.
#[derive(Debug, Default)]
pub struct HistoryView {
    pub events: Vec<AlarmEvent>,
    after: u64,
    /// The running program brought alarms (none: not read yet).
    pub configured: Option<bool>,
    pub alarms: u32,
    /// The runtime's word on why the alarms are not watched.
    pub message: Option<String>,
    pub error: Option<String>,
    waiting: Option<Instant>,
    asked: Option<Instant>,
    /// The connection the events came from.
    endpoint: String,
    pub filter: String,
    /// The PLC has more after what was read: asked again at once, and the CSV waits for it.
    more: bool,
    /// An erase sent and not answered yet.
    erasing: bool,
    /// What the last erase did.
    pub notice: Option<String>,
}

impl HistoryView {
    /// Starts over when the connection is to another PLC.
    pub fn for_endpoint(&mut self, endpoint: &str) {
        if self.endpoint != endpoint {
            let filter = std::mem::take(&mut self.filter);
            *self = Self {
                endpoint: endpoint.into(),
                filter,
                ..Self::default()
            };
        }
    }

    /// Asks again at the next chance.
    pub fn ask_now(&mut self) {
        self.asked = None;
    }

    /// The params of the next request, when one is due.
    pub fn request(&mut self, now: Instant) -> Option<(&'static str, serde_json::Value)> {
        if self
            .waiting
            .is_some_and(|since| now.duration_since(since) < TIMEOUT)
        {
            return None;
        }
        if self
            .asked
            .is_some_and(|at| now.duration_since(at) < REFRESH)
        {
            return None;
        }
        self.waiting = Some(now);
        self.asked = Some(now);
        Some((
            ALARM_HISTORY_METHOD,
            serde_json::json!({"after": self.after}),
        ))
    }

    pub fn receive(&mut self, result: Result<serde_json::Value, String>) {
        self.waiting = None;
        let history = result.and_then(|value| {
            serde_json::from_value::<AlarmHistory>(value).map_err(|e| e.to_string())
        });
        match history {
            Ok(history) => {
                self.error = None;
                self.configured = Some(history.configured);
                self.alarms = history.alarms;
                self.message = history.message;
                if history.last < self.after {
                    // Another history (a new PLC, or its file was removed): read it from the start.
                    self.events.clear();
                    self.after = 0;
                    self.asked = None;
                    self.more = true;
                    return;
                }
                self.more = history.more;
                if let Some(last) = history.events.last() {
                    self.after = last.seq;
                }
                self.events.extend(history.events);
                // An erase on the PLC (runtime v0.44.0): what came before it is gone there too.
                if let Some(erased) = self.events.iter().rposition(|e| e.event == EVENT_ERASED) {
                    self.events.drain(..erased);
                }
                let over = self.events.len().saturating_sub(MAX_KEEP as usize);
                self.events.drain(..over);
                if history.more {
                    self.asked = None;
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Everything the PLC keeps has been read, so a CSV holds all of it.
    pub fn complete(&self) -> bool {
        self.configured.is_some() && !self.more
    }

    /// The erase request (runtime v0.44.0), unless one is on its way.
    pub fn erase_request(&mut self) -> Option<(&'static str, serde_json::Value)> {
        if std::mem::replace(&mut self.erasing, true) {
            return None;
        }
        self.notice = None;
        Some((ALARM_ERASE_METHOD, serde_json::json!({})))
    }

    pub fn erasing(&self) -> bool {
        self.erasing
    }

    /// The answer to an erase: the history is read again, now with the `erased` event.
    pub fn erased(&mut self, result: Result<serde_json::Value, String>) {
        self.erasing = false;
        match result.and_then(|value| {
            serde_json::from_value::<AlarmErase>(value).map_err(|e| e.to_string())
        }) {
            Ok(erase) => {
                self.notice = Some(crate::i18n::format(
                    "{} events erased on the PLC.",
                    &[&erase.erased.to_string()],
                ));
                self.asked = None;
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// The events shown, newest first, that match the filter (alarm, event or message).
    pub fn shown(&self) -> Vec<&AlarmEvent> {
        let filter = self.filter.trim().to_lowercase();
        self.events
            .iter()
            .rev()
            .filter(|event| {
                filter.is_empty()
                    || event.alarm.to_lowercase().contains(&filter)
                    || event.message.to_lowercase().contains(&filter)
                    || event.event.contains(&filter)
                    || event_text(&event.event).to_lowercase().contains(&filter)
            })
            .collect()
    }

    /// The history as the Visu preview shows it (Studio 0.999.200): the events of the design's
    /// PLC alarms (`alarms`: upper-case name → row binding), newest kept, in the words of the
    /// HMI (English, as the panels).
    pub fn plc_history(&self, alarms: &BTreeMap<String, String>) -> PlcHistory {
        let mut events: Vec<HistoryEvent> = self
            .events
            .iter()
            .rev()
            .filter_map(|event| HistoryEvent::for_alarms(event, alarms))
            .take(PlcHistory::KEPT)
            .collect();
        events.reverse();
        let (available, message) = match (&self.error, self.configured) {
            (Some(error), _) => (false, Some(error.clone())),
            (None, None) => (
                false,
                Some("Reading the alarm history from the PLC…".to_owned()),
            ),
            (None, Some(false)) => (
                true,
                Some(self.message.clone().unwrap_or_else(|| {
                    "The program on the PLC has no alarm configuration.".to_owned()
                })),
            ),
            (None, Some(true)) => (true, None),
        };
        PlcHistory {
            shown: false,
            available,
            message,
            events,
        }
    }

    /// The events as CSV (semicolons, as the other CSV files of Studio), oldest first.
    pub fn csv(&self) -> String {
        let quote = |text: &str| {
            if text.contains([';', '"', '\n', '\r']) {
                format!("\"{}\"", text.replace('"', "\"\""))
            } else {
                text.to_owned()
            }
        };
        let mut text = String::from("Seq;Time;Alarm;Event;Severity;Message\r\n");
        for event in &self.events {
            text.push_str(&format!(
                "{};{};{};{};{};{}\r\n",
                event.seq,
                plc_studio::visu_alarms::local_text_of(event.time_ms),
                quote(&event.alarm),
                event.event,
                event.severity,
                quote(&event.message)
            ));
        }
        text
    }
}

/// An event's kind in the user's language.
pub fn event_text(event: &str) -> &'static str {
    crate::i18n::tr(match event {
        plc_runtime_client::alarms::EVENT_RAISED => "Raised",
        plc_runtime_client::alarms::EVENT_CLEARED => "Cleared",
        plc_runtime_client::alarms::EVENT_ACKNOWLEDGED => "Acknowledged",
        plc_runtime_client::alarms::EVENT_SUPPRESSED => "Left out",
        EVENT_ERASED => "Erased",
        _ => "Unknown",
    })
}

/// A severity number (1 info … 4 high) in the user's language.
pub fn severity_text(severity: u8) -> &'static str {
    use plc_studio::visu_design::Severity;
    let severity = match severity {
        4 => Severity::High,
        3 => Severity::Medium,
        2 => Severity::Low,
        1 => Severity::Info,
        _ => return "",
    };
    crate::i18n::tr(severity.label())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn event(seq: u64, alarm: &str, kind: &str) -> serde_json::Value {
        json!({"seq": seq, "time_ms": 1_765_101_600_000u64 + seq * 1000, "alarm": alarm, "event": kind, "severity": 4, "message": format!("{alarm}; high")})
    }

    #[test]
    fn only_the_new_events_are_asked_for_and_another_history_is_read_anew() {
        let mut view = HistoryView::default();
        view.for_endpoint("plc:4840");
        let start = Instant::now();
        let (method, params) = view.request(start).unwrap();
        assert_eq!(
            (method, params),
            (ALARM_HISTORY_METHOD, json!({"after": 0}))
        );
        // Waiting for the answer: nothing more is asked.
        assert!(view.request(start).is_none());
        view.receive(Ok(json!({"configured": true, "alarms": 2, "last": 3, "events": [event(1, "Tank", "raised"), event(2, "Pump", "raised")], "more": true})));
        // More to come: asked again at once, after the last seen.
        assert_eq!(view.request(start).unwrap().1, json!({"after": 2}));
        view.receive(Ok(json!({"configured": true, "alarms": 2, "last": 3, "events": [event(3, "Tank", "cleared")]})));
        assert!(view.request(start + Duration::from_secs(1)).is_none());
        assert_eq!(
            view.request(start + REFRESH).unwrap().1,
            json!({"after": 3})
        );
        view.receive(Ok(
            json!({"configured": true, "alarms": 2, "last": 3, "events": []}),
        ));
        assert_eq!(
            (view.configured, view.alarms, view.events.len()),
            (Some(true), 2, 3)
        );
        let shown: Vec<_> = view.shown().iter().map(|e| e.seq).collect();
        assert_eq!(shown, [3, 2, 1]);
        view.filter = "pump".into();
        assert_eq!(view.shown().len(), 1);
        view.filter.clear();
        let csv = view.csv();
        assert!(
            csv.starts_with("Seq;Time;Alarm;Event;Severity;Message\r\n1;"),
            "{csv}"
        );
        assert!(csv.contains(";Tank;raised;4;\"Tank; high\"\r\n"), "{csv}");

        // The PLC's history started over (last below what was read): read from the start.
        view.receive(Ok(
            json!({"configured": true, "alarms": 1, "last": 1, "events": []}),
        ));
        assert!(view.events.is_empty());
        assert_eq!(
            view.request(start + REFRESH).unwrap().1,
            json!({"after": 0})
        );
        view.receive(Err("Not connected".into()));
        assert_eq!(view.error.as_deref(), Some("Not connected"));
        // The Visu preview: the events of its own alarms, the note of left-out changes, and
        // what the reading says.
        view.receive(Ok(json!({"configured": true, "alarms": 2, "last": 3, "events": [event(1, "Tank", "raised"), event(2, "Pump", "raised"), {"seq": 3, "time_ms": 1u64, "alarm": "", "event": "suppressed", "severity": 0, "message": "5 left out"}]})));
        let alarms = BTreeMap::from([("TANK".to_owned(), "Main.Alarm_Tank_Active".to_owned())]);
        let shown = view.plc_history(&alarms);
        assert!(shown.available && shown.message.is_none());
        let seen: Vec<_> = shown
            .events
            .iter()
            .map(|e| (e.seq, e.binding.as_str()))
            .collect();
        assert_eq!(seen, [(1, "Main.Alarm_Tank_Active"), (3, "")]);
        view.receive(Err("Not connected".into()));
        assert_eq!(
            view.plc_history(&alarms).message.as_deref(),
            Some("Not connected")
        );
        // Read in parts: the CSV waits until the PLC has nothing more.
        assert!(view.complete());
        // An erase on the PLC: the answer, and then the erased event drops what came before.
        let (method, _) = view.erase_request().unwrap();
        assert_eq!(method, ALARM_ERASE_METHOD);
        assert!(view.erase_request().is_none(), "one at a time");
        view.erased(Ok(json!({"erased": 3, "seq": 4})));
        assert!(view.notice.is_some() && !view.erasing());
        view.receive(Ok(json!({"configured": true, "alarms": 2, "last": 5, "more": true, "events": [{"seq": 4, "time_ms": 9u64, "alarm": "", "event": "erased", "severity": 0, "message": "3 events erased by lab"}]})));
        assert!(!view.complete());
        let seqs: Vec<_> = view.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, [4]);
        view.receive(Ok(json!({"configured": true, "alarms": 2, "last": 5, "events": [event(5, "Tank", "raised")]})));
        assert!(view.complete() && view.events.len() == 2);
        // Another PLC: nothing of the first is kept, but the filter is.
        view.filter = "x".into();
        view.for_endpoint("other:4840");
        assert!(view.events.is_empty() && view.error.is_none() && view.filter == "x");
    }
}
