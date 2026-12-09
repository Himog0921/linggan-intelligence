use super::*;
use crate::opportunity::v2_refresh::{
    mark_v2_projection_pending, refresh_at,
    tests::{FULL_MIGRATIONS, seed, snapshot_bytes},
};
use linggan_storage_postgres::testing::isolated_proof_schema;
use std::time::Instant;

const FIRST: &str = "2026-11-10T00:00:00Z";
const SECOND: &str = "2026-11-15T16:00:00Z";

#[tokio::test]
#[ignore = "requires scripts/test-opportunity-postgres.sh and an isolated PostgreSQL proof database"]
async fn selects_once_in_rank_order_and_rechecks_readiness() {
    let domain = ADHD_DOMAIN_REF.parse().unwrap();
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("owned proof database"),
        "opportunity_v2_selection",
        FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    seed(&db, domain).await;
    assert!(matches!(
        select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred(attempt) if attempt.reason == DeferredReason::SnapshotMissing
    ));
    refresh_at(&db, domain, Some(FIRST)).await.unwrap();
    assert!(matches!(
        select_week(&db, domain, Some("2026-11-10T01:31:00Z"), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred(attempt) if attempt.reason == DeferredReason::SnapshotStale
    ));
    mark_v2_projection_pending(&db, domain).await.unwrap();
    assert!(matches!(
        select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred(attempt) if attempt.reason == DeferredReason::ProjectionPending
    ));
    assert!(!refresh_at(&db, domain, Some(FIRST)).await.unwrap().changed);

    assert_readiness_lifecycle(&db, domain).await;
    assert_failed_tick_alerts(&db, domain).await;
    sqlx::query("UPDATE linggan_opportunity_v2_snapshot SET total=NULL WHERE rank_position=1")
        .execute(db.pool())
        .await
        .unwrap();
    assert_failed_batch_rolls_back(&db, domain).await;
    let mut writer = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_material_comment_restriction IN ROW EXCLUSIVE MODE")
        .execute(&mut *writer)
        .await
        .unwrap();
    assert!(matches!(
        select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred(attempt) if attempt.reason == DeferredReason::InputsBusy
    ));
    writer.rollback().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_creation_idea_box")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );
    let mut collector = db.pool().begin().await.unwrap();
    sqlx::query("LOCK TABLE linggan_material_comment IN ROW EXCLUSIVE MODE")
        .execute(&mut *collector)
        .await
        .unwrap();
    sqlx::query("LOCK TABLE linggan_opportunity_comment_fact IN SHARE UPDATE EXCLUSIVE MODE")
        .execute(&mut *collector)
        .await
        .unwrap();
    let first_report = assert_first_batch(&db, domain).await;
    collector.rollback().await.unwrap();
    assert_second_batch(&db, domain, &first_report).await;
    assert_expiry_and_missing_voice(&db, domain).await;
    assert_late_failure_preserves_ready(&db, domain, &first_report.week).await;
    assert_recent_correction_cooldown(&db, domain).await;
    assert_withdrawal_keeps_pick(&db, domain, first_report).await;
}

async fn assert_readiness_lifecycle(db: &Database, domain: Uuid) {
    let mut tx = db.pool().begin().await.unwrap();
    let before = SelectionClock::read(&mut tx, Some("2026-11-09T03:59:59Z"))
        .await
        .unwrap();
    let noon = SelectionClock::read(&mut tx, Some("2026-11-09T04:00:00Z"))
        .await
        .unwrap();
    let following_noon = SelectionClock::read(&mut tx, Some("2026-11-16T04:00:00Z"))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    for clock in [before, noon, following_noon] {
        let Selection::Deferred(attempt) = clock.defer(DeferredReason::ProjectionPending) else {
            unreachable!();
        };
        readiness::record_attempt(db, domain, &attempt)
            .await
            .unwrap();
        readiness::record_attempt(db, domain, &attempt)
            .await
            .unwrap();
    }
    readiness::record_completed(db, "2026-11-16").await.unwrap();
    let states: Vec<String> = sqlx::query_scalar(
        "SELECT to_state FROM linggan_automation_readiness_transition
         WHERE signal_key='opportunity_v2_weekly_selection' ORDER BY signal_revision",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(states, ["warn", "alert", "unknown", "alert", "ok"]);
}

async fn assert_failed_tick_alerts(db: &Database, domain: Uuid) {
    let after_noon = Some("2026-11-09T04:00:00Z");
    refresh_at(db, domain, after_noon).await.unwrap();
    install_rejecting_trigger(db).await;
    assert!(
        run_selection_attempt(db, domain, after_noon, Duration::from_secs(15))
            .await
            .unwrap_err()
            .to_string()
            .contains("synthetic decision write failure")
    );
    sqlx::query("DROP TRIGGER test_fail_decision ON linggan_opportunity_v2_decision")
        .execute(db.pool())
        .await
        .unwrap();
    let mut blocker = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("opportunity_v2_week:{domain}:2026-11-16"))
        .execute(&mut *blocker)
        .await
        .unwrap();
    assert!(matches!(
        run_selection_attempt(
            db,
            domain,
            Some("2026-11-16T04:00:00Z"),
            Duration::from_millis(100)
        )
        .await,
        Err(SelectionError::TimedOut)
    ));
    blocker.rollback().await.unwrap();
    let reasons: Vec<String> = sqlx::query_scalar(
        "SELECT evidence #>> '{attempt,reason}'
         FROM linggan_automation_readiness_transition
         WHERE signal_key='opportunity_v2_weekly_selection' AND to_state='alert'
           AND evidence #>> '{attempt,reason}' IN ('selection_failed','selection_timed_out')
         ORDER BY signal_revision",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(reasons, ["selection_failed", "selection_timed_out"]);
    refresh_at(db, domain, Some(FIRST)).await.unwrap();
}

async fn assert_late_failure_preserves_ready(db: &Database, domain: Uuid, week: &str) {
    let publishing_week = "2026-12-14";
    let mut publisher = db.pool().begin().await.unwrap();
    readiness::lock_receipt_boundary(&mut publisher, domain, publishing_week)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_selection_week
            (domain_ref,week,snapshot_ref,policy_version,quota,picked_at,report)
         SELECT domain_ref,$3::date,snapshot_ref,policy_version,quota,picked_at,report
         FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date",
    )
    .bind(domain)
    .bind(week)
    .bind(publishing_week)
    .execute(&mut *publisher)
    .await
    .unwrap();

    let attempt = DeferredAttempt {
        week: publishing_week.into(),
        overdue: true,
        reason: DeferredReason::SelectionTimedOut,
    };
    let observation = readiness::record_attempt(db, domain, &attempt);
    tokio::pin!(observation);
    tokio::select! {
        result = &mut observation => panic!("readiness ran before the publication committed: {result:?}"),
        () = tokio::time::sleep(Duration::from_millis(100)) => {}
    }
    publisher.commit().await.unwrap();
    observation.await.unwrap();
    let state: String = sqlx::query_scalar(
        "SELECT to_state FROM linggan_automation_readiness_transition
         WHERE signal_key='opportunity_v2_weekly_selection' ORDER BY signal_revision DESC LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(state, "ok");
}

async fn assert_first_batch(db: &Database, domain: Uuid) -> Report {
    let before = snapshot_bytes(db).await;
    let start = Instant::now();
    let report = select_concurrently(db, domain, FIRST, MIN_EXPLORATION).await;
    eprintln!(
        "A3 isolated 37 cards / 115 supports: selection_ms={:.3}, eligible={}, queued={}, unknown_readouts={}",
        start.elapsed().as_secs_f64() * 1000.0,
        report.eligible,
        report.queued,
        report.unknown_readouts
    );
    assert_eq!(before, snapshot_bytes(db).await);
    assert_eq!(report.week, "2026-11-09");
    assert_eq!(report.picked, 8);
    assert_eq!(report.eligible + report.ineligible, 37);
    assert!(report.queued > 0 && report.unknown_readouts > 0);
    let (ranks, ideas, unknown, audited): (Vec<i32>, i64, bool, bool) = sqlx::query_as(
        "SELECT array_agg(d.rank_position ORDER BY d.rank_position),
                count(i.idea_ref),
                bool_or(d.why_facts #> '{demand,total}' = 'null'::jsonb AND d.rank_position=1),
                bool_and(d.note::jsonb ->> 'snapshotRef'=$1 AND d.actor_type='system' AND d.policy_version=$2)
         FROM linggan_opportunity_v2_decision d
         JOIN linggan_creation_idea_box i ON i.idea_ref=d.creation_idea_ref
         WHERE d.result='picked'",
    ).bind(report.snapshot_ref.to_string()).bind(POLICY_VERSION).fetch_one(db.pool()).await.unwrap();
    assert_eq!(ranks, (1..=8).collect::<Vec<_>>());
    assert_eq!(ideas, 8);
    assert!(unknown && audited);
    let queued_ranks: Vec<i32> = sqlx::query_scalar(
        "SELECT rank_position FROM linggan_opportunity_v2_decision WHERE result='queued' ORDER BY rank_position",
    ).fetch_all(db.pool()).await.unwrap();
    assert_eq!(
        queued_ranks,
        (9..=report.eligible as i32).collect::<Vec<_>>()
    );
    report
}

async fn assert_second_batch(db: &Database, domain: Uuid, first_report: &Report) {
    // The start of the Shanghai week is Sunday at 16:00 UTC.
    assert!(matches!(
        select_week(db, domain, Some(SECOND), 0).await.unwrap(),
        Selection::Deferred(attempt) if attempt.reason == DeferredReason::SnapshotStale
    ));
    refresh_at(db, domain, Some(SECOND)).await.unwrap();
    assert!(matches!(
        select_week(db, domain, Some("2026-11-15T15:59:59Z"), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(old) if &old == first_report
    ));

    let report = select_concurrently(db, domain, SECOND, 0).await;
    assert_eq!((report.week.as_str(), report.picked), ("2026-11-16", 0));
    let (decisions, cooling, ideas): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE result='cooling_down' AND ineligible_until='2026-12-07'),
                (SELECT count(*) FROM linggan_creation_idea_box)
         FROM linggan_opportunity_v2_decision WHERE week='2026-11-16'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!((decisions, cooling, ideas), (37, 8, 8));
    assert_eq!(report.queued, report.eligible);
    assert_eq!(
        select_week(db, domain, Some(SECOND), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(report)
    );
}

async fn assert_expiry_and_missing_voice(db: &Database, domain: Uuid) {
    let at = Some("2026-12-06T16:00:00Z");
    refresh_at(db, domain, at).await.unwrap();
    sqlx::query(
        "UPDATE linggan_opportunity_v2_snapshot SET voice_material_refs='{}'
         WHERE rank_position=(SELECT max(rank_position) FROM linggan_opportunity_v2_snapshot)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let Selection::Selected(report) = select_week(db, domain, at, 0).await.unwrap() else {
        panic!("expected a batch at the four-week boundary");
    };
    assert_eq!(
        (report.week.as_str(), report.eligible, report.ineligible),
        ("2026-12-07", 36, 1)
    );
    let (cooling, unvoiced): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE result='cooling_down'),
                count(*) FILTER (WHERE result='ineligible' AND ineligible_reason='no_live_voice')
         FROM linggan_opportunity_v2_decision WHERE week='2026-12-07'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((cooling, unvoiced), (0, 1));
}

async fn assert_recent_correction_cooldown(db: &Database, domain: Uuid) {
    use crate::opportunity::v2_commands::{Command, CorrectionReason, execute_in};

    let (pick, problem): (Uuid, Uuid) = sqlx::query_as(
        "SELECT decision_ref,problem_ref FROM linggan_opportunity_v2_decision
         WHERE domain_ref=$1 AND week='2026-11-09' AND result='picked' AND rank_position=1",
    )
    .bind(domain)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let member = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES($1,$2,'Synthetic operator','operator','active','fixture-no-login',now())",
    )
    .bind(member)
    .bind(format!("{member}@test.invalid"))
    .execute(db.pool())
    .await
    .unwrap();

    let mut tx = db.pool().begin().await.unwrap();
    let applied = execute_in(
        &mut tx,
        member,
        "Synthetic operator",
        Uuid::new_v4(),
        &Command::Correct {
            pick,
            reason: CorrectionReason::RecentlyDone,
            note: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(applied.status, 200, "{}", applied.body);
    let correction = serde_json::from_value(applied.body["decisionRef"].clone()).unwrap();
    tx.commit().await.unwrap();

    for (week, at, expected) in [
        ("2026-12-07", "2026-12-06T16:00:00Z", Some("2027-01-04")),
        ("2026-12-28", "2026-12-27T16:00:00Z", Some("2027-01-04")),
        ("2027-01-04", "2027-01-03T16:00:00Z", None),
    ] {
        assert_eq!(
            cooldown_at(db, domain, problem, week, at).await.as_deref(),
            expected
        );
    }

    let mut tx = db.pool().begin().await.unwrap();
    let applied = execute_in(
        &mut tx,
        member,
        "Synthetic operator",
        Uuid::new_v4(),
        &Command::Undo { correction },
    )
    .await
    .unwrap();
    assert_eq!(applied.status, 200, "{}", applied.body);
    tx.commit().await.unwrap();
    assert_eq!(
        cooldown_at(db, domain, problem, "2026-11-30", "2026-11-29T16:00:00Z")
            .await
            .as_deref(),
        Some("2026-12-07")
    );
    assert_eq!(
        cooldown_at(db, domain, problem, "2026-12-07", "2026-12-06T16:00:00Z").await,
        None
    );
}

async fn cooldown_at(
    db: &Database,
    domain: Uuid,
    problem: Uuid,
    week: &str,
    at: &str,
) -> Option<String> {
    refresh_at(db, domain, Some(at)).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let candidates = load_candidates(&mut tx, domain, week, at).await.unwrap();
    tx.rollback().await.unwrap();
    candidates
        .into_iter()
        .find(|candidate| candidate.problem_ref == problem)
        .unwrap()
        .ineligible_until
}

async fn select_concurrently(db: &Database, domain: Uuid, at: &str, quota: i32) -> Report {
    let (a, b) = tokio::join!(
        select_week(db, domain, Some(at), quota),
        select_week(db, domain, Some(at), quota),
    );
    match (a.unwrap(), b.unwrap()) {
        (Selection::Selected(report), Selection::Existing(replay))
        | (Selection::Existing(replay), Selection::Selected(report))
            if report == replay =>
        {
            report
        }
        other => panic!("expected one committed batch: {other:?}"),
    }
}

async fn assert_withdrawal_keeps_pick(db: &Database, domain: Uuid, first_report: Report) {
    // A completed batch still replays its original picks after their sources are restricted.
    let removed = sqlx::query(
        "INSERT INTO linggan_material_comment_restriction
            (content_public_ref, comment_external_id, restricted_at, reason)
         SELECT c.content_public_ref, c.comment_external_id, $1::timestamptz, 'synthetic'
         FROM linggan_opportunity_v2_decision d
         JOIN linggan_comment_problem_definition p USING (problem_ref)
         JOIN linggan_comment_research_request r ON r.request_ref=p.source_request_ref
         JOIN linggan_material_comment c ON c.material_ref=r.source_ref
         WHERE d.result='picked' ORDER BY d.rank_position LIMIT 1",
    )
    .bind("2026-11-10T00:05:00Z")
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(removed.rows_affected(), 1);
    let (ideas, safe_names): (i64, bool) = sqlx::query_as(
        "SELECT count(*), bool_and(r.document->>'ideaName' LIKE '机会卡 2026-11-09 · 第 % 名')
         FROM linggan_opportunity_v2_decision d
         JOIN linggan_creation_idea_box i ON i.idea_ref=d.creation_idea_ref
         JOIN linggan_creation_work w ON w.work_ref=i.anchor_work_ref
         JOIN linggan_creation_revision r ON r.revision_ref=w.current_revision_ref
         WHERE d.week='2026-11-09' AND d.result='picked'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((ideas, safe_names), (8, true));
    assert_eq!(
        select_week(db, domain, Some("2026-11-10T00:06:00Z"), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(first_report),
    );
}

async fn assert_failed_batch_rolls_back(db: &Database, domain: Uuid) {
    install_rejecting_trigger(db).await;
    let error = select_week(db, domain, Some(FIRST), MIN_EXPLORATION)
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("synthetic decision write failure"),
        "{error}"
    );
    let counts: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_creation_idea_box),
                (SELECT count(*) FROM linggan_opportunity_v2_decision),
                (SELECT count(*) FROM linggan_opportunity_v2_selection_week)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(counts, (0, 0, 0));
    sqlx::query("DROP TRIGGER test_fail_decision ON linggan_opportunity_v2_decision")
        .execute(db.pool())
        .await
        .unwrap();
}

async fn install_rejecting_trigger(db: &Database) {
    sqlx::raw_sql(
        "CREATE OR REPLACE FUNCTION test_fail_decision() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'synthetic decision write failure'; END $$;
         CREATE TRIGGER test_fail_decision BEFORE INSERT ON linggan_opportunity_v2_decision
         FOR EACH ROW EXECUTE FUNCTION test_fail_decision()",
    )
    .execute(db.pool())
    .await
    .unwrap();
}
