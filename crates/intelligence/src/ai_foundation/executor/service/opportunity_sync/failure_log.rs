//! Opportunity projection failures are counted, not only printed once.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A failure streak is logged on its first failure, then at most once per interval with
/// the running count, so a stuck projection stays visible without flooding the log.
const FAILURE_LOG_INTERVAL: Duration = Duration::from_secs(10 * 60);

#[derive(Default)]
pub(super) struct FailureLog {
    consecutive: AtomicU64,
    total: AtomicU64,
    last_logged: std::sync::Mutex<Option<std::time::Instant>>,
}

impl FailureLog {
    /// Detail lines are allowed for the first failure of a streak and once per interval.
    pub(super) fn detail_due(&self) -> bool {
        self.consecutive.load(Ordering::Acquire) == 0
            || self
                .last_logged
                .lock()
                .map(|last| last.is_none_or(|at| at.elapsed() >= FAILURE_LOG_INTERVAL))
                .unwrap_or(true)
    }

    /// Counts one failure; returns `(consecutive, total)` when this one should be logged.
    pub(super) fn record(&self) -> Option<(u64, u64)> {
        let consecutive = self.consecutive.fetch_add(1, Ordering::AcqRel) + 1;
        let total = self.total.fetch_add(1, Ordering::AcqRel) + 1;
        let mut last = self
            .last_logged
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let now = std::time::Instant::now();
        let due = consecutive == 1
            || last.is_none_or(|at| now.duration_since(at) >= FAILURE_LOG_INTERVAL);
        if due {
            *last = Some(now);
        }
        due.then_some((consecutive, total))
    }

    /// Ends a streak; returns its length when there was one.
    pub(super) fn recover(&self) -> Option<u64> {
        let streak = self.consecutive.swap(0, Ordering::AcqRel);
        *self
            .last_logged
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()) = None;
        (streak != 0).then_some(streak)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_failure_is_counted_and_a_streak_is_logged_periodically() {
        let log = FailureLog::default();
        assert!(log.detail_due());
        assert_eq!(log.record(), Some((1, 1)));
        // Repeated failures inside the interval are counted but not printed again.
        assert_eq!(log.record(), None);
        assert_eq!(log.record(), None);
        assert!(!log.detail_due());
        *log.last_logged.lock().unwrap() = Some(std::time::Instant::now() - FAILURE_LOG_INTERVAL);
        assert!(log.detail_due());
        assert_eq!(log.record(), Some((4, 4)));
        assert_eq!(log.recover(), Some(4));
        assert_eq!(log.recover(), None);
        // A new streak starts loudly again; the lifetime total keeps counting.
        assert_eq!(log.record(), Some((1, 5)));
    }
}
