//! D-037/D-039 proof using only a disposable PostgreSQL schema and synthetic observations.
#[path = "../../../apps/api/src/local_web/full_schema_fixture.rs"]
mod full_schema_fixture;
#[path = "support/material_time_dataset.rs"]
pub mod material_time_dataset;

use linggan_storage_postgres::{Database, testing::isolated_proof_schema};
use sqlx::Row;

async fn database(schema: &str) -> Database {
    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").expect("disposable proof URL");
    let database = isolated_proof_schema(&url, schema, full_schema_fixture::FULL_MIGRATIONS)
        .await
        .expect("isolated schema");
    material_time_dataset::build(&database).await.unwrap();
    database
}

#[tokio::test]
#[ignore = "requires the disposable material_time PostgreSQL proof"]
async fn platform_time_uses_only_rows_and_packages_available_at_as_of() {
    let db = database("material_time_t12_platform_asof").await;
    sqlx::raw_sql(
        r#"
INSERT INTO linggan_material_comment_platform_time(
 content_public_ref, comment_external_id, published_at, precision, source_package_ref,
 protocol_version, source_kind, created_at
)
VALUES
 ('00000000-0000-4000-8000-000000000101', 'c-work-1-1', '2026-10-26T16:00:00Z',
  'day', md5('material_time-package:work-1:comments')::uuid, 0, 'display_full_date', '2026-11-04T00:00:00Z'),
 ('00000000-0000-4000-8000-000000000101', 'c-work-1-1', '2026-10-27T00:01:00Z',
  'millisecond', md5('material_time-package:work-1:late')::uuid, 1, 'epoch', '2026-11-10T02:00:00Z'),
 ('00000000-0000-4000-8000-000000000101', 'c-work-1-2', '2026-10-27T00:02:00Z',
  'millisecond', md5('material_time-package:work-1:late')::uuid, 1, 'epoch', '2026-11-04T00:00:00Z');
"#,
    )
    .execute(db.pool())
    .await
    .unwrap();
    for (as_of, expected) in [
        ("2026-11-03T00:00:00Z", None),
        ("2026-11-09T00:00:00Z", Some("day")),
        ("2026-11-10T01:30:00Z", Some("day")),
        ("2026-11-10T03:00:00Z", Some("millisecond")),
    ] {
        let chosen: Option<String> = sqlx::query_scalar(
            "SELECT precision FROM linggan_material_platform_time_at($1::timestamptz) \
             WHERE content_public_ref='00000000-0000-4000-8000-000000000101' \
             AND comment_external_id='c-work-1-1'",
        )
        .bind(as_of)
        .fetch_optional(db.pool())
        .await
        .unwrap();
        assert_eq!(chosen.as_deref(), expected, "as_of={as_of}");
    }
    let prematurely_projected: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_platform_time_at('2026-11-09T00:00:00Z') \
         WHERE comment_external_id='c-work-1-2'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        prematurely_projected, 0,
        "a future package remains unavailable"
    );
    let current: String = sqlx::query_scalar(
        "SELECT precision FROM linggan_material_comment_platform_time_current \
         WHERE comment_external_id='c-work-1-1'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(current, "millisecond");
}

const SHARED_AUTHOR_SQL: &str = r#"
INSERT INTO linggan_runtime_record_disposition(package_ref, record_ordinal, disposition, reason)
SELECT package_ref, 1, 'accepted_for_library_content', 'synthetic late projection'
FROM material_time_seed_package WHERE work_key='work-0' AND kind='detail';
INSERT INTO linggan_material_content_detail(
 material_ref, content_public_ref, package_ref, record_ordinal, observed_at,
 title, title_state, body_text, body_state, creator_display_name, creator_display_name_state,
 published_at_source_text, published_at_source_text_state, searchable_text, author_external_id,
 published_at, published_at_source_field, published_at_source_kind, published_at_precision,
 published_at_parser_version, created_at
)
SELECT md5('asof-future-detail')::uuid, '00000000-0000-4000-8000-000000000100', package_ref, 1,
       '2026-11-08T00:00:00Z', 'synthetic', 'KNOWN', NULL, 'UNKNOWN', NULL, 'UNKNOWN',
       NULL, 'UNKNOWN', 'synthetic', 'synthetic-future-work-author', '2026-10-20T00:00:00Z',
       'seedPublishTime', 'platform_epoch', 'second', 'seed-v1', '2026-11-10T02:00:00Z'
FROM material_time_seed_package WHERE work_key='work-0' AND kind='detail';
INSERT INTO linggan_runtime_record_disposition(package_ref, record_ordinal, disposition, reason)
SELECT package_ref, 2, 'accepted_for_library_content', 'synthetic missing newest anchor'
FROM material_time_seed_package WHERE work_key='work-0' AND kind='detail';
INSERT INTO linggan_material_content_detail(
 material_ref, content_public_ref, package_ref, record_ordinal, observed_at,
 title, title_state, body_text, body_state, creator_display_name, creator_display_name_state,
 published_at_source_text, published_at_source_text_state, searchable_text, author_external_id,
 published_at, published_at_source_field, published_at_source_kind, published_at_precision,
 published_at_parser_version, created_at
)
SELECT md5('asof-missing-latest-detail')::uuid, '00000000-0000-4000-8000-000000000100', package_ref, 2,
       '2026-11-09T00:00:00Z', 'synthetic', 'KNOWN', NULL, 'UNKNOWN', NULL, 'UNKNOWN',
       NULL, 'UNKNOWN', 'synthetic', NULL, NULL, NULL, 'unknown', 'unknown', NULL, '2026-11-10T04:00:00Z'
FROM material_time_seed_package WHERE work_key='work-0' AND kind='detail';
ALTER TABLE linggan_runtime_capture_package DISABLE TRIGGER USER;
UPDATE linggan_runtime_capture_package SET package_kind='profile_discovery'
WHERE package_ref=(SELECT package_ref FROM material_time_seed_package WHERE work_key='work-unknown' AND kind='comments');
ALTER TABLE linggan_runtime_capture_package ENABLE TRIGGER USER;
ALTER TABLE linggan_runtime_task DISABLE TRIGGER USER;
UPDATE linggan_runtime_task SET task_spec=jsonb_build_object('target',jsonb_build_object('authorExternalId','synthetic-profile-author'))
WHERE task_id=(SELECT task_id FROM material_time_seed_package WHERE work_key='work-unknown' AND kind='comments');
ALTER TABLE linggan_runtime_task ENABLE TRIGGER USER;
INSERT INTO linggan_runtime_record_disposition(package_ref, record_ordinal, disposition, reason)
SELECT package_ref, 2000, 'accepted_for_library_content', 'synthetic profile projection'
FROM material_time_seed_package WHERE work_key='work-unknown' AND kind='comments';
INSERT INTO linggan_material_discovery_finding(material_ref,content_public_ref,package_ref,record_ordinal,
 discovery_kind,result_position,observed_at,title,title_state,creator_display_name,creator_state,
 published_at_source_text,published_at_source_text_state,created_at)
SELECT md5('asof-future-profile')::uuid,'00000000-0000-4000-8000-000000000201',package_ref,2000,
 'profile_discovery',1,'2026-11-08T00:00:00Z',NULL,'UNKNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN',
 '2026-11-10T02:00:00Z'
FROM material_time_seed_package WHERE work_key='work-unknown' AND kind='comments';
"#;

#[tokio::test]
#[ignore = "requires the disposable material_time PostgreSQL proof"]
async fn shared_authors_do_not_read_future_observations() {
    let db = database("material_time_t12_author_asof").await;
    sqlx::raw_sql(SHARED_AUTHOR_SQL)
        .execute(db.pool())
        .await
        .unwrap();
    for (as_of, expected_author) in [
        ("2026-11-10T00:00:00Z", "author-work-0"),
        ("2026-11-10T03:00:00Z", "synthetic-future-work-author"),
    ] {
        let author: String = sqlx::query_scalar(
            "SELECT author_external_id FROM linggan_material_content_author_at( \
             '00000000-0000-4000-8000-000000000100', $1::timestamptz)",
        )
        .bind(as_of)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(author, expected_author);
    }
    let profile_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_content_author_at( \
         '00000000-0000-4000-8000-000000000201','2026-11-10T00:00:00Z')",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(profile_before, 0);
    let profile_after: String = sqlx::query_scalar(
        "SELECT author_external_id FROM linggan_material_content_author_at( \
         '00000000-0000-4000-8000-000000000201','2026-11-10T03:00:00Z')",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(profile_after, "synthetic-profile-author");
}

#[tokio::test]
#[ignore = "requires the disposable material_time PostgreSQL proof"]
async fn shared_author_skips_bad_time_and_preserves_valid_source_priority() {
    let db = database("material_time_author_bad_observation_time").await;
    sqlx::raw_sql(SHARED_AUTHOR_SQL)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::raw_sql(r#"
      ALTER TABLE linggan_material_content_detail DISABLE TRIGGER USER;
      UPDATE linggan_material_content_detail SET observed_at='not-a-time'
      WHERE material_ref=md5('asof-future-detail')::uuid;
      ALTER TABLE linggan_material_content_detail ENABLE TRIGGER USER;
      INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason)
      SELECT package_ref,1,'accepted_for_library_content','synthetic bad author detail'
      FROM material_time_seed_package WHERE work_key='work-unknown' AND kind='detail';
      INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,
        observed_at,title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
        published_at_source_text,published_at_source_text_state,searchable_text,author_external_id,
        published_at,published_at_source_field,published_at_source_kind,published_at_precision,
        published_at_parser_version,created_at)
      SELECT md5('asof-bad-higher-priority')::uuid,content_public_ref,package_ref,1,
        'not-a-time',title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,
        published_at_source_text,published_at_source_text_state,searchable_text,'synthetic-bad-author',
        published_at,published_at_source_field,published_at_source_kind,published_at_precision,
        published_at_parser_version,'2026-11-10T02:00:00Z'
      FROM linggan_material_content_detail
      WHERE content_public_ref='00000000-0000-4000-8000-000000000201' AND record_ordinal=0;
    "#).execute(db.pool()).await.unwrap();
    let author: String = sqlx::query_scalar(
        "SELECT author_external_id FROM linggan_material_content_author_at( \
        '00000000-0000-4000-8000-000000000100','2026-11-10T03:00:00Z')",
    )
    .fetch_one(db.pool())
    .await
    .expect("a bad later observation must not break shared author selection");
    assert_eq!(author, "author-work-0");
    let fallback: String = sqlx::query_scalar(
        "SELECT author_external_id FROM linggan_material_content_author_at( \
        '00000000-0000-4000-8000-000000000201','2026-11-10T03:00:00Z')",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        fallback, "synthetic-profile-author",
        "a bad detail must not hide a valid discovery author"
    );
    sqlx::raw_sql(
        "ALTER TABLE linggan_material_discovery_finding DISABLE TRIGGER USER; \
        UPDATE linggan_material_discovery_finding SET observed_at='not-a-time' \
        WHERE content_public_ref='00000000-0000-4000-8000-000000000201'; \
        ALTER TABLE linggan_material_discovery_finding ENABLE TRIGGER USER",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let no_author: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_content_author_at( \
        '00000000-0000-4000-8000-000000000201','2026-11-10T03:00:00Z')",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        no_author, 0,
        "no parseable observation means unknown author"
    );
}

struct PlatformTimeProjection {
    inserted: i64,
    conflicts: i64,
}

async fn project_comment_platform_times(
    database: &Database,
) -> Result<PlatformTimeProjection, sqlx::Error> {
    let row = sqlx::query(
        "SELECT inserted, conflicts FROM linggan_material_project_comment_platform_times()",
    )
    .fetch_one(database.pool())
    .await?;
    Ok(PlatformTimeProjection {
        inserted: row.get("inserted"),
        conflicts: row.get("conflicts"),
    })
}

#[tokio::test]
#[ignore = "requires ./scripts/test-insights-postgres.sh and an isolated PostgreSQL proof database"]
async fn projector_keeps_the_first_value_and_counts_conflicting_packages() {
    let database = database("material_time_c3_conflicts").await;
    material_time_dataset::build_platform_times(&database)
        .await
        .unwrap();
    let first = project_comment_platform_times(&database).await.unwrap();
    assert_eq!(first.conflicts, 0);

    sqlx::raw_sql(
        r#"
INSERT INTO linggan_runtime_task(task_id, task_spec_hash, task_spec, source, platform, page_type, created_at)
VALUES ('00000000-0000-4000-8000-00000000c301',
        md5('c3-conflict-task') || md5('c3-conflict-task-spec'),
        '{}'::jsonb, 'manual', 'xhs', 'seed', '2026-10-28T00:00:00Z');
INSERT INTO linggan_runtime_attempt(attempt_id, task_id, producer_instance_id, started_at)
VALUES ('00000000-0000-4000-8000-00000000c302', '00000000-0000-4000-8000-00000000c301',
        '00000000-0000-4000-8000-00000000c304', '2026-10-28T00:00:00Z');
INSERT INTO linggan_runtime_capture_package(
 package_ref, attempt_id, task_id, producer_instance_id, package_kind, platform, package_hash,
 observed_at, captured_at, coverage, payload, accepted_at
)
VALUES (
 '00000000-0000-4000-8000-00000000c303', '00000000-0000-4000-8000-00000000c302',
 '00000000-0000-4000-8000-00000000c301', '00000000-0000-4000-8000-00000000c304',
 'comments', 'xhs', md5('c3-conflict-package') || md5('c3-conflict-package'),
 '2026-10-28T00:00:00Z', '2026-10-28T00:00:00Z', '{}'::jsonb,
 jsonb_build_object(
  'collectionProtocol', jsonb_build_object('version', 1, 'sortMode', 'platform_default'),
  'records', jsonb_build_array(jsonb_build_object('payload', jsonb_build_object(
   'publishedAt', (extract(epoch FROM timestamptz '2026-10-27T00:02:00Z') * 1000)::bigint,
   'publishedAtText', '10-27')))
 ),
 '2026-10-28T00:00:00Z');
INSERT INTO linggan_runtime_record_disposition(package_ref, record_ordinal, disposition, reason, created_at)
VALUES ('00000000-0000-4000-8000-00000000c303', 0, 'accepted_for_library_content', 'seed', '2026-10-28T00:00:00Z');
INSERT INTO linggan_material_comment(
 material_ref, content_public_ref, package_ref, record_ordinal, comment_external_id,
 root_comment_external_id, parent_comment_external_id, parent_identity_source_field,
 is_reply, body_text, body_state, author_external_id, observed_at, created_at
)
VALUES ('00000000-0000-4000-8000-00000000c305', '00000000-0000-4000-8000-000000000101',
        '00000000-0000-4000-8000-00000000c303', 0, 'c-work-1-1', 'c-work-1-1',
        NULL, NULL, false, NULL, 'UNKNOWN', 'commenter-work-1-1',
        '2026-10-28T00:00:00Z', '2026-10-28T00:00:00Z');
"#,
    )
    .execute(database.pool())
    .await
    .unwrap();

    let second = project_comment_platform_times(&database).await.unwrap();
    assert_eq!(second.inserted, 0);
    assert_eq!(second.conflicts, 1);
    let stored: String = sqlx::query_scalar(
        "SELECT to_char(published_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM linggan_material_comment_platform_time
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000101'
           AND comment_external_id = 'c-work-1-1'
           AND precision = 'millisecond'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(stored, "2026-10-27T00:01:00Z");
}

#[tokio::test]
#[ignore = "requires ./scripts/test-insights-postgres.sh and an isolated PostgreSQL proof database"]
async fn projector_skips_published_at_outside_the_millisecond_range() {
    let database = database("material_time_c3_range").await;
    material_time_dataset::build_platform_times(&database)
        .await
        .unwrap();
    sqlx::raw_sql(
        r#"
ALTER TABLE linggan_runtime_capture_package DISABLE TRIGGER USER;
UPDATE linggan_runtime_capture_package package
SET payload = jsonb_set(
 package.payload, '{records,1,payload,publishedAt}', '253402300800000'::jsonb
)
FROM material_time_seed_package seed
WHERE seed.package_ref = package.package_ref
  AND seed.work_key = 'work-2'
  AND seed.kind = 'comments';
ALTER TABLE linggan_runtime_capture_package ENABLE TRIGGER USER;
"#,
    )
    .execute(database.pool())
    .await
    .unwrap();

    let projected = project_comment_platform_times(&database).await.unwrap();
    assert!(projected.inserted > 0);
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_comment_platform_time
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000102'
           AND comment_external_id = ANY(ARRAY['c-work-2-1', 'c-work-2-2'])
           AND precision = 'millisecond'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    let skipped: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_comment_platform_time
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000102'
           AND comment_external_id = 'c-work-2-1'
           AND precision = 'millisecond'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(rows, 1);
}

#[tokio::test]
#[ignore = "requires ./scripts/test-insights-postgres.sh and an isolated PostgreSQL proof database"]
async fn display_labels_project_as_day_precision_from_the_collection_moment() {
    let database = database("material_time_c3_day").await;
    material_time_dataset::build_legacy_day_times(&database)
        .await
        .unwrap();

    let first = project_comment_platform_times(&database).await.unwrap();
    assert_eq!(first.inserted, 10);
    assert_eq!(first.conflicts, 0);

    let rows = sqlx::query(
        "SELECT comment_external_id,
                to_char(published_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD') AS local_date,
                to_char(published_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS utc,
                precision, source_kind, protocol_version
         FROM linggan_material_comment_platform_time
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000101'
         ORDER BY substring(comment_external_id from '[0-9]+$')::integer",
    )
    .fetch_all(database.pool())
    .await
    .unwrap();
    let observed: Vec<(String, String, String, String, String, i32)> = rows
        .into_iter()
        .map(|row| {
            (
                row.get("comment_external_id"),
                row.get("local_date"),
                row.get("utc"),
                row.get("precision"),
                row.get("source_kind"),
                row.get("protocol_version"),
            )
        })
        .collect();
    assert_eq!(observed.len(), 10);
    assert_eq!(
        observed[0],
        (
            "c-work-1-1".to_owned(),
            "2026-10-27".to_owned(),
            "2026-10-26T16:00:00Z".to_owned(),
            "day".to_owned(),
            "display_full_date".to_owned(),
            0,
        )
    );
    let dates: Vec<&str> = observed.iter().map(|row| row.1.as_str()).collect();
    assert_eq!(
        dates,
        vec![
            "2026-10-27",
            "2026-10-27",
            "2026-10-24",
            "2026-10-26",
            "2026-10-27",
            "2026-10-27",
            "2025-12-31",
            "2026-01-01",
            "2026-10-27",
            "2026-10-24",
        ]
    );
    assert_eq!(observed[1].4, "display_month_day");
    assert_eq!(observed[2].4, "display_relative");
    assert_eq!(observed[3].4, "display_relative");
    assert_eq!(observed[9].4, "display_relative");
    assert!(observed.iter().all(|row| row.3 == "day"));

    assert_exact_time_supersedes_display(&database).await;
}

async fn assert_exact_time_supersedes_display(database: &Database) {
    // A later exact epoch is added alongside the historical day row, and readers prefer it.
    material_time_dataset::build_platform_times(database)
        .await
        .unwrap();
    let second = project_comment_platform_times(database).await.unwrap();
    assert!(second.inserted > 0);
    let day_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_comment_platform_time
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000101'
           AND comment_external_id = 'c-work-1-1'
           AND precision = 'day'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(day_rows, 1);
    let current = sqlx::query(
        "SELECT precision,
                to_char(published_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS utc
         FROM linggan_material_comment_platform_time_current
         WHERE content_public_ref = '00000000-0000-4000-8000-000000000101'
           AND comment_external_id = 'c-work-1-1'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(current.get::<String, _>("precision"), "millisecond");
    assert_eq!(current.get::<String, _>("utc"), "2026-10-27T00:01:00Z");
}

#[tokio::test]
#[ignore = "requires the disposable material_time PostgreSQL proof"]
async fn late_ownership_removes_research_even_at_a_frozen_cutoff_without_erasing_sources() {
    use linggan_evidence::{creator_discovery, read_work_resource, research_dossier};
    use uuid::uuid;
    let db = database("material_time_late_ownership").await;
    let domain = uuid!("00000000-0000-4000-8000-000000000001");
    let owned = uuid!("00000000-0000-4000-8000-000000000101");
    let kept = uuid!("00000000-0000-4000-8000-000000000100");
    let works = [owned, kept];
    let cutoff = "2026-11-19T00:00:00Z";
    for before in [true, false] {
        if !before {
            sqlx::query("INSERT INTO insights_ownership_history(platform,native_id,publication_ref) VALUES('xhs','work-1',gen_random_uuid())")
                .execute(db.pool()).await.unwrap();
        }
        let material =
            creator_discovery::load_topic_materials_for_works_at(&db, domain, &works, cutoff)
                .await
                .unwrap();
        assert_eq!(material.works.iter().any(|w| w.work_ref == owned), before);
        assert!(material.works.iter().any(|w| w.work_ref == kept));
        let mut tx = db.pool().begin().await.unwrap();
        let dossier = research_dossier::read_in(&mut tx, &works, cutoff)
            .await
            .unwrap();
        assert_eq!(dossier.contains_key(&owned), before);
        assert!(dossier.contains_key(&kept));
        assert_eq!(
            research_dossier::creation_work_in_domain(&mut tx, owned, domain)
                .await
                .unwrap(),
            before
        );
        tx.rollback().await.unwrap();
        assert!(read_work_resource(&db, owned).await.unwrap().is_some());
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL, no collection dispatch"]
async fn topic_research_cannot_deepen_a_late_owned_work() {
    use linggan_intelligence::{
        topic_map_research::ResearchError,
        topic_map_research_collection::{CollectionCommand, apply_collection_command},
    };
    use uuid::{Uuid, uuid};
    let db = database("topic_research_owned_scope").await;
    let domain = uuid!("00000000-0000-4000-8000-000000000001");
    let owned = uuid!("00000000-0000-4000-8000-000000000101");
    let kept = uuid!("00000000-0000-4000-8000-000000000100");
    sqlx::query(
        "INSERT INTO insights_ownership_history(platform,native_id,publication_ref)
                 VALUES ('xhs','work-1',gen_random_uuid())",
    )
    .execute(db.pool())
    .await
    .unwrap();
    let target = Uuid::new_v4();
    let deepen = |work| CollectionCommand::DeepenComments {
        request_ref: Uuid::new_v4(),
        domain_ref: domain,
        topic_ref: None,
        target_ref: target,
        work_ref: work,
        purpose: "合成评论研究".into(),
        new_round: false,
    };
    let mixed = CollectionCommand::StartCollection {
        request_ref: Uuid::new_v4(),
        domain_ref: domain,
        topic_ref: None,
        target_ref: target,
        work_refs: vec![kept, owned],
        purpose: "合成混合研究".into(),
        new_round: false,
    };
    for command in [deepen(owned), mixed] {
        assert!(matches!(
            apply_collection_command(&db, &command).await,
            Err(ResearchError::Invalid("collection_source_unavailable"))
        ));
    }
    assert!(matches!(
        apply_collection_command(&db, &deepen(kept)).await,
        Err(ResearchError::Invalid("collection_not_enabled"))
    ));
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_topic_map_collection_round")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(count, 0);
}
