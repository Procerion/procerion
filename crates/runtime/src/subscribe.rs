//! Plugin API v1.6 `runtime.subscribe`: the plugin samples symbols at an interval and
//! sends the values that changed as `runtime.update` notifications.
//!
//! The first update of a subscription carries every symbol; later ones carry only
//! changes. `seq` counts updates from 1 without gaps, and `skipped` counts sampling
//! intervals the plugin missed since the previous update, so a short pulse may have been
//! lost. An update with `error` ends the subscription.
use crate::{valid_id, validate_symbols, ErrorKind, IecValue, RpcError, Symbol};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Instant,
};

pub const SUBSCRIBE_METHOD: &str = "runtime.subscribe";
pub const UNSUBSCRIBE_METHOD: &str = "runtime.unsubscribe";
pub const UPDATE_NOTIFICATION: &str = "runtime.update";
pub const MIN_INTERVAL_MS: u32 = 1;
pub const MAX_INTERVAL_MS: u32 = 60_000;

/// `runtime.subscribe` params. The host chooses the id, so updates can be routed even if
/// they arrive before the reply.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubscribeRequest {
    pub subscription: String,
    pub program: String,
    pub symbols: Vec<Symbol>,
    pub interval_ms: u32,
    /// An update each time the scan count changes, also without changed values (v1.34,
    /// capabilities.life): a host sees that the program runs, not only that values change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub heartbeat: bool,
}

impl SubscribeRequest {
    pub fn validate(&self, max_symbols: usize) -> Result<(), String> {
        valid_id(&self.subscription).map_err(|_| procerion_i18n::tr("Invalid subscription ID").to_string())?;
        validate_symbols(&self.program, &self.symbols, max_symbols)?;
        if !(MIN_INTERVAL_MS..=MAX_INTERVAL_MS).contains(&self.interval_ms) {
            return Err(procerion_i18n::format("The interval must be between {} and {} ms", &[&MIN_INTERVAL_MS.to_string(), &MAX_INTERVAL_MS.to_string()]));
        }
        let mut seen = std::collections::BTreeSet::new();
        for symbol in &self.symbols {
            if !seen.insert(symbol.path.to_ascii_lowercase()) {
                return Err(procerion_i18n::format("{} appears more than once in the subscription", &[&(symbol.path).to_string()]));
            }
        }
        Ok(())
    }
}

/// `runtime.subscribe` result. `interval_ms` is the interval the plugin samples at, never
/// shorter than requested.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SubscribeResult {
    pub subscription: String,
    pub program: String,
    pub interval_ms: u32,
}

/// `runtime.unsubscribe` params and result. Unknown ids succeed, because the plugin may
/// have ended the subscription just before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Unsubscribe {
    pub subscription: String,
}

/// One changed value; `index` is the symbol's position in the subscribe request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Change {
    pub index: u32,
    #[serde(flatten)]
    pub value: IecValue,
}

/// `runtime.update` notification params.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub subscription: String,
    pub seq: u64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub skipped: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Change>,
    /// Ends the subscription; the update has no values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
    /// The program's scans when the values were read (v1.34, capabilities.life). An update
    /// with scans and no values is a heartbeat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scans: Option<u64>,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

impl Update {
    /// Checks the update on its own. Sequence and completeness are checked against the
    /// subscription by the host.
    pub fn validate(&self) -> Result<(), String> {
        valid_id(&self.subscription).map_err(|_| procerion_i18n::tr("Invalid subscription ID").to_string())?;
        if self.seq == 0 {
            return Err(procerion_i18n::tr("The sequence number starts at 1").into());
        }
        match (&self.error, &self.program) {
            (Some(error), None) if self.values.is_empty() => {
                if error.get("code").is_some_and(Value::is_i64)
                    && error.get("message").is_some_and(Value::is_string)
                {
                    Ok(())
                } else {
                    Err(procerion_i18n::tr("The final update has no valid error").into())
                }
            }
            (None, Some(_)) if !self.values.is_empty() || self.scans.is_some() => Ok(()),
            _ => Err(procerion_i18n::tr("An update has either program and values, or only an error").into()),
        }
    }
}

/// Latest known state of a subscription, kept up to date by the client's reader thread.
#[derive(Clone, Debug, Default)]
pub struct SubscriptionState {
    /// One value per symbol, in subscribe order. `None` until the first update.
    pub values: Option<Vec<IecValue>>,
    /// Sequence number of the latest update, 0 before the first.
    pub seq: u64,
    /// Sampling intervals the plugin missed, summed over the subscription.
    pub skipped: u64,
    /// When the latest update arrived.
    pub updated: Option<Instant>,
    /// Why the subscription ended. No more updates follow.
    pub ended: Option<RpcError>,
    /// The program's scan count from the latest update that had one (v1.34).
    pub scans: Option<u64>,
    /// When the scan count last changed: the latest proof that the program runs.
    pub scans_changed: Option<Instant>,
}

type Waker = Arc<dyn Fn() + Send + Sync>;

struct Shared {
    program: String,
    kinds: Vec<String>,
    state: SubscriptionState,
    waker: Option<Waker>,
}

/// Host-side handle to an active subscription. Cheap to clone and safe to read from a GUI
/// thread; end it with [`crate::RpcClient::unsubscribe`].
#[derive(Clone)]
pub struct Subscription {
    id: String,
    interval_ms: u32,
    shared: Arc<Mutex<Shared>>,
}

impl std::fmt::Debug for Subscription {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscription")
            .field("id", &self.id)
            .field("interval_ms", &self.interval_ms)
            .finish()
    }
}

impl Subscription {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn program(&self) -> String {
        self.lock().program.clone()
    }
    /// The interval the plugin samples at.
    pub fn interval_ms(&self) -> u32 {
        self.interval_ms
    }
    pub fn state(&self) -> SubscriptionState {
        self.lock().state.clone()
    }
    /// Called from the reader thread after each update and when the subscription ends,
    /// for example to repaint a GUI. Keep it short.
    pub fn set_waker(&self, waker: impl Fn() + Send + Sync + 'static) {
        self.lock().waker = Some(Arc::new(waker));
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Subscriptions of one client, shared with its reader thread.
#[derive(Clone, Default)]
pub(crate) struct Registry {
    active: Arc<Mutex<HashMap<String, Subscription>>>,
}

impl Registry {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Subscription>> {
        self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn insert(&self, request: &SubscribeRequest) -> Result<Subscription, RpcError> {
        let mut active = self.lock();
        if active.contains_key(&request.subscription) {
            return Err(RpcError::new(
                ErrorKind::InvalidRequest,
                procerion_i18n::tr("The subscription ID is already in use"),
            ));
        }
        let subscription = Subscription {
            id: request.subscription.clone(),
            interval_ms: request.interval_ms,
            shared: Arc::new(Mutex::new(Shared {
                program: request.program.clone(),
                kinds: request.symbols.iter().map(|s| s.kind.clone()).collect(),
                state: SubscriptionState::default(),
                waker: None,
            })),
        };
        active.insert(request.subscription.clone(), subscription.clone());
        Ok(subscription)
    }

    pub(crate) fn confirm(&self, id: &str, interval_ms: u32) -> Option<Subscription> {
        let mut active = self.lock();
        let subscription = active.get_mut(id)?;
        subscription.interval_ms = interval_ms;
        Some(subscription.clone())
    }

    pub(crate) fn remove(&self, id: &str) -> Option<Subscription> {
        self.lock().remove(id)
    }

    /// Ends every subscription, for example when the plugin process is gone.
    pub(crate) fn end_all(&self, error: &RpcError) {
        let ended: Vec<_> = self.lock().drain().map(|(_, s)| s).collect();
        for subscription in ended {
            finish(&subscription, error.clone());
        }
    }

    /// Applies a `runtime.update` notification. Updates for unknown subscriptions are
    /// ignored: they may have been sent before an unsubscribe reached the plugin.
    pub(crate) fn apply(&self, params: Value) {
        let Ok(update) = serde_json::from_value::<Update>(params) else {
            return;
        };
        let Some(subscription) = self.lock().get(&update.subscription).cloned() else {
            return;
        };
        let outcome = apply(&subscription, &update);
        if let Err(error) = outcome {
            self.remove(&update.subscription);
            finish(&subscription, error);
        } else if update.error.is_some() {
            self.remove(&update.subscription);
        }
    }
}

pub(crate) fn finish(subscription: &Subscription, error: RpcError) {
    let waker = {
        let mut shared = subscription.lock();
        if shared.state.ended.is_none() {
            shared.state.ended = Some(error);
        }
        shared.waker.clone()
    };
    if let Some(waker) = waker {
        waker();
    }
}

/// Applies one update to `subscription`, or says why the plugin broke the contract.
fn apply(subscription: &Subscription, update: &Update) -> Result<(), RpcError> {
    let invalid = |message: String| RpcError::new(ErrorKind::Lost, message);
    update
        .validate()
        .map_err(|e| invalid(procerion_i18n::format("Invalid subscription update: {}", &[&e.to_string()])))?;
    let waker = {
        let mut shared = subscription.lock();
        if shared.state.ended.is_some() {
            return Ok(());
        }
        if update.seq != shared.state.seq + 1 {
            return Err(invalid(procerion_i18n::format("Subscription update {} came after {}; values may be missing", &[&(update.seq).to_string(), &(shared.state.seq).to_string()])));
        }
        if let Some(error) = &update.error {
            shared.state.seq = update.seq;
            shared.state.skipped += update.skipped;
            shared.state.ended = Some(RpcError::from_json(error));
        } else {
            if update.program.as_deref() != Some(shared.program.as_str()) {
                return Err(RpcError::new(
                    ErrorKind::IdentityMismatch,
                    procerion_i18n::tr("The runtime runs a different program than the subscription is for"),
                ));
            }
            let mut values = shared.state.values.clone().unwrap_or_default();
            let mut fresh: Vec<Option<IecValue>> = if values.is_empty() {
                vec![None; shared.kinds.len()]
            } else {
                values.drain(..).map(Some).collect()
            };
            for change in &update.values {
                let index = change.index as usize;
                if shared.kinds.get(index).map(String::as_str) != Some(change.value.type_name()) {
                    return Err(invalid(procerion_i18n::format("The update has an invalid index or type for symbol {}", &[&index.to_string()])));
                }
                fresh[index] = Some(change.value.clone());
            }
            let values: Option<Vec<_>> = fresh.into_iter().collect();
            let Some(values) = values else {
                return Err(invalid(
                    procerion_i18n::tr("The first subscription update has no values").into(),
                ));
            };
            shared.state.values = Some(values);
            if let Some(scans) = update.scans {
                if shared.state.scans != Some(scans) {
                    shared.state.scans_changed = Some(Instant::now());
                }
                shared.state.scans = Some(scans);
            }
            shared.state.seq = update.seq;
            shared.state.skipped += update.skipped;
            shared.state.updated = Some(Instant::now());
        }
        shared.waker.clone()
    };
    if let Some(waker) = waker {
        waker();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn symbol(path: &str, kind: &str) -> Symbol {
        Symbol {
            path: path.into(),
            kind: kind.into(),
            address: json!({"array": 0, "element": 1}),
        }
    }

    fn request() -> SubscribeRequest {
        SubscribeRequest {
            subscription: "watch-1".into(),
            program: "p1".into(),
            symbols: vec![symbol("A", "BOOL"), symbol("B", "LINT")],
            interval_ms: 100,
            heartbeat: false,
        }
    }

    #[test]
    fn requests_are_validated() {
        request().validate(512).unwrap();
        for invalid in [
            SubscribeRequest {
                subscription: "with space".into(),
                ..request()
            },
            SubscribeRequest {
                interval_ms: 0,
                ..request()
            },
            SubscribeRequest {
                symbols: vec![symbol("A", "BOOL"), symbol("a", "BOOL")],
                ..request()
            },
            SubscribeRequest {
                symbols: Vec::new(),
                ..request()
            },
        ] {
            assert!(invalid.validate(512).is_err(), "{invalid:?}");
        }
        assert!(request().validate(1).is_err());
    }

    #[test]
    fn updates_apply_in_order_and_end_on_error_or_gap() {
        let registry = Registry::default();
        let subscription = registry.insert(&request()).unwrap();
        assert!(registry.insert(&request()).is_err());
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = woken.clone();
        subscription.set_waker(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let update = |seq: u64, values: Value| json!({"subscription":"watch-1","seq":seq,"program":"p1","values":values});
        // The first update must carry every symbol.
        registry.apply(update(1, json!([{"index":0,"type":"BOOL","value":true}])));
        assert!(subscription.state().ended.is_some());
        assert!(registry.remove("watch-1").is_none());

        let subscription = registry.insert(&request()).unwrap();
        registry.apply(update(
            1,
            json!([{"index":0,"type":"BOOL","value":true},{"index":1,"type":"LINT","value":"7"}]),
        ));
        let mut changed = update(2, json!([{"index":1,"type":"LINT","value":"8"}]));
        changed["skipped"] = json!(3);
        registry.apply(changed);
        let state = subscription.state();
        assert_eq!(
            state.values,
            Some(vec![IecValue::Bool(true), IecValue::Lint(8)])
        );
        assert_eq!((state.seq, state.skipped), (2, 3));
        assert!(state.ended.is_none());
        // Ignored: unknown subscription, and a notification that does not parse.
        registry.apply(json!({"subscription":"other","seq":1,"program":"p1","values":[]}));
        registry.apply(json!({"nonsense":true}));
        assert_eq!(subscription.state().seq, 2);
        // A wrong type ends the subscription.
        registry.apply(update(3, json!([{"index":0,"type":"INT","value":1}])));
        assert_eq!(
            subscription.state().ended.unwrap().kind,
            Some(ErrorKind::Lost)
        );

        let subscription = registry.insert(&request()).unwrap();
        registry.apply(update(
            1,
            json!([{"index":0,"type":"BOOL","value":false},{"index":1,"type":"LINT","value":"1"}]),
        ));
        registry.apply(update(3, json!([{"index":0,"type":"BOOL","value":true}])));
        assert!(subscription.state().ended.is_some(), "gap in seq");

        let subscription = registry.insert(&request()).unwrap();
        registry.apply(json!({"subscription":"watch-1","seq":1,
            "error":{"code":-32000,"message":"Nytt program","data":{"kind":"identity_mismatch"}}}));
        let ended = subscription.state().ended.unwrap();
        assert_eq!(ended.kind, Some(ErrorKind::IdentityMismatch));
        assert!(registry.remove("watch-1").is_none());
        assert!(woken.load(std::sync::atomic::Ordering::SeqCst) >= 1);

        let subscription = registry.insert(&request()).unwrap();
        registry.end_all(&RpcError::new(ErrorKind::Lost, "borte"));
        assert!(subscription.state().ended.is_some());
        assert!(registry.remove("watch-1").is_none());
    }

    #[test]
    fn update_shape_is_checked() {
        let base = Update {
            subscription: "s".into(),
            seq: 1,
            skipped: 0,
            program: Some("p".into()),
            values: vec![Change {
                index: 0,
                value: IecValue::Int(4),
            }],
            error: None,
            scans: None,
        };
        base.validate().unwrap();
        assert_eq!(
            serde_json::to_value(&base).unwrap(),
            json!({"subscription":"s","seq":1,"program":"p","values":[{"index":0,"type":"INT","value":4}]})
        );
        for invalid in [
            Update {
                seq: 0,
                ..base.clone()
            },
            Update {
                values: Vec::new(),
                ..base.clone()
            },
            Update {
                error: Some(json!({"code":-32000,"message":"x"})),
                ..base.clone()
            },
            Update {
                program: None,
                values: Vec::new(),
                error: Some(json!({"message":"x"})),
                ..base.clone()
            },
        ] {
            assert!(invalid.validate().is_err(), "{invalid:?}");
        }
    }
}
