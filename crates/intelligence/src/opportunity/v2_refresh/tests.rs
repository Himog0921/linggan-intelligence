use super::{SnapshotRefresh, SnapshotRefreshError, refresh_at};
use crate::opportunity::{CommenterDigest, project_comment_mentions_for_domain};
use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use sqlx::Row;
use std::time::Instant;
use uuid::Uuid;

#[path = "../../../tests/support/opportunity_dataset.rs"]
#[allow(
    dead_code,
    reason = "A2 uses the catalog seed without the other proof overlays"
)]
mod opportunity_dataset;

mod full_schema {
    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../apps/api/src/local_web/full_schema_fixture.rs"
    ));
}

pub(in crate::opportunity) const FULL_MIGRATIONS: &str = full_schema::FULL_MIGRATIONS;

type VoiceState = (String, Option<String>, bool, Option<Uuid>);
type Readouts = (Option<i64>, Option<i64>, Option<i64>);

#[tokio::test]
#[ignore = "requires scripts/test-opportunity-postgres.sh and an isolated PostgreSQL proof database"]
async fn refreshes_v2_demand_and_retains_safe_tombstones() {
    let domain = opportunity_dataset::DOMAIN.parse::<Uuid>().unwrap();
    let db = isolated_proof_schema(
        &std::env::var("OPPORTUNITY_PROOF_DATABASE_URL").expect("owned proof database"),
        "opportunity_v2_refresh",
        full_schema::FULL_MIGRATIONS,
    )
    .await
    .unwrap();
    seed(&db, domain).await;

    let start = Instant::now();
    assert_eq!(
        refresh_at(&db, domain, Some(opportunity_dataset::AS_OF))
            .await
            .unwrap(),
        SnapshotRefresh {
            changed: true,
            cards: 37
        }
    );
    let publish_ms = start.elapsed().as_secs_f64() * 1_000.0;
    let before = snapshot_bytes(&db).await;

    let start = Instant::now();
    assert_eq!(
        refresh_at(&db, domain, Some("2026-11-10T00:01:00Z"))
            .await
            .unwrap(),
        SnapshotRefresh {
            changed: false,
            cards: 37
        }
    );
    let repeat_ms = start.elapsed().as_secs_f64() * 1_000.0;
    assert_eq!(before, snapshot_bytes(&db).await);
    eprintln!(
        "A2 isolated 37 cards / 115 support rows: publish_ms={publish_ms:.3}, repeat_ms={repeat_ms:.3}"
    );

    assert_initial_facts(&db).await;
    assert_page_projection(&db).await;
    assert_work_likes_publish_new_generation(&db, domain).await;
    assert_pagination_generation_changes(&db, domain).await;
    let before_withdrawal = snapshot_bytes(&db).await;
    withdraw_definition_source(&db).await;
    assert_rollback(&db, domain, &before_withdrawal).await;
    assert_tombstone_snapshot(&db, domain).await;
    assert_merge_refreshes_canonical_problem(&db, domain).await;
    assert_known_zero_and_unknown_readouts(&db, domain).await;
}

async fn assert_page_projection(db: &Database) {
    let (comments, works, matching): (i64, i64, bool) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_opportunity_v2_page_comment
                  WHERE problem_ref=md5('v2-problem:1')::uuid),
                (SELECT count(*) FROM linggan_opportunity_v2_page_work
                  WHERE problem_ref=md5('v2-problem:1')::uuid),
                NOT EXISTS (
                  SELECT 1 FROM linggan_opportunity_v2_page_comment c
                  JOIN linggan_opportunity_v2_page_generation g USING(domain_ref)
                  JOIN linggan_opportunity_v2_snapshot s ON s.problem_ref=c.problem_ref
                  WHERE c.snapshot_ref<>g.snapshot_ref OR c.snapshot_ref<>s.snapshot_ref
                )",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((comments, works, matching), (3, 2, true));
}

async fn assert_work_likes_publish_new_generation(db: &Database, domain: Uuid) {
    use crate::opportunity::v2_read::{PageQuery, read_works};
    let problem = sqlx::query_scalar("SELECT md5('v2-problem:1')::uuid")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let before = snapshot_bytes(db).await;
    let old_works = read_works(db, domain, problem, &PageQuery::default())
        .await
        .unwrap();
    sqlx::raw_sql(
        "BEGIN;
         SET LOCAL session_replication_role = replica;
         UPDATE linggan_material_content_detail SET like_count=987654,like_count_state='KNOWN'
         WHERE content_public_ref='00000000-0000-4000-8000-000000000100';
         COMMIT;",
    )
    .execute(db.pool())
    .await
    .unwrap();
    assert!(
        refresh_at(db, domain, Some("2026-11-10T00:01:05Z"))
            .await
            .unwrap()
            .changed
    );
    let after = read_works(db, domain, problem, &PageQuery::default())
        .await
        .unwrap();
    assert!(
        after["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|work| work["likes"] == 987654)
    );
    assert_eq!(old_works["total"], after["total"]);
    assert_ne!(before, snapshot_bytes(db).await);
}

pub(in crate::opportunity) async fn seed(db: &Database, domain: Uuid) {
    opportunity_dataset::build(db).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    sqlx::raw_sql(include_str!("seed.sql"))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(matches!(
        refresh_at(db, domain, Some(opportunity_dataset::AS_OF)).await,
        Err(SnapshotRefreshError::ProjectionPending)
    ));
    assert_eq!(snapshot_bytes(db).await, "[]");
    let report = project_comment_mentions_for_domain(
        db,
        &CommenterDigest::from_key(vec![42; 32]).unwrap(),
        domain,
    )
    .await
    .unwrap();
    assert_eq!(report.source_memberships, 115);
    assert_eq!(report.inserted, 115);
}

pub(in crate::opportunity) async fn snapshot_bytes(db: &Database) -> String {
    sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY problem_ref), '[]'::jsonb)::text
         FROM linggan_opportunity_v2_snapshot s",
    )
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn voices(db: &Database, problem: i32) -> Vec<VoiceState> {
    sqlx::query_as(
        "SELECT comment_external_id, time_basis, tombstone, readable_ref
         FROM linggan_opportunity_v2_snapshot_voice
         WHERE problem_ref=md5('v2-problem:' || $1::integer)::uuid ORDER BY ordinal",
    )
    .bind(problem)
    .fetch_all(db.pool())
    .await
    .unwrap()
}

async fn assert_initial_facts(db: &Database) {
    let row = sqlx::query(
        "SELECT total, recent_new, works, rank_position, kind, external_count, external_top_likes,
                own_count, own_top_reads, valid_angles, angles_pending
         FROM linggan_opportunity_v2_snapshot WHERE problem_ref=md5('v2-problem:1')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        row.get::<i64, _>("total"),
        2,
        "repeat member is counted once; sample is under three"
    );
    assert_eq!(
        row.get::<i64, _>("recent_new"),
        1,
        "old platform time beats later fallback"
    );
    assert_eq!(row.get::<i64, _>("works"), 2);
    assert_eq!(row.get::<i32, _>("rank_position"), 37);
    assert_eq!(row.get::<Option<String>, _>("kind"), None);
    for field in [
        "external_count",
        "external_top_likes",
        "own_count",
        "own_top_reads",
    ] {
        assert_eq!(
            row.get::<Option<i64>, _>(field),
            None,
            "{field} stays unknown"
        );
    }
    assert_eq!(row.get::<Option<i32>, _>("valid_angles"), None);
    assert!(row.get::<bool, _>("angles_pending"));
    let voice_rows = voices(db, 1).await;
    assert_eq!(
        voice_rows
            .iter()
            .map(|v| (v.0.as_str(), v.1.as_deref()))
            .collect::<Vec<_>>(),
        [
            ("c-work-0-202", Some("first_observed")),
            ("c-work-1-201", Some("platform")),
            ("c-work-0-201", Some("platform")),
        ]
    );
    assert!(voice_rows.iter().all(|v| !v.2 && v.3.is_some()));
    let fallback_only: (i64, i64) = sqlx::query_as(
        "SELECT total, recent_new FROM linggan_opportunity_v2_snapshot WHERE problem_ref=md5('v2-problem:2')::uuid",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        fallback_only,
        (3, 3),
        "missing platform time still counts recent authors"
    );
    let boundary: (i64, i64) = sqlx::query_as(
        "SELECT total, recent_new FROM linggan_opportunity_v2_snapshot WHERE problem_ref=md5('v2-problem:4')::uuid",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        boundary,
        (3, 2),
        "the boundary Shanghai day counts; a precise instant before cutoff does not"
    );
}

async fn assert_pagination_generation_changes(db: &Database, domain: Uuid) {
    let card = "SELECT to_jsonb(s) FROM linggan_opportunity_v2_snapshot s
                WHERE problem_ref=md5('v2-problem:3')::uuid";
    let before: serde_json::Value = sqlx::query_scalar(card).fetch_one(db.pool()).await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO linggan_comment_research_result (request_ref, invocation_ref, result, created_at)
         VALUES (md5('v2-request:c-work-0-505')::uuid, md5('v2-invocation')::uuid, '{}', '2026-11-10T00:01:10Z');
         INSERT INTO linggan_comment_problem_membership (request_ref, signal_ordinal, definition_ref, origin_invocation_ref)
         VALUES (md5('v2-request:c-work-0-505')::uuid, 0, md5('v2-definition:3')::uuid, md5('v2-invocation')::uuid)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    project_comment_mentions_for_domain(
        db,
        &CommenterDigest::from_key(vec![42; 32]).unwrap(),
        domain,
    )
    .await
    .unwrap();
    assert!(
        refresh_at(db, domain, Some("2026-11-10T00:01:30Z"))
            .await
            .unwrap()
            .changed
    );
    let after: serde_json::Value = sqlx::query_scalar(card).fetch_one(db.pool()).await.unwrap();
    assert_ne!(before["snapshot_ref"], after["snapshot_ref"]);
    assert_ne!(before["computed_at"], after["computed_at"]);
    assert_same_readouts(&before, &after);
    assert!(
        refresh_at(db, domain, Some("2026-11-10T00:01:50Z"))
            .await
            .unwrap()
            .changed,
        "the low-liked repeat comment ages out of the recent page"
    );
    let expired: serde_json::Value = sqlx::query_scalar(card).fetch_one(db.pool()).await.unwrap();
    assert_ne!(after["snapshot_ref"], expired["snapshot_ref"]);
    assert_same_readouts(&after, &expired);
}

fn assert_same_readouts(before: &serde_json::Value, after: &serde_json::Value) {
    for field in [
        "total",
        "recent_new",
        "works",
        "rank_position",
        "voice_material_refs",
    ] {
        assert_eq!(
            before[field], after[field],
            "page membership changed without changing {field}"
        );
    }
}

async fn withdraw_definition_source(db: &Database) {
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref, comment_external_id, restricted_at, reason)
         SELECT content_public_ref, comment_external_id, '2026-11-10T00:02:00Z', 'synthetic'
         FROM linggan_material_comment
         WHERE comment_external_id IN ('c-work-0-201', 'c-work-0-308', 'c-work-0-313', 'c-work-0-314')",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let voice_rows = voices(db, 1).await;
    assert_eq!(voice_rows.len(), 3);
    let withdrawn = voice_rows.iter().find(|v| v.0 == "c-work-0-201").unwrap();
    assert!(
        withdrawn.2 && withdrawn.3.is_none(),
        "read becomes a tombstone before refresh"
    );
}

async fn assert_rollback(db: &Database, domain: Uuid, before: &str) {
    sqlx::raw_sql(
        "CREATE FUNCTION v2_test_fail_write() RETURNS trigger LANGUAGE plpgsql AS
         $$ BEGIN RAISE EXCEPTION 'synthetic snapshot write failure'; END $$;
         CREATE TRIGGER v2_test_fail_write BEFORE INSERT ON linggan_opportunity_v2_snapshot
          FOR EACH ROW EXECUTE FUNCTION v2_test_fail_write()",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let error = refresh_at(db, domain, Some("2026-11-10T00:03:00Z"))
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("synthetic snapshot write failure")
    );
    assert_eq!(
        before,
        snapshot_bytes(db).await,
        "a failed refresh leaves the previous generation intact"
    );
    sqlx::raw_sql(
        "DROP TRIGGER v2_test_fail_write ON linggan_opportunity_v2_snapshot;
         DROP FUNCTION v2_test_fail_write()",
    )
    .execute(db.pool())
    .await
    .unwrap();
}

async fn assert_tombstone_snapshot(db: &Database, domain: Uuid) {
    let as_of = Some("2026-11-10T00:03:00Z");
    let report = refresh_at(db, domain, as_of).await.unwrap();
    assert_eq!(
        report,
        SnapshotRefresh {
            changed: true,
            cards: 35
        }
    );
    let states: Vec<(String, bool)> = sqlx::query_as(
        "SELECT p.state, s.problem_ref IS NOT NULL
         FROM linggan_comment_problem_current p LEFT JOIN linggan_opportunity_v2_snapshot s USING (problem_ref)
         WHERE p.problem_ref IN (md5('v2-problem:1')::uuid, md5('v2-problem:4')::uuid)
         ORDER BY p.state",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(
        states,
        [("candidate".into(), false), ("formal".into(), false)]
    );
    let retained = voices(db, 2).await;
    assert_eq!(retained.iter().filter(|v| !v.2 && v.3.is_some()).count(), 2);
    assert!(
        retained
            .iter()
            .any(|v| v.0 == "c-work-0-308" && v.2 && v.3.is_none())
    );

    let before = snapshot_bytes(db).await;
    assert!(!refresh_at(db, domain, as_of).await.unwrap().changed);
    sqlx::query("DELETE FROM linggan_opportunity_v2_snapshot")
        .execute(db.pool())
        .await
        .unwrap();
    assert!(refresh_at(db, domain, as_of).await.unwrap().changed);
    assert_eq!(
        before,
        snapshot_bytes(db).await,
        "rebuilds tombstones from source after dropping the snapshot"
    );
}

async fn assert_merge_refreshes_canonical_problem(db: &Database, domain: Uuid) {
    let before = snapshot_bytes(db).await;
    sqlx::query(
        "INSERT INTO linggan_comment_problem_redirect (
            redirect_ref, from_problem_ref, to_problem_ref, decision_invocation_ref
         ) VALUES(gen_random_uuid(), md5('v2-problem:3')::uuid, md5('v2-problem:2')::uuid, md5('v2-invocation')::uuid)",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let as_of = Some("2026-11-10T00:04:00Z");
    assert!(matches!(
        refresh_at(db, domain, as_of).await,
        Err(SnapshotRefreshError::ProjectionPending)
    ));
    assert_eq!(before, snapshot_bytes(db).await);
    project_comment_mentions_for_domain(
        db,
        &CommenterDigest::from_key(vec![42; 32]).unwrap(),
        domain,
    )
    .await
    .unwrap();
    let merged = refresh_at(db, domain, as_of).await.unwrap();
    assert_eq!(
        merged,
        SnapshotRefresh {
            changed: true,
            cards: 34
        }
    );
    let actual: (i64, i64, i32) = sqlx::query_as(
        "SELECT total, recent_new, rank_position FROM linggan_opportunity_v2_snapshot
         WHERE problem_ref=md5('v2-problem:2')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(actual, (9, 8, 1));
    let legacy_left: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM linggan_opportunity_v2_snapshot
                        WHERE problem_ref=md5('v2-problem:3')::uuid)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(!legacy_left);
}

async fn assert_known_zero_and_unknown_readouts(db: &Database, domain: Uuid) {
    sqlx::raw_sql(
        "UPDATE linggan_opportunity_comment_mention SET excluded_reason='marketing'
         WHERE problem_ref=md5('v2-problem:5')::uuid;
         UPDATE linggan_opportunity_comment_mention SET commenter_hash=NULL, excluded_reason='commenter_unknown'
         WHERE problem_ref=md5('v2-problem:6')::uuid",
    )
    .execute(db.pool()).await.unwrap();
    refresh_at(db, domain, Some("2026-11-10T00:05:00Z"))
        .await
        .unwrap();
    let readouts = "SELECT total, recent_new, works FROM linggan_opportunity_v2_snapshot
                   WHERE problem_ref=md5('v2-problem:' || $1::integer)::uuid";
    let excluded: Readouts = sqlx::query_as(readouts)
        .bind(5)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(excluded, (Some(0), Some(0), Some(0)));
    let anonymous: Readouts = sqlx::query_as(readouts)
        .bind(6)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(anonymous, (None, None, Some(1)));
    let works: Vec<Option<i64>> = sqlx::query_scalar(
        "SELECT mentioners FROM linggan_opportunity_v2_page_work WHERE problem_ref=md5('v2-problem:6')::uuid",
    ).fetch_all(db.pool()).await.unwrap();
    assert_eq!(works, [None]);

    sqlx::raw_sql(
        "BEGIN;
         SET LOCAL session_replication_role = replica;
         DELETE FROM linggan_material_comment_first_admission WHERE comment_external_id = 'c-work-0-324';
         UPDATE linggan_material_comment SET observed_at='unknown', author_external_id='author-work-0'
         WHERE comment_external_id = 'c-work-0-324';
         COMMIT;",
    )
    .execute(db.pool())
    .await
    .unwrap();
    refresh_at(db, domain, Some("2026-11-10T00:05:30Z"))
        .await
        .unwrap();
    let known_self: Readouts = sqlx::query_as(readouts)
        .bind(8)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(known_self, (Some(2), Some(2), Some(1)));

    sqlx::raw_sql(
        "BEGIN;
         SET LOCAL session_replication_role = replica;
         UPDATE linggan_material_content_detail SET author_external_id=NULL
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000100';
         COMMIT;",
    )
    .execute(db.pool())
    .await
    .unwrap();
    refresh_at(db, domain, Some("2026-11-10T00:06:00Z"))
        .await
        .unwrap();
    let unqualified: Readouts = sqlx::query_as(readouts)
        .bind(7)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(unqualified, (None, None, None));
}
