//! Schedule ADHD snapshots separately from the v1 metric and card work.

use super::FailureLog;
use crate::{
    comment_study_source::ADHD_DOMAIN_REF,
    opportunity::{
        CommenterDigest, active_domains, mark_v2_projection_pending,
        project_comment_mentions_for_domain, refresh_topic_pool_candidates, refresh_v2_snapshot,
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

async fn refresh_secondary_domains(database: &Database, digest: &CommenterDigest, primary_domain: Uuid) -> usize {
    let mut refreshed = 0usize;
    let Ok(domains) = active_domains(database).await else {
        return 0;
    };
    for domain in domains {
        if domain == primary_domain {
            continue;
        }
        let has_comment_problems: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_definition WHERE domain_ref=$1)",
        )
        .bind(domain)
        .fetch_one(database.pool())
        .await
        .unwrap_or(false);
        if has_comment_problems {
            if let Err(error) = mark_v2_projection_pending(database, domain).await {
                eprintln!("opportunity v2 pending mark skipped (domain={domain}): {error}");
            } else {
                if let Err(error) = project_comment_mentions_for_domain(database, digest, domain).await {
                    eprintln!("opportunity v2 mention projection skipped (domain={domain}): {error}");
                }
                if let Err(error) = refresh_v2_snapshot(database, domain).await {
                    eprintln!("opportunity v2 comment snapshot skipped (domain={domain}): {error}");
                }
            }
        }
        match refresh_topic_pool_candidates(database, domain).await {
            Ok(pool) => {
                refreshed += 1;
                if pool.changed {
                    eprintln!(
                        "topic pool candidate refresh (domain={domain}): counts={}",
                        pool.counts
                    );
                }
            }
            Err(error) => {
                eprintln!("topic pool candidate refresh failed (domain={domain}): {error}");
            }
        }
    }
    refreshed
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
            let primary_domain = ADHD_DOMAIN_REF
                .parse::<Uuid>()
                .map_err(|error| error.to_string())?;
            let digest = CommenterDigest::load().map_err(|error| error.to_string())?;

            // Always refresh primary domain (ADHD) first so secondary domain issues can never
            // starve or abort it. Refresh the multi-source candidate pool BEFORE clearing
            // projection_pending via refresh_v2_snapshot so Monday selection ticks never observe
            // a fresh comment snapshot paired with a stale candidate pool.
            mark_v2_projection_pending(database, primary_domain)
                .await
                .map_err(|error| error.to_string())?;
            project_comment_mentions_for_domain(database, &digest, primary_domain)
                .await
                .map_err(|error| error.to_string())?;
            let primary_pool = refresh_topic_pool_candidates(database, primary_domain)
                .await
                .map_err(|error| error.to_string())?;
            if primary_pool.changed {
                eprintln!(
                    "topic pool candidate refresh (domain={primary_domain}): counts={}",
                    primary_pool.counts
                );
            }
            let report = refresh_v2_snapshot(database, primary_domain)
                .await
                .map_err(|error| error.to_string())?;
            if report.changed {
                let _ = refresh_topic_pool_candidates(database, primary_domain).await;
            }
            let pool_domains = 1 + refresh_secondary_domains(database, &digest, primary_domain).await;
            Ok::<_, String>((report, pool_domains))
        };
        let result = tokio::time::timeout(
            Duration::from_secs(AI_LIMITS.drain_grace_seconds()),
            refresh,
        )
        .await;
        match result {
            Ok(Ok((report, pool_domains))) => {
                self.complete(Instant::now()).await;
                eprintln!(
                    "opportunity v2 snapshot refresh: cards={} changed={} pool_domains={} elapsed_ms={}",
                    report.cards,
                    report.changed,
                    pool_domains,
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
        let sync = OpportunitySync::new();
        let snapshot = &sync.v2_snapshot;
        let now = Instant::now();
        assert!(snapshot.take_due(now).await);
        snapshot.complete(now).await;
        assert!(!snapshot.take_due(now).await);
        sync.request_v2();
        assert!(snapshot.take_due(now).await);
        snapshot.complete(now).await;
        assert!(snapshot.take_due(now + INTERVAL).await);
    }

    #[tokio::test]
    async fn v2_retry_is_throttled() {
        let sync = OpportunitySync::new();
        let snapshot = &sync.v2_snapshot;
        let now = Instant::now();
        assert!(snapshot.take_due(now).await);
        snapshot.defer("projection pending", now).await;
        sync.request_v2();
        assert!(!snapshot.take_due(now + RETRY_INTERVAL / 2).await);
        assert!(snapshot.take_due(now + RETRY_INTERVAL).await);
        snapshot.complete(now + RETRY_INTERVAL).await;
        assert!(!snapshot.take_due(now + RETRY_INTERVAL).await);
    }
}
