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
    assert_eq!(
        select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred
    );
    refresh_at(&db, domain, Some(FIRST)).await.unwrap();
    assert_eq!(
        select_week(&db, domain, Some("2026-11-10T01:31:00Z"), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred
    );
    mark_v2_projection_pending(&db, domain).await.unwrap();
    assert_eq!(
        select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Deferred
    );
    assert!(!refresh_at(&db, domain, Some(FIRST)).await.unwrap().changed);

    sqlx::query("UPDATE linggan_opportunity_v2_snapshot SET total=NULL WHERE rank_position=1")
        .execute(db.pool())
        .await
        .unwrap();
    assert_failed_batch_rolls_back(&db, domain).await;
    let before = snapshot_bytes(&db).await;
    let start = Instant::now();
    let Selection::Selected(report) = select_week(&db, domain, Some(FIRST), MIN_EXPLORATION)
        .await
        .unwrap()
    else {
        panic!("current verified snapshot should produce a weekly result");
    };
    eprintln!(
        "A3 isolated 37 cards / 115 supports: selection_ms={:.3}, eligible={}, queued={}, unknown_readouts={}",
        start.elapsed().as_secs_f64() * 1000.0,
        report.eligible,
        report.queued,
        report.unknown_readouts
    );
    assert_eq!(before, snapshot_bytes(&db).await);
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

    // The start of the Shanghai week is Sunday at 16:00 UTC.
    assert_eq!(
        select_week(&db, domain, Some(SECOND), 0).await.unwrap(),
        Selection::Deferred
    );
    refresh_at(&db, domain, Some(SECOND)).await.unwrap();
    assert_eq!(
        select_week(&db, domain, Some("2026-11-15T15:59:59Z"), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(report.clone())
    );

    let (a, b) = tokio::join!(
        select_week(&db, domain, Some(SECOND), 0),
        select_week(&db, domain, Some(SECOND), 0),
    );
    let report = match (a.unwrap(), b.unwrap()) {
        (Selection::Selected(report), Selection::Existing(replay))
        | (Selection::Existing(replay), Selection::Selected(report))
            if report == replay =>
        {
            report
        }
        other => panic!("expected one committed batch: {other:?}"),
    };
    assert_eq!((report.week.as_str(), report.picked), ("2026-11-16", 0));
    let (decisions, cooling, ideas): (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE result='cooling_down' AND ineligible_until='2026-12-07'),
                (SELECT count(*) FROM linggan_creation_idea_box)
         FROM linggan_opportunity_v2_decision WHERE week='2026-11-16'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!((decisions, cooling, ideas), (37, 8, 8));
    assert_eq!(report.queued, report.eligible);
    assert_eq!(
        select_week(&db, domain, Some(SECOND), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(report.clone())
    );
    // A withdrawal before the next batch invalidates the previous verification, but
    // a completed batch still replays its original receipt after the source is restricted.
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction
            (content_public_ref, comment_external_id, restricted_at, reason)
         SELECT c.content_public_ref, c.comment_external_id, $1::timestamptz, 'synthetic'
         FROM linggan_opportunity_v2_decision d
         JOIN linggan_comment_problem_definition p USING (problem_ref)
         JOIN linggan_comment_research_request r ON r.request_ref=p.source_request_ref
         JOIN linggan_material_comment c ON c.material_ref=r.source_ref
         WHERE d.result='picked' ORDER BY d.rank_position LIMIT 1",
    )
    .bind(SECOND)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(
        select_week(&db, domain, Some(SECOND), MIN_EXPLORATION)
            .await
            .unwrap(),
        Selection::Existing(report),
    );
}

async fn assert_failed_batch_rolls_back(db: &Database, domain: Uuid) {
    sqlx::raw_sql(
        "CREATE FUNCTION test_fail_decision() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'synthetic decision write failure'; END $$;
         CREATE TRIGGER test_fail_decision BEFORE INSERT ON linggan_opportunity_v2_decision
         FOR EACH ROW EXECUTE FUNCTION test_fail_decision()",
    )
    .execute(db.pool())
    .await
    .unwrap();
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
