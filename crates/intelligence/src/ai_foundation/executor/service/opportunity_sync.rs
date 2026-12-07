//! Feature-gated incremental consumption of already-published 0177 memberships.
//! A failed projection is retried by the existing automation tick and cannot roll back publication.
//! Each round queues the Problems whose metric inputs changed (a check that writes only change
//! marks), then rebuilds due cards in bounded, separately committed batches until the queue is
//! empty or the round budget is spent.

use crate::opportunity::{
    CARD_BATCH_PROBLEMS, CommenterDigest, MentionSyncReport, current_as_of,
    enqueue_period_index_repairs, enqueue_source_events, load_current_metric_definition,
    project_comment_mentions_for_domain, queue_metric_changes, rebuild_due_card_batch,
    refresh_v2_snapshot, sync_comment_mentions_for_domain,
};
use linggan_storage_postgres::Database;
use sqlx::{Postgres, pool::PoolConnection};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;
use tokio::{sync::Mutex, time::Instant};
use uuid::Uuid;

mod failure_log;
use failure_log::FailureLog;

/// A round stops starting new card batches after this budget; the next tick continues.
const CARD_ROUND_BUDGET: Duration = Duration::from_secs(120);
/// Pause between batches, so card readers retrying a NOWAIT capture always see a gap with no
/// card writer even when a batch's write phase is long.
const CARD_BATCH_PAUSE: Duration = Duration::from_secs(1);
/// The reconciliation report scans every mention twice; projection alone runs every refresh.
const MENTION_DIAGNOSTICS_INTERVAL: Duration = Duration::from_secs(60 * 60);
const V2_SNAPSHOT_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub(super) struct OpportunitySync {
    pending: AtomicBool,
    failures: FailureLog,
    gate_active: AtomicBool,
    gate_connection: Mutex<Option<PoolConnection<Postgres>>>,
    needs_catchup: AtomicBool,
    next_metrics: Mutex<Instant>,
    next_mention_diagnostics: Mutex<Instant>,
    next_v2_snapshot: Option<Mutex<Instant>>,
}

impl OpportunitySync {
    pub(super) fn from_environment() -> Option<Arc<Self>> {
        if std::env::var("LINGGAN_OPPORTUNITY_CARD").as_deref() != Ok("enabled") {
            return None;
        }
        let v2_enabled = std::env::var("LINGGAN_OPPORTUNITY_V2").as_deref() == Ok("enabled");
        Some(Arc::new(Self::new(v2_enabled)))
    }

    fn new(v2_enabled: bool) -> Self {
        Self {
            pending: AtomicBool::new(true),
            failures: FailureLog::default(),
            gate_active: AtomicBool::new(false),
            gate_connection: Mutex::new(None),
            needs_catchup: AtomicBool::new(true),
            next_metrics: Mutex::new(Instant::now()),
            next_mention_diagnostics: Mutex::new(Instant::now()),
            next_v2_snapshot: v2_enabled.then(|| Mutex::new(Instant::now())),
        }
    }

    pub(super) fn request(&self) {
        self.pending.store(true, Ordering::Release);
    }

    pub(super) fn v2_enabled(&self) -> bool {
        self.next_v2_snapshot.is_some()
    }

    async fn v2_due(&self, requested: bool) -> bool {
        match &self.next_v2_snapshot {
            Some(next) => requested || Instant::now() >= *next.lock().await,
            None => false,
        }
    }

    pub(super) fn gate_active(&self) -> bool {
        self.gate_active.load(Ordering::Acquire)
    }

    fn activate_gate(&self) {
        self.gate_active.store(true, Ordering::Release);
        self.request();
    }

    pub(super) fn defer(&self, reason: &dyn std::fmt::Display) {
        self.request();
        if let Some((consecutive, total)) = self.failures.record() {
            eprintln!(
                "opportunity projection deferred: consecutive_failures={consecutive} total_failures={total}: {reason}"
            );
        }
    }

    /// Queue behind existing offline writes without making later source writers wait.
    /// The checked-out connection is closed on drop and never increases the pool limit.
    pub(super) async fn ensure_gate(
        &self,
        database: &Database,
        drain: &crate::model_worker_drain::ModelWorkerDrain,
    ) -> bool {
        let mut held = self.gate_connection.lock().await;
        if let Some(connection) = held.as_mut() {
            let health = tokio::time::timeout(
                Duration::from_secs(5),
                sqlx::query("SELECT 1").execute(&mut **connection),
            )
            .await;
            match health {
                Ok(Ok(_)) => return true,
                Ok(Err(error)) => self.defer(&error),
                Err(error) => self.defer(&error),
            }
            self.gate_active.store(false, Ordering::Release);
            self.needs_catchup.store(true, Ordering::Release);
            *held = None;
        }
        if let Err(error) = CommenterDigest::load() {
            self.defer(&error);
            return false;
        }
        let mut connection = match database.pool().acquire().await {
            Ok(connection) => connection,
            Err(error) => {
                self.defer(&error);
                return false;
            }
        };
        connection.close_on_drop();
        if let Err(error) = sqlx::query("SET statement_timeout='2s'")
            .execute(&mut *connection)
            .await
        {
            self.defer(&error);
            return false;
        }
        for query in [
            "SELECT pg_advisory_lock(linggan_opportunity_card_event_gate_intent_key())",
            "SELECT pg_advisory_lock(linggan_opportunity_card_event_gate_key())",
        ] {
            if let Err(error) = wait_for_gate_lock(&mut connection, query, drain).await {
                self.defer(&error);
                return false;
            }
        }
        if let Err(error) = sqlx::query("RESET statement_timeout")
            .execute(&mut *connection)
            .await
        {
            self.defer(&error);
            return false;
        }
        *held = Some(connection);
        self.activate_gate();
        true
    }

    pub(super) async fn run_if_pending(&self, database: &Database) {
        if !self.gate_active() {
            return;
        }
        if self.needs_catchup.load(Ordering::Acquire) {
            let result = sqlx::query("INSERT INTO linggan_opportunity_card_change(problem_ref,changed_at) \
                SELECT problem_ref,clock_timestamp() FROM linggan_opportunity_problem WHERE true ORDER BY problem_ref \
                ON CONFLICT(problem_ref) DO UPDATE SET changed_at=EXCLUDED.changed_at, \
                  revision=linggan_opportunity_card_change.revision+1")
                .execute(database.pool()).await;
            if let Err(error) = result {
                self.defer(&error);
                return;
            }
            self.needs_catchup.store(false, Ordering::Release);
        }
        let requested = self.pending.swap(false, Ordering::AcqRel);
        let due = Instant::now() >= *self.next_metrics.lock().await;
        let refresh_v2 = self.v2_due(requested).await;
        match enqueue_source_events(database).await {
            Ok(true) => {}
            Ok(false) => {
                self.request();
            }
            Err(error) => {
                self.defer(&error);
                return;
            }
        }
        let card_domains = match self.due_card_domains(database, requested || due).await {
            Ok(domains) => domains,
            Err(error) => {
                self.defer(&error);
                return;
            }
        };
        if !requested && !due && !refresh_v2 && card_domains.is_empty() {
            return;
        }
        let digest = match CommenterDigest::load() {
            Ok(digest) => digest,
            Err(error) => {
                self.defer(&error);
                return;
            }
        };
        let result = async {
            let mut failures = Vec::new();
            if (requested || due || refresh_v2)
                && let Err(error) = self.refresh_metrics(database, &digest, refresh_v2).await
            {
                failures.push(error);
            }
            let deadline = Instant::now() + CARD_ROUND_BUDGET;
            for domain in card_domains {
                if let Err(error) = self.drain_cards(database, &digest, domain, deadline).await {
                    failures.push(format!("domain={domain} {error}"));
                    if self.failures.detail_due() {
                        eprintln!("opportunity card refresh deferred: domain={domain} {error}");
                    }
                }
            }
            if failures.is_empty() {
                Ok(())
            } else {
                Err(failures.join("; "))
            }
        }
        .await;
        match result {
            Ok(()) => {
                if let Some(streak) = self.failures.recover() {
                    eprintln!(
                        "opportunity projection recovered after {streak} consecutive failures"
                    );
                }
            }
            Err(error) => self.defer(&error),
        }
    }

    /// Commit due cards batch by batch. Every batch is a progress point: a later failure or the
    /// round budget leaves the rest queued, and a pending marker means more work remains.
    async fn drain_cards(
        &self,
        database: &Database,
        digest: &CommenterDigest,
        domain: Uuid,
        deadline: Instant,
    ) -> Result<(), String> {
        loop {
            let batch = rebuild_due_card_batch(database, domain, digest, CARD_BATCH_PROBLEMS)
                .await
                .map_err(|error| error.to_string())?;
            let built = batch.cards_built;
            let remaining = batch.remaining;
            eprintln!(
                "opportunity card refresh: domain={domain} {}",
                serde_json::to_string(&batch).map_err(|error| error.to_string())?
            );
            if built == 0 || remaining == 0 {
                return Ok(());
            }
            if Instant::now() >= deadline {
                // The remaining markers stay due, so the next tick selects this domain again.
                return Ok(());
            }
            tokio::time::sleep(CARD_BATCH_PAUSE).await;
        }
    }

    async fn due_card_domains(
        &self,
        database: &Database,
        scan_indexes: bool,
    ) -> Result<Vec<Uuid>, String> {
        if scan_indexes {
            enqueue_period_index_repairs(database)
                .await
                .map_err(|error| error.to_string())?;
        }
        sqlx::query_scalar("SELECT DISTINCT problem.domain_ref FROM linggan_opportunity_card_change change \
            JOIN linggan_opportunity_problem problem USING(problem_ref) \
            CROSS JOIN linggan_opportunity_metric_definition_current current \
            JOIN linggan_opportunity_metric_definition definition ON definition.version=current.version \
            WHERE current.singleton AND LEAST(change.queued_at,change.changed_at)+make_interval(secs=>\
              (definition.params->>'card_rebuild_debounce_seconds')::double precision)<=clock_timestamp() \
            ORDER BY problem.domain_ref")
            .fetch_all(database.pool()).await.map_err(|error| error.to_string())
    }

    async fn sync_mentions(
        &self,
        database: &Database,
        digest: &CommenterDigest,
        domain: Uuid,
        diagnostics: bool,
    ) -> Result<(), String> {
        let synced: Result<MentionSyncReport, _> = if diagnostics {
            sync_comment_mentions_for_domain(database, digest, domain).await
        } else {
            project_comment_mentions_for_domain(database, digest, domain).await
        };
        match synced {
            Ok(report) => {
                let mismatches = report
                    .reconciliations
                    .iter()
                    .filter(|item| !item.reasons.is_empty())
                    .count();
                if mismatches != 0 {
                    eprintln!(
                        "opportunity mention reconciliation requires review: {mismatches} problems"
                    );
                }
                let conflicts = report.identity_conflicts();
                if conflicts != 0 {
                    eprintln!(
                        "opportunity commenter identity conflicts: {conflicts} comment-problem pairs"
                    );
                }
                Ok(())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    async fn refresh_metrics(
        &self,
        database: &Database,
        digest: &CommenterDigest,
        refresh_v2: bool,
    ) -> Result<(), String> {
        let definition = load_current_metric_definition(database)
            .await
            .map_err(|e| e.to_string())?;
        let domains: Vec<Uuid> = sqlx::query_scalar(
            "SELECT domain_ref FROM linggan_comment_problem_definition UNION
             SELECT domain_ref FROM linggan_opportunity_problem ORDER BY domain_ref",
        )
        .fetch_all(database.pool())
        .await
        .map_err(|e| e.to_string())?;
        let mut failures = 0_usize;
        let adhd_domain = crate::comment_study_source::ADHD_DOMAIN_REF
            .parse::<Uuid>()
            .map_err(|error| error.to_string())?;
        let mut adhd_projection_ready = true;
        let diagnostics = Instant::now() >= *self.next_mention_diagnostics.lock().await;
        for domain in domains {
            if let Err(error) = self
                .sync_mentions(database, digest, domain, diagnostics)
                .await
            {
                adhd_projection_ready &= domain != adhd_domain;
                failures += 1;
                if self.failures.detail_due() {
                    eprintln!("opportunity mention refresh deferred: domain={domain} {error}");
                }
                continue;
            }
            let as_of = current_as_of(database).await.map_err(|e| e.to_string())?;
            // Writes only change marks: changed Problems are recomputed by the card batches.
            match queue_metric_changes(database, domain, &as_of, digest).await {
                Ok(report) => {
                    let summary = serde_json::to_string(&report).map_err(|e| e.to_string())?;
                    eprintln!("opportunity metric refresh: domain={domain} {summary}");
                }
                Err(error) => {
                    failures += 1;
                    if self.failures.detail_due() {
                        eprintln!("opportunity metric refresh deferred: domain={domain} {error}");
                    }
                }
            }
        }
        if refresh_v2
            && adhd_projection_ready
            && let Some(next) = &self.next_v2_snapshot
        {
            let start = Instant::now();
            let report = refresh_v2_snapshot(database, adhd_domain)
                .await
                .map_err(|error| format!("opportunity v2 snapshot: {error}"))?;
            *next.lock().await = Instant::now() + V2_SNAPSHOT_INTERVAL;
            eprintln!(
                "opportunity v2 snapshot refresh: cards={} changed={} elapsed_ms={}",
                report.cards,
                report.changed,
                start.elapsed().as_millis()
            );
        }
        if failures != 0 {
            return Err(format!("{failures} domains need retry"));
        }
        if diagnostics {
            *self.next_mention_diagnostics.lock().await =
                Instant::now() + MENTION_DIAGNOSTICS_INTERVAL;
        }
        *self.next_metrics.lock().await = Instant::now()
            + Duration::from_secs(definition.params.card_rebuild_debounce_seconds.into());
        Ok(())
    }
}

async fn wait_for_gate_lock(
    connection: &mut PoolConnection<Postgres>,
    query: &'static str,
    drain: &crate::model_worker_drain::ModelWorkerDrain,
) -> Result<(), sqlx::Error> {
    loop {
        match sqlx::query(query).execute(&mut **connection).await {
            Ok(_) => return Ok(()),
            Err(error)
                if error
                    .as_database_error()
                    .and_then(|error| error.code())
                    .as_deref()
                    == Some("57014")
                    && !drain.is_requested() => {}
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod full_schema {
        include!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../apps/api/src/local_web/full_schema_fixture.rs"
        ));
    }

    #[tokio::test]
    async fn v2_scheduler_runs_on_startup_hourly_or_after_publication() {
        let disabled = OpportunitySync::new(false);
        assert!(!disabled.v2_due(true).await);
        let enabled = OpportunitySync::new(true);
        assert!(enabled.v2_due(false).await);
        let next = enabled.next_v2_snapshot.as_ref().unwrap();
        *next.lock().await = Instant::now() + V2_SNAPSHOT_INTERVAL;
        assert!(!enabled.v2_due(false).await);
        enabled.request();
        assert!(
            enabled
                .v2_due(enabled.pending.swap(false, Ordering::AcqRel))
                .await
        );
        *next.lock().await = Instant::now() - V2_SNAPSHOT_INTERVAL;
        assert!(enabled.v2_due(false).await);
    }

    #[tokio::test]
    #[ignore = "requires the disposable opportunity PostgreSQL proof"]
    async fn scheduled_period_index_repair_discovers_legacy_writer() {
        let url = std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("disposable proof URL");
        let db = linggan_storage_postgres::testing::isolated_proof_schema(
            &url,
            "opportunity_period_index_scheduler",
            full_schema::FULL_MIGRATIONS,
        )
        .await
        .unwrap();
        let domain = Uuid::parse_str("00000000-0000-4000-8000-000000000001").unwrap();
        let problem = Uuid::new_v4();
        sqlx::query("INSERT INTO linggan_opportunity_problem(problem_ref,source_ref,source_definition_ref,domain_ref,label) VALUES($1,$1,$2,$3,'synthetic')")
            .bind(problem).bind(Uuid::new_v4()).bind(domain).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO linggan_opportunity_opportunity_card(problem_ref,payload,as_of,taxonomy_version,metric_def_version,input_fingerprint) VALUES($1,'{}',scope_001_now(),1,1,repeat('b',64))")
            .bind(problem).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO linggan_opportunity_card_period_index(problem_ref,taxonomy_version,metric_def_version,card_fingerprint,period_index) VALUES($1,1,1,repeat('a',64),'[]')")
            .bind(problem).execute(db.pool()).await.unwrap();
        sqlx::query("DELETE FROM linggan_opportunity_card_change WHERE problem_ref=$1")
            .bind(problem)
            .execute(db.pool())
            .await
            .unwrap();
        let sync = OpportunitySync::new(false);
        assert!(sync.due_card_domains(&db, false).await.unwrap().is_empty());
        assert!(sync.due_card_domains(&db, true).await.unwrap().is_empty());
        let queued: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM linggan_opportunity_card_change WHERE problem_ref=$1)",
        )
        .bind(problem)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert!(queued, "periodic discovery must requeue a stale index");
        sqlx::query("UPDATE linggan_opportunity_card_change SET queued_at=clock_timestamp()-interval '301 seconds' WHERE problem_ref=$1")
            .bind(problem).execute(db.pool()).await.unwrap();
        assert_eq!(
            sync.due_card_domains(&db, false).await.unwrap(),
            vec![domain]
        );
    }
}
