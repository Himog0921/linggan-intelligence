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

type VoiceState = (String, Option<String>, bool, Option<Uuid>);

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
    assert_pagination_generation_changes(&db, domain).await;
    let before_withdrawal = snapshot_bytes(&db).await;
    withdraw_definition_source(&db).await;
    assert_rollback(&db, domain, &before_withdrawal).await;
    assert_tombstone_snapshot(&db, domain).await;
    assert_merge_refreshes_canonical_problem(&db, domain).await;
}

async fn seed(db: &Database, domain: Uuid) {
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

async fn snapshot_bytes(db: &Database) -> String {
    sqlx::query_scalar(
        "SELECT coalesce(jsonb_agg(to_jsonb(s) ORDER BY problem_ref), '[]'::jsonb)::text
         FROM linggan_opportunity_v2_snapshot s",
    )
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn voices(db: &Database) -> Vec<VoiceState> {
    sqlx::query_as(
        "SELECT comment_external_id, time_basis, tombstone, readable_ref
         FROM linggan_opportunity_v2_snapshot_voice
         WHERE problem_ref=md5('v2-problem:1')::uuid ORDER BY ordinal",
    )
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
    let voice_rows = voices(db).await;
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
         WHERE comment_external_id = 'c-work-0-201'",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let voice_rows = voices(db).await;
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
    assert_eq!(
        refresh_at(db, domain, Some("2026-11-10T00:03:00Z"))
            .await
            .unwrap(),
        SnapshotRefresh {
            changed: true,
            cards: 37
        }
    );
    let withdrawn: (Option<i64>, Option<i64>, Option<i64>, Option<i32>) = sqlx::query_as(
        "SELECT total, recent_new, works, rank_position FROM linggan_opportunity_v2_snapshot
         WHERE problem_ref=md5('v2-problem:1')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        withdrawn,
        (None, None, None, None),
        "withdrawn sources never contribute to counts or ranking"
    );
    let voice_rows = voices(db).await;
    assert_eq!(voice_rows.len(), 1);
    assert!(voice_rows.iter().all(|v| v.2 && v.3.is_none()));
    let state: String = sqlx::query_scalar(
        "SELECT state FROM linggan_comment_problem_current WHERE problem_ref=md5('v2-problem:1')::uuid",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        state, "formal",
        "withdrawing the definition source still removes the card's ranking"
    );
    let batches: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT (snapshot_ref, computed_at)) FROM linggan_opportunity_v2_snapshot",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(batches, 1, "all replacement rows use one generation");
    let before = snapshot_bytes(db).await;
    assert!(
        !refresh_at(db, domain, Some("2026-11-10T00:03:30Z"))
            .await
            .unwrap()
            .changed
    );
    assert_eq!(before, snapshot_bytes(db).await);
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
            cards: 36
        }
    );
    let actual: (i64, i64, i32) = sqlx::query_as(
        "SELECT total, recent_new, rank_position FROM linggan_opportunity_v2_snapshot
         WHERE problem_ref=md5('v2-problem:2')::uuid",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(actual, (10, 9, 1));
    let legacy_left: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM linggan_opportunity_v2_snapshot
                        WHERE problem_ref=md5('v2-problem:3')::uuid)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(!legacy_left);
}
