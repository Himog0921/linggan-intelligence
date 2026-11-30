//! Local alert channel policy: structured JSON log lines and the notification rate limit.
//! Delivery itself (pending episodes, sending, recording) lives in `delivery`.
use super::{delivery::Delivery, ledger::Transition};
use std::collections::{HashMap, VecDeque};
use std::time::Duration;
use tokio::time::Instant;

/// `off`, `0`, `false` or `disabled` turns the notification off; the JSON log stays.
pub const NOTIFY_ENV: &str = "LINGGAN_READINESS_NOTIFY";
/// One signal notifies at most once per this interval, even if it flaps.
pub const NOTIFY_SIGNAL_COOLDOWN: Duration = Duration::from_secs(30 * 60);
/// No more than this many notifications in any rolling hour across all signals.
pub const NOTIFY_MAX_PER_HOUR: usize = 6;

pub(super) fn enabled_by(value: Option<&str>, macos: bool) -> bool {
    macos
        && !value.is_some_and(|value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "off" | "0" | "false" | "disabled"
            )
        })
}

/// Whether this process may notify, and the in-process rate limit. What has been delivered
/// is not kept here but in the ledger, so a restart neither loses nor repeats an alert.
#[derive(Debug)]
pub struct Notifier {
    enabled: bool,
    last_by_signal: HashMap<String, Instant>,
    recent: VecDeque<Instant>,
}

impl Notifier {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_by_signal: HashMap::new(),
            recent: VecDeque::new(),
        }
    }

    pub fn from_environment() -> Self {
        let value = std::env::var(NOTIFY_ENV).ok();
        Self::new(enabled_by(value.as_deref(), cfg!(target_os = "macos")))
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub(super) fn mode(&self) -> &'static str {
        if self.enabled { "macos" } else { "off" }
    }

    /// Rate limit only; an admitted attempt counts against the limits whatever its outcome.
    pub(super) fn admit(&mut self, signal_key: &str, now: Instant) -> bool {
        if !self.enabled {
            return false;
        }
        while self
            .recent
            .front()
            .is_some_and(|sent| now.duration_since(*sent) >= Duration::from_secs(3600))
        {
            self.recent.pop_front();
        }
        if self.recent.len() >= NOTIFY_MAX_PER_HOUR {
            return false;
        }
        if self
            .last_by_signal
            .get(signal_key)
            .is_some_and(|sent| now.duration_since(*sent) < NOTIFY_SIGNAL_COOLDOWN)
        {
            return false;
        }
        self.last_by_signal.insert(signal_key.to_owned(), now);
        self.recent.push_back(now);
        true
    }
}

pub(super) fn transition_log(transition: &Transition) -> serde_json::Value {
    serde_json::json!({
        "event": "automation_readiness_transition",
        "signal": transition.signal_key,
        "revision": transition.signal_revision,
        "from": transition.from_state,
        "to": transition.to_state,
        "summary": transition.summary,
        "evidence": transition.evidence,
        "evaluator": transition.evaluator,
        "observedAt": transition.observed_at,
    })
}

pub(super) fn log_transition(transition: &Transition) {
    eprintln!("{}", transition_log(transition));
}

pub(super) fn log_delivery(delivery: &Delivery) {
    eprintln!(
        "{}",
        serde_json::json!({
            "event": "automation_readiness_notification",
            "signal": delivery.signal_key,
            "transitionRef": delivery.transition_ref,
            "outcome": delivery.outcome,
            "failureReason": delivery.failure_reason,
            "evaluator": delivery.evaluator,
        })
    );
}

/// Logs the first failure of a streak, then at most once per interval.
#[derive(Debug, Default)]
pub(super) struct LogThrottle {
    count: u64,
    last: Option<Instant>,
}

const LOG_INTERVAL: Duration = Duration::from_secs(15 * 60);

impl LogThrottle {
    pub(super) fn due(&mut self) -> bool {
        self.due_at(Instant::now())
    }

    pub(super) fn due_at(&mut self, now: Instant) -> bool {
        self.count += 1;
        if self
            .last
            .is_none_or(|last| now.duration_since(last) >= LOG_INTERVAL)
        {
            self.last = Some(now);
            return true;
        }
        false
    }

    pub(super) fn count(&self) -> u64 {
        self.count
    }

    pub(super) fn reset(&mut self) {
        self.count = 0;
        self.last = None;
    }
}
