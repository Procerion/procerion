//! `runtime.subscribe` for OpenPLC. The debug protocol has no push, so the adapter samples
//! each subscription with the same reads as `runtime.read`, between requests from the
//! host, and sends the values that changed. The sampling itself is shared
//! ([`plc_runtime_client::Sampler`]).
use plc_runtime_client::{
    ReadRequest, ReadResult, RpcError, Sampler, SubscribeRequest, SubscribeResult, Update,
};
use std::time::Instant;

/// Shortest interval the adapter samples at. One sample of 64 symbols is one debug request.
pub const MIN_INTERVAL_MS: u32 = 50;
/// Active subscriptions per adapter process.
pub const MAX_SUBSCRIPTIONS: usize = 8;

pub struct Subscriptions(Sampler);

impl Default for Subscriptions {
    fn default() -> Self {
        Self(Sampler::new(
            MIN_INTERVAL_MS,
            MAX_SUBSCRIPTIONS,
            crate::variables::MAX_SYMBOLS as usize,
            procerion_i18n::tr("The adapter"),
        ))
    }
}

impl Subscriptions {
    pub fn subscribe(
        &mut self,
        request: SubscribeRequest,
        now: Instant,
    ) -> Result<SubscribeResult, RpcError> {
        self.0.subscribe(request, now)
    }

    pub fn unsubscribe(&mut self, id: &str) {
        self.0.unsubscribe(id)
    }

    pub fn clear(&mut self) {
        self.0.clear()
    }

    /// When the next sample is due, if any subscription is active.
    pub fn next_due(&self) -> Option<Instant> {
        self.0.next_due()
    }

    /// Samples every due subscription and returns the updates to send. A failed read ends
    /// its subscription with an update that carries the error.
    pub fn sample(
        &mut self,
        now: Instant,
        read: impl FnMut(&ReadRequest) -> Result<ReadResult, RpcError>,
    ) -> Vec<Update> {
        self.0.sample(now, read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plc_runtime_client::{Change, ErrorKind, IecValue, Reading, Symbol};
    use serde_json::json;
    use std::time::Duration;

    fn request(id: &str, interval_ms: u32) -> SubscribeRequest {
        SubscribeRequest {
            subscription: id.into(),
            program: "a".repeat(32),
            symbols: vec![
                Symbol {
                    path: "RES0.MAIN.RUN".into(),
                    kind: "BOOL".into(),
                    address: json!({"array":0,"element":1}),
                },
                Symbol {
                    path: "RES0.MAIN.LEVEL".into(),
                    kind: "REAL".into(),
                    address: json!({"array":0,"element":2}),
                },
            ],
            interval_ms,
            heartbeat: false,
        }
    }

    fn reply(request: &ReadRequest, run: bool, level: f32) -> ReadResult {
        ReadResult {
            program: request.program.clone(),
            values: vec![
                Reading {
                    path: request.symbols[0].path.clone(),
                    value: IecValue::Bool(run),
                    quality: None,
                    quality_text: None,
                },
                Reading {
                    path: request.symbols[1].path.clone(),
                    value: IecValue::Real(level),
                    quality: None,
                    quality_text: None,
                },
            ],
            scans: None,
        }
    }

    #[test]
    fn first_update_is_complete_and_later_ones_carry_changes() {
        let start = Instant::now();
        let mut subscriptions = Subscriptions::default();
        let result = subscriptions.subscribe(request("w", 10), start).unwrap();
        assert_eq!(result.interval_ms, MIN_INTERVAL_MS);
        assert_eq!(subscriptions.next_due(), Some(start));
        let updates = subscriptions.sample(start, |r| Ok(reply(r, true, f32::NAN)));
        assert_eq!(updates.len(), 1);
        assert_eq!((updates[0].seq, updates[0].values.len()), (1, 2));
        assert!(updates[0].validate().is_ok());
        let interval = Duration::from_millis(MIN_INTERVAL_MS.into());
        // Not due yet.
        assert!(subscriptions
            .sample(start + interval / 2, |_| panic!("not due"))
            .is_empty());
        // Unchanged values (NaN included) give no update and use no sequence number.
        assert!(subscriptions
            .sample(start + interval, |r| Ok(reply(r, true, f32::NAN)))
            .is_empty());
        // Three intervals later: two were missed.
        let updates = subscriptions.sample(start + interval * 4, |r| Ok(reply(r, false, f32::NAN)));
        assert_eq!(updates.len(), 1);
        assert_eq!(updates[0].seq, 2);
        assert_eq!(updates[0].skipped, 2);
        assert_eq!(
            updates[0].values,
            [Change {
                index: 0,
                value: IecValue::Bool(false)
            }]
        );
        assert_eq!(subscriptions.next_due(), Some(start + interval * 5));
    }

    #[test]
    fn errors_end_the_subscription_and_limits_are_enforced() {
        let now = Instant::now();
        let mut subscriptions = Subscriptions::default();
        subscriptions.subscribe(request("w", 100), now).unwrap();
        assert_eq!(
            subscriptions
                .subscribe(request("w", 100), now)
                .unwrap_err()
                .kind,
            Some(ErrorKind::InvalidRequest)
        );
        let updates = subscriptions.sample(now, |_| {
            Err(RpcError::new(ErrorKind::IdentityMismatch, "Nytt program"))
        });
        assert_eq!(updates.len(), 1);
        assert!(updates[0].validate().is_ok());
        assert_eq!(
            updates[0].error.as_ref().unwrap()["data"]["kind"],
            "identity_mismatch"
        );
        assert_eq!(subscriptions.next_due(), None);
        for i in 0..MAX_SUBSCRIPTIONS {
            subscriptions
                .subscribe(request(&format!("s{i}"), 100), now)
                .unwrap();
        }
        assert_eq!(
            subscriptions
                .subscribe(request("extra", 100), now)
                .unwrap_err()
                .kind,
            Some(ErrorKind::Busy)
        );
        subscriptions.unsubscribe("s0");
        subscriptions.unsubscribe("unknown");
        subscriptions.subscribe(request("extra", 100), now).unwrap();
        subscriptions.clear();
        assert_eq!(subscriptions.next_due(), None);
    }
}
