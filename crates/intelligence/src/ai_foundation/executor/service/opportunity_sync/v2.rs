//! Schedule ADHD snapshots separately from the v1 metric and card work.

use super::FailureLog;
use crate::{
    comment_study_source::ADHD_DOMAIN_REF,
    opportunity::{
        CommenterDigest, mark_v2_projection_pending, project_comment_mentions_for_domain,
        refresh_v2_snapshot,
    },
};
use linggan_contracts::ai_limits::AI_LIMITS;
use linggan_storage_postgres::Database;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tokio::{sync::Mutex, time::Instant};
use uuid::Uuid;

const INTERVAL: Duration = Duration::from_secs(60 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(60);

pub(super) struct SnapshotSchedule {
    requested: AtomicBool,
    next: Mutex<Deadlines>,
    failures: FailureLog,
}

struct Deadlines {
    hourly: Instant,
    retry: Option<Instant>,
}

impl SnapshotSchedule {
    pub(super) fn new() -> Self {
        Self {
            requested: AtomicBool::new(false),
            next: Mutex::new(Deadlines {
                hourly: Instant::now(),
                retry: None,
            }),
            failures: FailureLog::default(),
        }
    }

    pub(super) fn request(&self) {
        self.requested.store(true, Ordering::Release);
    }

    async fn take_due(&self, now: Instant) -> bool {
        let next = self.next.lock().await;
        if next.retry.is_some_and(|retry| now < retry) {
            return false;
        }
        let requested = self.requested.swap(false, Ordering::AcqRel);
        requested || next.retry.is_some() || now >= next.hourly
    }

    async fn defer(&self, reason: &str, now: Instant) {
        self.next.lock().await.retry = Some(now + RETRY_INTERVAL);
        if let Some((consecutive, total)) = self.failures.record() {
            eprintln!(
                "opportunity v2 snapshot deferred: consecutive_failures={consecutive} total_failures={total}: {reason}"
            );
        }
    }

    async fn complete(&self, now: Instant) {
        *self.next.lock().await = Deadlines {
            hourly: now + INTERVAL,
            retry: None,
        };
        self.failures.recover();
    }

    pub(super) async fn run_if_due(&self, database: &Database) {
        let start = Instant::now();
        if !self.take_due(start).await {
            return;
        }
        let refresh = async {
            let domain = ADHD_DOMAIN_REF
                .parse::<Uuid>()
                .map_err(|error| error.to_string())?;
            mark_v2_projection_pending(database, domain)
                .await
                .map_err(|error| error.to_string())?;
            let digest = CommenterDigest::load().map_err(|error| error.to_string())?;
            project_comment_mentions_for_domain(database, &digest, domain)
                .await
                .map_err(|error| error.to_string())?;
            refresh_v2_snapshot(database, domain)
                .await
                .map_err(|error| error.to_string())
        };
        let result = tokio::time::timeout(
            Duration::from_secs(AI_LIMITS.drain_grace_seconds()),
            refresh,
        )
        .await;
        match result {
            Ok(Ok(report)) => {
                self.complete(Instant::now()).await;
                eprintln!(
                    "opportunity v2 snapshot refresh: cards={} changed={} elapsed_ms={}",
                    report.cards,
                    report.changed,
                    start.elapsed().as_millis()
                );
            }
            Ok(Err(error)) => self.defer(&error, Instant::now()).await,
            Err(_) => {
                self.defer("projection or snapshot timed out", Instant::now())
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai_foundation::executor::service::opportunity_sync::OpportunitySync;

    #[tokio::test]
    async fn v2_scheduler_runs_on_startup_hourly_or_after_publication() {
        let sync = OpportunitySync::new(true);
        let snapshot = sync.v2_snapshot.as_ref().unwrap();
        let now = Instant::now();
        assert!(snapshot.take_due(now).await);
        snapshot.complete(now).await;
        assert!(!snapshot.take_due(now).await);
        sync.defer(&"synthetic v1 failure");
        assert!(!snapshot.take_due(now).await);
        sync.request_v2();
        assert!(snapshot.take_due(now).await);
        snapshot.complete(now).await;
        assert!(snapshot.take_due(now + INTERVAL).await);
    }

    #[tokio::test]
    async fn v2_retry_is_throttled_and_never_marks_v1_pending() {
        let sync = OpportunitySync::new(true);
        let snapshot = sync.v2_snapshot.as_ref().unwrap();
        let now = Instant::now();
        sync.pending.store(false, Ordering::Release);
        let metrics_before = *sync.next_metrics.lock().await;
        let diagnostics_before = *sync.next_mention_diagnostics.lock().await;
        assert!(snapshot.take_due(now).await);
        snapshot.defer("projection pending", now).await;
        assert!(!sync.pending.load(Ordering::Acquire));
        assert_eq!(metrics_before, *sync.next_metrics.lock().await);
        assert_eq!(
            diagnostics_before,
            *sync.next_mention_diagnostics.lock().await
        );
        sync.request_v2();
        assert!(!snapshot.take_due(now + RETRY_INTERVAL / 2).await);
        assert!(snapshot.take_due(now + RETRY_INTERVAL).await);
        snapshot.complete(now + RETRY_INTERVAL).await;
        assert!(!snapshot.take_due(now + RETRY_INTERVAL).await);
    }
}
