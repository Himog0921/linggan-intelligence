//! Failed-login throttling for the internet-facing login route.
//!
//! The window is per process and deliberately not persisted: a restart forgets counters, which
//! only ever relaxes the limit. Keys are a fixed-size digest of the normalized email and, behind
//! the Cloudflare tunnel, the connecting client address.  Successful sign-in clears only the email key so a shared office
//! address is not punished for one colleague's typo.  Each attempt reserves its slot before the
//! password is checked; a success or an unjudged attempt returns it.
use sha2::{Digest, Sha256};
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
            account: format!("account:{}", hex::encode(Sha256::digest(email.as_bytes()))),
            client: client
                .map(str::trim)
                .filter(|value| !value.is_empty() && value.len() <= 64)
                .map(|value| format!("client:{value}")),
        }
    }
}

impl LoginThrottle {
    /// Reserves one attempt for both keys before the password is checked, so a burst of parallel
    /// requests cannot all pass the limit.  Returns how long to wait when either key is exhausted.
    pub(super) fn begin(&mut self, keys: &Keys, now: Instant) -> Result<(), Duration> {
        let account = self.blocked(&keys.account, MAX_FAILURES_PER_ACCOUNT, now);
        let client = keys
            .client
            .as_deref()
            .and_then(|key| self.blocked(key, MAX_FAILURES_PER_CLIENT, now));
        if let Some(wait) = account.into_iter().chain(client).max() {
            return Err(wait);
        }
        self.make_room(now);
        for key in std::iter::once(&keys.account).chain(keys.client.as_ref()) {
            if !self.windows.contains_key(key) && self.windows.len() >= MAX_TRACKED_KEYS {
                // Every tracked key is currently locked out; do not grow without bound.
                continue;
            }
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
        Ok(())
    }

    /// The reserved attempt did not fail: forget the account's failures and return the client slot.
    pub(super) fn succeeded(&mut self, keys: &Keys) {
        self.windows.remove(&keys.account);
        self.release_client(keys);
    }

    /// The attempt could not be judged (storage unavailable): return both reserved slots.
    pub(super) fn abandoned(&mut self, keys: &Keys) {
        if let Some(window) = self.windows.get_mut(&keys.account) {
            window.failures = window.failures.saturating_sub(1);
        }
        self.release_client(keys);
    }

    fn release_client(&mut self, keys: &Keys) {
        if let Some(window) = keys.client.as_ref().and_then(|key| self.windows.get_mut(key)) {
            window.failures = window.failures.saturating_sub(1);
        }
    }

    fn make_room(&mut self, now: Instant) {
        if self.windows.len() < MAX_TRACKED_KEYS {
            return;
        }
        self.windows
            .retain(|_, window| now.duration_since(window.started) < WINDOW);
        if self.windows.len() >= MAX_TRACKED_KEYS {
            // Keep only keys that are currently locked out; partial counts are the cheapest loss.
            self.windows
                .retain(|key, window| window.failures >= limit_for(key));
        }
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

fn limit_for(key: &str) -> u32 {
    if key.starts_with("client:") {
        MAX_FAILURES_PER_CLIENT
    } else {
        MAX_FAILURES_PER_ACCOUNT
    }
}

static THROTTLE: LazyLock<Mutex<LoginThrottle>> = LazyLock::new(Default::default);

fn with<T>(action: impl FnOnce(&mut LoginThrottle) -> T) -> T {
    action(&mut THROTTLE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
}

pub(super) fn begin(keys: &Keys) -> Result<(), Duration> {
    with(|throttle| throttle.begin(keys, Instant::now()))
}

pub(super) fn record_success(keys: &Keys) {
    with(|throttle| throttle.succeeded(keys));
}

pub(super) fn abandon(keys: &Keys) {
    with(|throttle| throttle.abandoned(keys));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_keys_have_fixed_size_even_for_oversized_input() {
        let email = "a".repeat(128 * 1024);
        let first = Keys::new(&email, None);
        let other = Keys::new(&(email + "b"), None);
        assert_eq!(first.account.len(), "account:".len() + 64);
        assert_eq!(first.account.len(), other.account.len());
        assert_ne!(first.account, other.account);
    }

    #[test]
    fn account_is_blocked_after_limit_and_released_after_window() {
        let mut throttle = LoginThrottle::default();
        let keys = Keys::new("member@example.test", None);
        let start = Instant::now();
        for _ in 0..MAX_FAILURES_PER_ACCOUNT {
            assert!(throttle.begin(&keys, start).is_ok());
        }
        let wait = throttle.begin(&keys, start + Duration::from_secs(60)).unwrap_err();
        assert_eq!(wait, WINDOW - Duration::from_secs(60));
        assert!(throttle.begin(&keys, start + WINDOW).is_ok());
    }

    #[test]
    fn reservations_count_before_the_outcome_is_known() {
        // Parallel requests reserve before any password check finishes, so the burst is capped.
        let mut throttle = LoginThrottle::default();
        let keys = Keys::new("burst@example.test", None);
        let now = Instant::now();
        let admitted = (0..25).filter(|_| throttle.begin(&keys, now).is_ok()).count();
        assert_eq!(admitted, MAX_FAILURES_PER_ACCOUNT as usize);
    }

    #[test]
    fn success_clears_account_and_returns_only_its_own_client_slot() {
        let mut throttle = LoginThrottle::default();
        let now = Instant::now();
        for index in 0..MAX_FAILURES_PER_CLIENT {
            let keys = Keys::new(&format!("m{index}@example.test"), Some("203.0.113.9"));
            assert!(throttle.begin(&keys, now).is_ok());
        }
        let other = Keys::new("fresh@example.test", Some("203.0.113.9"));
        assert!(throttle.begin(&other, now).is_err(), "shared address exhausted");
        let last = Keys::new("m0@example.test", Some("203.0.113.9"));
        throttle.succeeded(&last);
        assert!(throttle.begin(&other, now).is_ok(), "one returned slot is usable again");
        let elsewhere = Keys::new("fresh@example.test", Some("198.51.100.1"));
        assert!(throttle.begin(&elsewhere, now).is_ok());
    }

    #[test]
    fn abandoned_attempts_do_not_count() {
        let mut throttle = LoginThrottle::default();
        let keys = Keys::new("db-down@example.test", None);
        let now = Instant::now();
        for _ in 0..(MAX_FAILURES_PER_ACCOUNT * 3) {
            assert!(throttle.begin(&keys, now).is_ok());
            throttle.abandoned(&keys);
        }
    }

    #[test]
    fn tracked_keys_stay_bounded_and_keep_locked_out_accounts() {
        let mut throttle = LoginThrottle::default();
        let now = Instant::now();
        let locked = Keys::new("locked@example.test", None);
        for _ in 0..MAX_FAILURES_PER_ACCOUNT {
            throttle.begin(&locked, now).unwrap();
        }
        for index in 0..(MAX_TRACKED_KEYS + 50) {
            let _ = throttle.begin(&Keys::new(&format!("k{index}@example.test"), None), now);
        }
        assert!(throttle.windows.len() <= MAX_TRACKED_KEYS);
        assert!(throttle.begin(&locked, now).is_err());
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
