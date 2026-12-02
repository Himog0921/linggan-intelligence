//! Failed-login throttling for the internet-facing login route.
//!
//! The window is per process and deliberately not persisted: a restart forgets counters, which
//! only ever relaxes the limit.  Keys are the normalized email and, behind the Cloudflare tunnel,
//! the connecting client address.  Successful sign-in clears only the email key so a shared office
//! address is not punished for one colleague's typo.
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};

pub(super) const WINDOW: Duration = Duration::from_secs(15 * 60);
pub(super) const MAX_FAILURES_PER_ACCOUNT: u32 = 10;
pub(super) const MAX_FAILURES_PER_CLIENT: u32 = 50;
const MAX_TRACKED_KEYS: usize = 10_000;

#[derive(Clone, Copy)]
struct Window {
    started: Instant,
    failures: u32,
}

#[derive(Default)]
pub(super) struct LoginThrottle {
    windows: HashMap<String, Window>,
}

pub(super) struct Keys {
    pub(super) account: String,
    pub(super) client: Option<String>,
}

impl Keys {
    pub(super) fn new(email: &str, client: Option<&str>) -> Self {
        Self {
            account: format!("account:{email}"),
            client: client
                .map(str::trim)
                .filter(|value| !value.is_empty() && value.len() <= 64)
                .map(|value| format!("client:{value}")),
        }
    }
}

impl LoginThrottle {
    /// Returns how long the caller must wait when either key is exhausted.
    pub(super) fn retry_after(&mut self, keys: &Keys, now: Instant) -> Option<Duration> {
        let account = self.blocked(&keys.account, MAX_FAILURES_PER_ACCOUNT, now);
        let client = keys
            .client
            .as_deref()
            .and_then(|key| self.blocked(key, MAX_FAILURES_PER_CLIENT, now));
        account.into_iter().chain(client).max()
    }

    pub(super) fn record_failure(&mut self, keys: &Keys, now: Instant) {
        if self.windows.len() >= MAX_TRACKED_KEYS {
            self.windows
                .retain(|_, window| now.duration_since(window.started) < WINDOW);
        }
        for key in std::iter::once(&keys.account).chain(keys.client.as_ref()) {
            let window = self.windows.entry(key.clone()).or_insert(Window {
                started: now,
                failures: 0,
            });
            if now.duration_since(window.started) >= WINDOW {
                *window = Window {
                    started: now,
                    failures: 0,
                };
            }
            window.failures = window.failures.saturating_add(1);
        }
    }

    pub(super) fn record_success(&mut self, keys: &Keys) {
        self.windows.remove(&keys.account);
    }

    fn blocked(&mut self, key: &str, limit: u32, now: Instant) -> Option<Duration> {
        let window = *self.windows.get(key)?;
        let elapsed = now.duration_since(window.started);
        if elapsed >= WINDOW {
            self.windows.remove(key);
            return None;
        }
        (window.failures >= limit).then(|| WINDOW - elapsed)
    }
}

static THROTTLE: LazyLock<Mutex<LoginThrottle>> = LazyLock::new(Default::default);

pub(super) fn retry_after(keys: &Keys) -> Option<Duration> {
    THROTTLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .retry_after(keys, Instant::now())
}

pub(super) fn record_failure(keys: &Keys) {
    THROTTLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .record_failure(keys, Instant::now());
}

pub(super) fn record_success(keys: &Keys) {
    THROTTLE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .record_success(keys);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_is_blocked_after_limit_and_released_after_window() {
        let mut throttle = LoginThrottle::default();
        let keys = Keys::new("member@example.test", None);
        let start = Instant::now();
        for _ in 0..MAX_FAILURES_PER_ACCOUNT - 1 {
            throttle.record_failure(&keys, start);
        }
        assert_eq!(throttle.retry_after(&keys, start), None);
        throttle.record_failure(&keys, start);
        let wait = throttle.retry_after(&keys, start + Duration::from_secs(60)).unwrap();
        assert_eq!(wait, WINDOW - Duration::from_secs(60));
        assert_eq!(throttle.retry_after(&keys, start + WINDOW), None);
    }

    #[test]
    fn success_clears_account_but_not_shared_client() {
        let mut throttle = LoginThrottle::default();
        let now = Instant::now();
        for index in 0..MAX_FAILURES_PER_CLIENT {
            let keys = Keys::new(&format!("m{index}@example.test"), Some("203.0.113.9"));
            throttle.record_failure(&keys, now);
        }
        let other = Keys::new("fresh@example.test", Some("203.0.113.9"));
        assert!(throttle.retry_after(&other, now).is_some());
        throttle.record_success(&other);
        assert!(throttle.retry_after(&other, now).is_some());
        let elsewhere = Keys::new("fresh@example.test", Some("198.51.100.1"));
        assert_eq!(throttle.retry_after(&elsewhere, now), None);
    }

    #[test]
    fn blank_or_oversized_client_values_are_ignored() {
        assert!(Keys::new("a@b.c", Some("  ")).client.is_none());
        assert!(Keys::new("a@b.c", Some(&"x".repeat(65))).client.is_none());
        assert_eq!(
            Keys::new("a@b.c", Some("203.0.113.9")).client.as_deref(),
            Some("client:203.0.113.9")
        );
    }
}
