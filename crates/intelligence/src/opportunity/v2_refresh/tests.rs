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
    withdraw_sources(&db).await;
    assert_rollback(&db, domain, &before).await;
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
}

async fn withdraw_sources(db: &Database) {
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref, comment_external_id, restricted_at, reason)
         SELECT content_public_ref, comment_external_id, '2026-11-10T00:02:00Z', 'synthetic'
         FROM linggan_material_comment
         WHERE comment_external_id IN ('c-work-0-201', 'c-work-0-202', 'c-work-1-201')",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let voice_rows = voices(db).await;
    assert_eq!(voice_rows.len(), 3);
    assert!(
        voice_rows.iter().all(|v| v.2 && v.3.is_none()),
        "reads become tombstones before refresh"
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
    assert_eq!(voice_rows.len(), 3);
    assert!(voice_rows.iter().all(|v| v.2 && v.3.is_none()));
    let batches: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT (snapshot_ref, computed_at)) FROM linggan_opportunity_v2_snapshot",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(batches, 1, "all replacement rows use one generation");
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
    assert_eq!(actual, (10, 10, 1));
    let legacy_left: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM linggan_opportunity_v2_snapshot
                        WHERE problem_ref=md5('v2-problem:3')::uuid)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(!legacy_left);
}
