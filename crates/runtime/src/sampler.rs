//! Plugin-side sampling for `runtime.subscribe`: each subscription is read at its interval,
//! and the values that changed become a `runtime.update`. Used by the OpenPLC adapter and by
//! the Procerion runtime's control port; the limits are theirs.
use crate::{
    check_reply, Change, ErrorKind, ReadRequest, ReadResult, RpcError, SubscribeRequest,
    SubscribeResult, Update,
};
use std::time::{Duration, Instant};

struct Active {
    request: SubscribeRequest,
    interval: Duration,
    due: Instant,
    seq: u64,
    skipped: u64,
    /// Values as last sent, compared as JSON so NaN equals NaN.
    last: Option<Vec<serde_json::Value>>,
    /// The scan count as last sent (v1.34).
    scans: Option<u64>,
}

pub struct Sampler {
    active: Vec<Active>,
    /// Shortest interval sampled at; shorter requests get this.
    min_interval_ms: u32,
    max_subscriptions: usize,
    max_symbols: usize,
    what: &'static str,
}

impl Sampler {
    /// `what` names the sampler in the busy message, for example «The adapter».
    pub fn new(
        min_interval_ms: u32,
        max_subscriptions: usize,
        max_symbols: usize,
        what: &'static str,
    ) -> Self {
        Self {
            active: Vec::new(),
            min_interval_ms,
            max_subscriptions,
            max_symbols,
            what,
        }
    }

    pub fn subscribe(
        &mut self,
        request: SubscribeRequest,
        now: Instant,
    ) -> Result<SubscribeResult, RpcError> {
        request
            .validate(self.max_symbols)
            .map_err(|error| RpcError::new(ErrorKind::InvalidRequest, error))?;
        if self
            .active
            .iter()
            .any(|a| a.request.subscription == request.subscription)
        {
            return Err(RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::tr("The subscription ID is already in use"),
            ));
        }
        if self.active.len() >= self.max_subscriptions {
            return Err(RpcError::new(
                ErrorKind::Busy,
                procerion_i18n::format("{} already has {} subscriptions", &[(self.what), &(self.max_subscriptions).to_string()]),
            ));
        }
        let interval_ms = request.interval_ms.max(self.min_interval_ms);
        let reply = SubscribeResult {
            subscription: request.subscription.clone(),
            program: request.program.clone(),
            interval_ms,
        };
        self.active.push(Active {
            request,
            interval: Duration::from_millis(interval_ms.into()),
            // The first sample follows the reply right away.
            due: now,
            seq: 0,
            skipped: 0,
            last: None,
            scans: None,
        });
        Ok(reply)
    }

    pub fn unsubscribe(&mut self, id: &str) {
        self.active.retain(|a| a.request.subscription != id);
    }

    pub fn clear(&mut self) {
        self.active.clear();
    }

    /// When the next sample is due, if any subscription is active.
    pub fn next_due(&self) -> Option<Instant> {
        self.active.iter().map(|a| a.due).min()
    }

    /// Samples every due subscription and returns the updates to send. A failed read ends
    /// its subscription with an update that carries the error.
    pub fn sample(
        &mut self,
        now: Instant,
        mut read: impl FnMut(&ReadRequest) -> Result<ReadResult, RpcError>,
    ) -> Vec<Update> {
        let mut updates = Vec::new();
        self.active.retain_mut(|active| {
            if active.due > now {
                return true;
            }
            // Intervals that passed while the sampler was busy were not sampled.
            let late = now.duration_since(active.due).as_nanos() / active.interval.as_nanos();
            active.skipped += late as u64;
            active.due += active.interval * (late as u32 + 1);
            let request = ReadRequest {
                program: active.request.program.clone(),
                symbols: active.request.symbols.clone(),
            };
            let values = read(&request).and_then(|reply| {
                check_reply(&request, &reply)?;
                Ok((reply.values, reply.scans))
            });
            active.seq += 1;
            match values {
                Ok((readings, scans)) => {
                    let json: Vec<_> = readings.iter().map(|r| r.value.to_json()).collect();
                    let changes: Vec<Change> = readings
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| {
                            active.last.as_ref().is_none_or(|last| last[*i] != json[*i])
                        })
                        .map(|(i, r)| Change {
                            index: i as u32,
                            value: r.value.clone(),
                        })
                        .collect();
                    // A heartbeat: the program ran scans since the last update, no value changed.
                    let beat = active.request.heartbeat && scans.is_some() && scans != active.scans;
                    if changes.is_empty() && !beat {
                        // Nothing to send; the number is used by the next update.
                        active.seq -= 1;
                    } else {
                        active.scans = scans;
                        updates.push(Update {
                            subscription: active.request.subscription.clone(),
                            seq: active.seq,
                            skipped: std::mem::take(&mut active.skipped),
                            program: Some(active.request.program.clone()),
                            values: changes,
                            error: None,
                            scans,
                        });
                        active.last = Some(json);
                    }
                    true
                }
                Err(error) => {
                    updates.push(Update {
                        subscription: active.request.subscription.clone(),
                        seq: active.seq,
                        skipped: std::mem::take(&mut active.skipped),
                        program: None,
                        values: Vec::new(),
                        error: Some(error.to_json()),
                        scans: None,
                    });
                    false
                }
            }
        });
        updates
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{IecValue, Reading, Symbol};

    fn request(heartbeat: bool) -> SubscribeRequest {
        SubscribeRequest {
            subscription: "hmi".into(),
            program: "p".into(),
            symbols: vec![Symbol { path: "A".into(), kind: "BOOL".into(), address: serde_json::json!(1) }],
            interval_ms: 100,
            heartbeat,
        }
    }

    fn reply(value: bool, scans: Option<u64>) -> ReadResult {
        ReadResult {
            program: "p".into(),
            values: vec![Reading { path: "A".into(), value: IecValue::Bool(value), quality: None, quality_text: None }],
            scans,
        }
    }

    /// Samples `replies` one interval apart and gives the updates of each sample.
    fn run(heartbeat: bool, replies: &[ReadResult]) -> Vec<Vec<Update>> {
        let mut sampler = Sampler::new(10, 4, 16, "Test");
        let start = Instant::now();
        sampler.subscribe(request(heartbeat), start).unwrap();
        replies
            .iter()
            .enumerate()
            .map(|(i, r)| sampler.sample(start + Duration::from_millis(100 * i as u64), |_| Ok(r.clone())))
            .collect()
    }

    #[test]
    fn a_heartbeat_goes_out_when_the_program_ran_also_without_changed_values() {
        let replies = [reply(true, Some(10)), reply(true, Some(20)), reply(true, Some(20)), reply(false, Some(30))];
        let updates = run(true, &replies);
        assert_eq!(updates[0][0].values.len(), 1);
        assert_eq!(updates[0][0].scans, Some(10));
        // Scans changed, the value did not: a heartbeat without values.
        assert_eq!((updates[1][0].seq, updates[1][0].values.len(), updates[1][0].scans), (2, 0, Some(20)));
        updates[1][0].validate().unwrap();
        // The program stood still: nothing.
        assert!(updates[2].is_empty());
        assert_eq!((updates[3][0].seq, updates[3][0].values.len(), updates[3][0].scans), (3, 1, Some(30)));
    }

    #[test]
    fn without_heartbeat_only_changed_values_go_out_and_carry_the_scans() {
        let replies = [reply(true, Some(10)), reply(true, Some(20)), reply(false, Some(30))];
        let updates = run(false, &replies);
        assert_eq!(updates[0][0].scans, Some(10));
        assert!(updates[1].is_empty());
        assert_eq!((updates[2][0].seq, updates[2][0].scans), (2, Some(30)));
        // A runtime before v1.34 gives no scans, and nothing changes for the host.
        let old = run(true, &[reply(true, None), reply(true, None)]);
        assert!(old[1].is_empty());
    }
}
