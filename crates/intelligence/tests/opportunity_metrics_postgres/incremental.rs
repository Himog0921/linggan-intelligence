//! Bounded incremental card projection: draining, ordering, atomicity and full-rebuild equivalence.
use super::{full_schema_fixture, opportunity_dataset, opportunity_scale_dataset};
use linggan_intelligence::opportunity::{
    CARD_BATCH_PROBLEMS, CardError, CardRebuildMode, CommenterDigest, OpportunityListQuery,
    OpportunityReadError, RebuildMode, check_invariants, project_comment_mentions_for_domain,
    queue_metric_changes, read_card, read_opportunities, rebuild_due_card_batch,
    rebuild_opportunity_cards, rebuild_problem_metrics, sync_comment_mentions,
    sync_comment_mentions_for_domain,
};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use opportunity_scale_dataset::Scale;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};
use uuid::Uuid;

/// Outcomes of the real card readers (NOWAIT snapshot capture with retry) during a drain.
#[derive(Debug, Default)]
struct ReaderStats {
    busy: usize,
    /// Longest observed span (in 100 ms samples) that one holder kept a lock conflicting with
    /// the readers' SHARE capture on a card table, by holder kind.
    holders: BTreeMap<String, Duration>,
    other_errors: Vec<String>,
    latencies: Vec<Duration>,
}

impl ReaderStats {
    fn record<T>(&mut self, started: Instant, result: Result<T, OpportunityReadError>) {
        self.latencies.push(started.elapsed());
        match result {
            Ok(_) | Err(OpportunityReadError::NotFound) => {}
            Err(OpportunityReadError::Snapshot(CardError::SourcesBusy)) => self.busy += 1,
            Err(error) => self.other_errors.push(error.to_string()),
        }
    }

    fn summary(&mut self) -> String {
        self.latencies.sort_unstable();
        let at = |q: f64| {
            self.latencies
                .get(((self.latencies.len().saturating_sub(1)) as f64 * q) as usize)
                .copied()
                .unwrap_or_default()
        };
        let reads = self.latencies.len();
        format!(
            "reads={reads} busy={} served={:.1}% errors={} p50={:?} p95={:?} max={:?} holders={:?}",
            self.busy,
            if reads == 0 {
                0.0
            } else {
                100.0 * (reads - self.busy) as f64 / reads as f64
            },
            self.other_errors.len(),
            at(0.5),
            at(0.95),
            at(1.0),
            self.holders
        )
    }
}

/// Read the list and one card in a loop, as the opportunity page does, until stopped.
fn start_readers(
    db: &Database,
    domain: Uuid,
) -> (Arc<AtomicBool>, tokio::task::JoinHandle<ReaderStats>) {
    let stop = Arc::new(AtomicBool::new(false));
    let running = stop.clone();
    let sampling = stop.clone();
    let sampler_db = db.clone();
    // Sample who holds a lock that conflicts with SHARE on the tables readers sign.
    let sampler = tokio::spawn(async move {
        let mut open: BTreeMap<(i32, String), Instant> = BTreeMap::new();
        let mut longest: BTreeMap<String, Duration> = BTreeMap::new();
        while !sampling.load(Ordering::Acquire) {
            let held: Vec<(i32, String)> = sqlx::query_as(
                "SELECT DISTINCT held.pid, COALESCE(activity.backend_type,'?') \
                 FROM pg_locks held JOIN pg_stat_activity activity USING(pid) \
                 JOIN pg_class relation ON relation.oid=held.relation \
                 WHERE held.granted AND relation.relname IN ('linggan_opportunity_opportunity_card', \
                   'linggan_opportunity_card_change','linggan_opportunity_card_period_index', \
                   'linggan_opportunity_problem','linggan_material_comment_restriction') \
                   AND held.mode IN ('RowExclusiveLock','ShareUpdateExclusiveLock', \
                     'ShareRowExclusiveLock','ExclusiveLock','AccessExclusiveLock')",
            )
            .fetch_all(sampler_db.pool())
            .await
            .unwrap_or_default();
            let now = Instant::now();
            open.retain(|key, since| {
                if held.contains(key) {
                    true
                } else {
                    let span = now - *since;
                    let entry = longest.entry(key.1.clone()).or_default();
                    *entry = (*entry).max(span);
                    false
                }
            });
            for key in held {
                open.entry(key).or_insert(now);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        longest
    });
    let db = db.clone();
    let task = tokio::spawn(async move {
        let mut stats = ReaderStats::default();
        while !running.load(Ordering::Acquire) {
            let started = Instant::now();
            let list = read_opportunities(&db, domain, &OpportunityListQuery::default()).await;
            stats.record(started, list);
            let problem: Option<Uuid> = sqlx::query_scalar(
                "SELECT problem_ref FROM linggan_opportunity_opportunity_card ORDER BY problem_ref LIMIT 1",
            )
            .fetch_optional(db.pool())
            .await
            .unwrap();
            if let Some(problem) = problem {
                let started = Instant::now();
                let card = read_card(&db, problem).await;
                stats.record(started, card);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        stats.holders = sampler.await.unwrap_or_default();
        stats
    });
    (stop, task)
}

async fn scale_database(scale: Scale) -> (Database, Uuid, CommenterDigest) {
    let url = std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("disposable proof URL");
    let db = isolated_proof_schema(
        &url,
        "opportunity_incremental",
        full_schema_fixture::FULL_MIGRATIONS,
    )
    .await
    .expect("isolated schema");
    opportunity_dataset::build(&db).await.unwrap();
    sqlx::raw_sql(super::SEED).execute(db.pool()).await.unwrap();
    opportunity_scale_dataset::build(&db, scale).await.unwrap();
    let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
    sync_comment_mentions(&db, &digest).await.unwrap();
    sqlx::raw_sql(
        "ALTER TABLE linggan_opportunity_taxonomy_version_history DISABLE TRIGGER USER; \
         UPDATE linggan_opportunity_taxonomy_version_history SET created_at='2026-11-01T00:00:00Z'; \
         ALTER TABLE linggan_opportunity_taxonomy_version_history ENABLE TRIGGER USER; \
         UPDATE linggan_opportunity_problem SET created_at='2026-11-01T00:00:00Z'; \
         UPDATE linggan_opportunity_metric_definition SET created_at='2026-11-01T00:00:00Z'; \
         UPDATE linggan_opportunity_metric_definition_current SET switched_at='2026-11-01T00:00:00Z'; \
         CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE \
         AS $$ SELECT timestamptz '2026-11-10T00:00:00Z' $$;",
    )
    .execute(db.pool())
    .await
    .unwrap();
    (
        db,
        Uuid::parse_str(opportunity_dataset::DOMAIN).unwrap(),
        digest,
    )
}

async fn count(db: &Database, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_one(db.pool())
        .await
        .unwrap()
}

/// Make every queued marker due now, as if the debounce interval had elapsed.
async fn make_queue_due(db: &Database) {
    sqlx::query(
        "UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '1 day', \
         queued_at=clock_timestamp()-interval '1 day'",
    )
    .execute(db.pool())
    .await
    .unwrap();
}

/// Drain the due queue the way the executor does and print each batch.
async fn profile_drain(db: &Database, domain: Uuid, digest: &CommenterDigest, label: &str) {
    let (stop, readers) = start_readers(db, domain);
    let started = Instant::now();
    let mut batches = 0;
    let mut slowest = std::time::Duration::ZERO;
    loop {
        let step = Instant::now();
        let batch = rebuild_due_card_batch(db, domain, digest, CARD_BATCH_PROBLEMS)
            .await
            .unwrap();
        let elapsed = step.elapsed();
        slowest = slowest.max(elapsed);
        batches += 1;
        println!(
            "PROFILE {label} batch={batches} built={} remaining={} {elapsed:?}",
            batch.cards_built, batch.remaining
        );
        if batch.remaining == 0 || batch.cards_built == 0 {
            break;
        }
    }
    println!(
        "PROFILE {label} total batches={batches} slowest={slowest:?} {:?}",
        started.elapsed()
    );
    stop.store(true, Ordering::Release);
    let mut stats = readers.await.unwrap();
    println!(
        "PROFILE {label} readers back-to-back batches {}",
        stats.summary()
    );
}

/// Manual profile at live scale: `OPPORTUNITY_SCALE_PROFILE=live` (release build recommended).
#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn profile_projection_at_scale() {
    let scale = match std::env::var("OPPORTUNITY_SCALE_PROFILE").as_deref() {
        Ok("live") => Scale::LIVE,
        Ok("small") => Scale::SMALL,
        _ => return,
    };
    let started = Instant::now();
    let (db, domain, digest) = scale_database(scale).await;
    println!("PROFILE seed {:?} {:?}", scale, started.elapsed());
    let as_of = "2026-11-10T00:00:00Z";
    let step = Instant::now();
    let report = rebuild_problem_metrics(&db, domain, as_of, &digest, RebuildMode::Incremental)
        .await
        .unwrap();
    println!(
        "PROFILE metrics domain-wide first rebuilt={} creator_rows={} {:?}",
        report.problems_rebuilt,
        report.creator_rows_written,
        step.elapsed()
    );
    println!(
        "PROFILE counts problems={} creator_rows={} period_rows={} mentions={} comments={}",
        count(&db, "SELECT count(*) FROM linggan_opportunity_problem").await,
        count(
            &db,
            "SELECT count(*) FROM linggan_opportunity_creator_problem_density"
        )
        .await,
        count(
            &db,
            "SELECT count(*) FROM linggan_opportunity_problem_metric_period"
        )
        .await,
        count(
            &db,
            "SELECT count(*) FROM linggan_opportunity_comment_mention"
        )
        .await,
        count(&db, "SELECT count(*) FROM linggan_material_comment").await,
    );
    let step = Instant::now();
    let report = rebuild_problem_metrics(&db, domain, as_of, &digest, RebuildMode::Incremental)
        .await
        .unwrap();
    println!(
        "PROFILE metrics domain-wide unchanged={} {:?}",
        report.problems_unchanged,
        step.elapsed()
    );
    let step = Instant::now();
    sync_comment_mentions_for_domain(&db, &digest, domain)
        .await
        .unwrap();
    println!("PROFILE mention sync with diagnostics {:?}", step.elapsed());
    let step = Instant::now();
    project_comment_mentions_for_domain(&db, &digest, domain)
        .await
        .unwrap();
    println!("PROFILE mention projection only {:?}", step.elapsed());
    let step = Instant::now();
    check_invariants(&db).await.unwrap();
    println!("PROFILE invariants {:?}", step.elapsed());
    let step = Instant::now();
    let detected = queue_metric_changes(&db, domain, as_of, &digest)
        .await
        .unwrap();
    println!(
        "PROFILE detect unchanged queued={} unchanged={} {:?}",
        detected.problems_queued,
        detected.problems_unchanged,
        step.elapsed()
    );
    // Startup catch-up: every Problem is queued (207 were waiting live; all 414 after a restart).
    queue_everything_due(&db).await;
    profile_drain(&db, domain, &digest, "catch-up").await;
    add_domain_comment(&db, "scale-extra-profile").await;
    let step = Instant::now();
    let detected = queue_metric_changes(&db, domain, as_of, &digest)
        .await
        .unwrap();
    println!(
        "PROFILE detect after one comment queued={} {:?}",
        detected.problems_queued,
        step.elapsed()
    );
    make_queue_due(&db).await;
    profile_drain(&db, domain, &digest, "after-one-comment").await;
    let step = Instant::now();
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    println!("PROFILE full rebuild in batches {:?}", step.elapsed());
    println!("PROFILE total {:?}", started.elapsed());
}

async fn payloads(db: &Database) -> BTreeMap<Uuid, Value> {
    sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT problem_ref,payload FROM linggan_opportunity_opportunity_card ORDER BY problem_ref",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
    .into_iter()
    .collect()
}

async fn metric_rows(db: &Database) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT row_text FROM (\
           SELECT (to_jsonb(metric)-'computed_at')::text AS row_text \
           FROM linggan_opportunity_problem_metric_period metric \
           UNION ALL SELECT (to_jsonb(density)-'computed_at')::text \
           FROM linggan_opportunity_creator_problem_density density) rows ORDER BY row_text",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}

async fn queue_everything_due(db: &Database) {
    sqlx::raw_sql(
        "INSERT INTO linggan_opportunity_card_change(problem_ref) \
         SELECT problem_ref FROM linggan_opportunity_problem ORDER BY problem_ref ON CONFLICT DO NOTHING; \
         UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '1 day', \
           queued_at=clock_timestamp()-interval '1 day';",
    )
    .execute(db.pool())
    .await
    .unwrap();
}

/// Every stored card must carry the period index written in the same transaction.
async fn assert_cards_whole(db: &Database) {
    let torn = count(
        db,
        "SELECT count(*) FROM linggan_opportunity_opportunity_card card \
         LEFT JOIN linggan_opportunity_card_period_index period USING(problem_ref) \
         WHERE period.card_fingerprint IS DISTINCT FROM card.input_fingerprint \
            OR card.payload->>'asOf' IS DISTINCT FROM to_char(card.as_of AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
    )
    .await;
    assert_eq!(torn, 0, "a reader must never see a partly written card");
}

/// One more eligible comment changes every Problem's denominator for its period.
async fn add_domain_comment(db: &Database, key: &str) {
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason,created_at) \
         SELECT package_ref,1000+length($1),'accepted_for_library_content','scale','2026-01-01T00:00:00Z' \
         FROM linggan_material_comment WHERE comment_external_id='scale-c-1-1'",
    )
    .bind(key)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal, \
          comment_external_id,root_comment_external_id,is_reply,body_text,body_state,author_external_id,observed_at,created_at) \
         SELECT md5($1)::uuid,content_public_ref,package_ref,1000+length($1),$1,$1,false, \
          NULL,'UNKNOWN',$1 || '-author',observed_at,'2026-01-01T00:00:00Z' \
         FROM linggan_material_comment WHERE comment_external_id='scale-c-1-1'",
    )
    .bind(key)
    .execute(db.pool())
    .await
    .unwrap();
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn queue_drains_across_bounded_rounds() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    queue_everything_due(&db).await;
    let total = count(&db, "SELECT count(*) FROM linggan_opportunity_card_change").await;
    let total = usize::try_from(total).unwrap();
    assert!(total > 3 * 5, "the fixture must need several rounds");
    let mut previous = total;
    let mut rounds = 0;
    loop {
        let batch = rebuild_due_card_batch(&db, domain, &digest, 5)
            .await
            .unwrap();
        rounds += 1;
        assert!(batch.cards_built <= 5, "a round is bounded");
        assert!(batch.cards_built > 0, "every round makes progress");
        assert!(batch.remaining < previous, "the queue shrinks every round");
        assert_cards_whole(&db).await;
        previous = batch.remaining;
        if batch.remaining == 0 {
            break;
        }
        assert!(rounds < total, "the queue must drain");
    }
    assert_eq!(rounds, total.div_ceil(5));
    assert_eq!(
        count(&db, "SELECT count(*) FROM linggan_opportunity_card_change").await,
        0
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM linggan_opportunity_opportunity_card"
        )
        .await,
        i64::try_from(total).unwrap()
    );
    let empty = rebuild_due_card_batch(&db, domain, &digest, 5)
        .await
        .unwrap();
    assert_eq!((empty.cards_built, empty.remaining), (0, 0));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn change_arriving_mid_batch_is_kept_for_the_next_batch() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let problems: Vec<Uuid> = sqlx::query_scalar(
        "SELECT problem_ref FROM linggan_opportunity_problem ORDER BY problem_ref LIMIT 2",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    let (first, second) = (problems[0], problems[1]);
    sqlx::query(
        "INSERT INTO linggan_opportunity_card_change(problem_ref,changed_at,queued_at) \
         SELECT p, clock_timestamp()-interval '1 day'+make_interval(secs=>o), \
           clock_timestamp()-interval '1 day'+make_interval(secs=>o) \
         FROM unnest($1::uuid[]) WITH ORDINALITY AS changed(p,o)",
    )
    .bind(&problems)
    .execute(db.pool())
    .await
    .unwrap();
    // Hold the batch after it has rebuilt `first` and before it can publish `second`.
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM linggan_opportunity_opportunity_card WHERE problem_ref=$1 FOR UPDATE",
    )
    .bind(second)
    .execute(&mut *barrier)
    .await
    .unwrap();
    let batch_db = db.clone();
    let batch = tokio::spawn(async move {
        let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
        rebuild_due_card_batch(&batch_db, domain, &digest, 5).await
    });
    assert!(
        wait_for_lock(
            &db,
            "%INSERT INTO linggan_opportunity_opportunity_card%",
            &batch
        )
        .await,
        "the batch must reach the second card"
    );
    // A source change for a Problem the batch already selected arrives now.
    let writer_db = db.clone();
    let writer = tokio::spawn(async move {
        sqlx::query("SELECT linggan_opportunity_card_mark_changed($1)")
            .bind(first)
            .execute(writer_db.pool())
            .await
    });
    assert!(
        wait_for_lock(&db, "%linggan_opportunity_card_mark_changed%", &writer).await,
        "the writer waits for the batch's marker lock"
    );
    barrier.rollback().await.unwrap();
    let report = batch.await.unwrap().unwrap();
    writer.await.unwrap().unwrap();
    assert_eq!(report.cards_built, 2);
    let markers: Vec<Uuid> =
        sqlx::query_scalar("SELECT problem_ref FROM linggan_opportunity_card_change")
            .fetch_all(db.pool())
            .await
            .unwrap();
    assert_eq!(
        markers,
        vec![first],
        "the late change survives the batch commit"
    );
    sqlx::query("UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '1 day', queued_at=clock_timestamp()-interval '1 day'")
        .execute(db.pool()).await.unwrap();
    let next = rebuild_due_card_batch(&db, domain, &digest, 5)
        .await
        .unwrap();
    assert_eq!((next.cards_built, next.remaining), (1, 0));
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn readers_see_only_whole_cards_while_a_batch_is_in_flight() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    let before = payloads(&db).await;
    add_domain_comment(&db, "scale-extra-reader").await;
    queue_everything_due(&db).await;
    let third: Uuid = sqlx::query_scalar(
        "SELECT problem_ref FROM linggan_opportunity_card_change ORDER BY LEAST(queued_at,changed_at),problem_ref OFFSET 2 LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query(
        "SELECT 1 FROM linggan_opportunity_opportunity_card WHERE problem_ref=$1 FOR UPDATE",
    )
    .bind(third)
    .execute(&mut *barrier)
    .await
    .unwrap();
    let batch_db = db.clone();
    let batch = tokio::spawn(async move {
        let digest = CommenterDigest::from_key(vec![42; 32]).unwrap();
        rebuild_due_card_batch(&batch_db, domain, &digest, 5).await
    });
    assert!(
        wait_for_lock(
            &db,
            "%INSERT INTO linggan_opportunity_opportunity_card%",
            &batch
        )
        .await
    );
    // Two cards are rewritten inside the open batch; readers still see the old whole cards.
    assert_eq!(payloads(&db).await, before);
    assert_cards_whole(&db).await;
    barrier.rollback().await.unwrap();
    let report = batch.await.unwrap().unwrap();
    assert_eq!(report.cards_built, 5);
    let after = payloads(&db).await;
    let changed = before
        .iter()
        .filter(|(problem, payload)| after.get(*problem) != Some(*payload))
        .count();
    assert_eq!(changed, 5, "exactly the committed batch is replaced");
    assert_cards_whole(&db).await;
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn incremental_batches_equal_a_full_rebuild() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    // New material reaches every Problem; the change detector queues them for the batches.
    add_domain_comment(&db, "scale-extra-equivalence").await;
    sqlx::query(
        "INSERT INTO linggan_comment_problem_membership(request_ref,signal_ordinal,definition_ref,origin_invocation_ref,created_at) \
         SELECT md5('scale-request:' || comment_external_id)::uuid,1,md5('scale-definition:2')::uuid, \
           '00000000-0000-4000-8000-000000004003','2026-11-05T00:00:00Z' \
         FROM linggan_material_comment WHERE comment_external_id='scale-c-2-2'",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let queued = queue_metric_changes(&db, domain, "2026-11-10T00:00:00Z", &digest)
        .await
        .unwrap();
    let problems = count(&db, "SELECT count(*) FROM linggan_opportunity_problem").await;
    assert_eq!(
        i64::try_from(queued.problems_queued).unwrap(),
        problems,
        "a denominator change queues every Problem"
    );
    sqlx::query("UPDATE linggan_opportunity_card_change SET changed_at=clock_timestamp()-interval '1 day', queued_at=clock_timestamp()-interval '1 day'")
        .execute(db.pool()).await.unwrap();
    loop {
        let batch = rebuild_due_card_batch(&db, domain, &digest, 4)
            .await
            .unwrap();
        if batch.remaining == 0 {
            break;
        }
    }
    let incremental = payloads(&db).await;
    let incremental_metrics = metric_rows(&db).await;
    let unchanged = queue_metric_changes(&db, domain, "2026-11-10T00:00:00Z", &digest)
        .await
        .unwrap();
    assert_eq!(
        unchanged.problems_queued, 0,
        "batches leave nothing to detect"
    );
    // One transaction over every Problem at the same as-of must produce identical results.
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(payloads(&db).await, incremental);
    assert_eq!(metric_rows(&db).await, incremental_metrics);
    assert_eq!(
        incremental.len(),
        usize::try_from(problems).unwrap(),
        "every Problem has a card"
    );
}

/// True once a query matching `pattern` waits on a lock; false if `task` ended first.
async fn wait_for_lock<T>(db: &Database, pattern: &str, task: &tokio::task::JoinHandle<T>) -> bool {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
                 WHERE datname=current_database() AND wait_event_type='Lock' AND query LIKE $1)",
            )
            .bind(pattern)
            .fetch_one(db.pool())
            .await
            .unwrap();
            if waiting {
                return true;
            }
            if task.is_finished() {
                return false;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no lock wait on {pattern}"))
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn readers_get_through_a_multi_batch_drain() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    // Stretch every batch's write phase to more than a second, longer than the readers'
    // former retry window, so overlapping reads are certain.
    sqlx::raw_sql(
        "CREATE FUNCTION synthetic_slow_card_write() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN PERFORM pg_sleep(0.25); RETURN NEW; END $$; \
         CREATE TRIGGER synthetic_slow_card_write AFTER UPDATE OF payload \
         ON linggan_opportunity_opportunity_card FOR EACH ROW EXECUTE FUNCTION synthetic_slow_card_write();",
    )
    .execute(db.pool())
    .await
    .unwrap();
    add_domain_comment(&db, "scale-extra-readers").await;
    queue_everything_due(&db).await;
    let (stop, readers) = start_readers(&db, domain);
    let mut batches = 0;
    loop {
        // Back to back, without the executor's pause: the readers' worst case.
        let batch = rebuild_due_card_batch(&db, domain, &digest, 5)
            .await
            .unwrap();
        batches += 1;
        if batch.remaining == 0 {
            break;
        }
    }
    stop.store(true, Ordering::Release);
    let mut stats = readers.await.unwrap();
    let summary = stats.summary();
    println!("readers during {batches} batches: {summary}");
    assert!(batches >= 4, "the drain must span several batches");
    assert!(stats.latencies.len() >= 10, "{summary}");
    assert_eq!(stats.busy, 0, "every read must get through: {summary}");
    assert!(stats.other_errors.is_empty(), "{:?}", stats.other_errors);
    assert!(
        stats.latencies.last().copied().unwrap_or_default() < Duration::from_secs(4),
        "a read waits at most one write phase: {summary}"
    );
}

#[tokio::test]
#[ignore = "requires the disposable opportunity PostgreSQL proof"]
async fn an_unfinished_full_rebuild_reports_what_remains() {
    let (db, domain, digest) = scale_database(Scale::SMALL).await;
    // A source change during the first batch keeps one more Problem queued than the
    // call's bound covers; the report must say so instead of claiming completion.
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert_eq!(report.remaining, 0);
    let problems = count(&db, "SELECT count(*) FROM linggan_opportunity_problem").await;
    assert_eq!(
        i64::try_from(report.cards_built).unwrap(),
        problems,
        "a finished full rebuild covers every Problem"
    );
    sqlx::raw_sql(
        "CREATE FUNCTION synthetic_requeue_during_batch() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN \
           INSERT INTO linggan_opportunity_card_change(problem_ref) \
           SELECT problem_ref FROM linggan_opportunity_problem p WHERE p.problem_ref<>NEW.problem_ref \
             AND NOT EXISTS(SELECT 1 FROM linggan_opportunity_card_change c WHERE c.problem_ref=p.problem_ref) \
           ORDER BY problem_ref LIMIT 1 ON CONFLICT DO NOTHING; \
           RETURN NEW; END $$; \
         CREATE TRIGGER synthetic_requeue_during_batch AFTER UPDATE OF payload \
         ON linggan_opportunity_opportunity_card FOR EACH ROW EXECUTE FUNCTION synthetic_requeue_during_batch();",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let report = rebuild_opportunity_cards(&db, domain, &digest, CardRebuildMode::Full)
        .await
        .unwrap();
    assert!(
        report.remaining > 0,
        "the bounded call stops with work left and reports it: {report:?}"
    );
    assert_eq!(
        usize::try_from(count(&db, "SELECT count(*) FROM linggan_opportunity_card_change").await)
            .unwrap(),
        report.remaining
    );
}
