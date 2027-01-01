#[allow(unused_imports)]
use crate::material_fixture as fixture;

use fixture::{coverage_layer, proof_database, submit_custom_package, submit_package};
use linggan_evidence::{
    producer_runtime_schema_is_ready, read_work_resource, work_resource_schema_is_ready,
};
use sqlx::Row;

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn runtime_and_material_readiness_require_both_current_projection_migrations() {
    let database = proof_database("comment_projection_readiness_gate").await;
    assert!(producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(work_resource_schema_is_ready(&database).await.unwrap());

    sqlx::query(
        "DELETE FROM linggan_local_schema_migration \
         WHERE migration_id = '0032_author_profile_avatar_media'",
    )
    .execute(database.pool())
    .await
    .unwrap();

    assert!(!producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(!work_resource_schema_is_ready(&database).await.unwrap());

    sqlx::query(
        "INSERT INTO linggan_local_schema_migration (migration_id, migration_sha256) \
         VALUES ('0032_author_profile_avatar_media', \
                 '0e1b3511c8f306c95d3ca6a829d83362dddeeec42e65114f77ae746b59325b32')",
    )
    .execute(database.pool())
    .await
    .unwrap();

    sqlx::query(
        "DELETE FROM linggan_local_schema_migration \
         WHERE migration_id = '0030_comment_image_media'",
    )
    .execute(database.pool())
    .await
    .unwrap();

    assert!(!producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(!work_resource_schema_is_ready(&database).await.unwrap());

    sqlx::query(
        "INSERT INTO linggan_local_schema_migration (migration_id, migration_sha256) \
         VALUES ('0030_comment_image_media', \
                 '6f3913dca8ca9bb0cb025dea76cfe2222a39407c4a17898b438d20b355fa2c81')",
    )
    .execute(database.pool())
    .await
    .unwrap();

    sqlx::query(
        "DELETE FROM linggan_local_schema_migration \
         WHERE migration_id = '0027_unified_media_resource'",
    )
    .execute(database.pool())
    .await
    .unwrap();

    assert!(!producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(!work_resource_schema_is_ready(&database).await.unwrap());

    sqlx::query(
        "INSERT INTO linggan_local_schema_migration (migration_id, migration_sha256) \
         VALUES ('0027_unified_media_resource', \
                 '70f09bf56fda491665fad0b5c3c534c74da3516fe65ad66416cae140ddee3100')",
    )
    .execute(database.pool())
    .await
    .unwrap();

    sqlx::query(
        "DELETE FROM linggan_local_schema_migration \
         WHERE migration_id = '0026_work_resource_read'",
    )
    .execute(database.pool())
    .await
    .unwrap();

    assert!(!producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(!work_resource_schema_is_ready(&database).await.unwrap());

    sqlx::query(
        "INSERT INTO linggan_local_schema_migration (migration_id, migration_sha256) \
         VALUES ('0026_work_resource_read', \
                 '08712c71e9b6f97d270739649a7c264da2f115315bef90fabaedded50cf774bd')",
    )
    .execute(database.pool())
    .await
    .unwrap();

    sqlx::query(
        "DELETE FROM linggan_local_schema_migration \
         WHERE migration_id = '0025_comment_current_projection'",
    )
    .execute(database.pool())
    .await
    .unwrap();

    assert!(!producer_runtime_schema_is_ready(&database).await.unwrap());
    assert!(!work_resource_schema_is_ready(&database).await.unwrap());
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn comments_replies_and_author_keep_stable_identity_relationships_and_versions() {
    let database = proof_database("material_social_lanes_red").await;
    submit_package(
        &database,
        "comments",
        serde_json::json!({"contentExternalId":"note-social-1"}),
        serde_json::json!({
            "kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"note-social-1"},
            "payload":{"commentId":"comment-root-1","noteId":"note-social-1","text":"评论可检索原声","authorId":"author-social-1"}
        }),
    ).await;
    submit_package(
        &database,
        "replies",
        serde_json::json!({"contentExternalId":"note-social-1"}),
        reply_record("reply-1", "comment-root-1", Some("comment-root-1"), None),
    )
    .await;
    submit_package(
        &database,
        "author_profile",
        serde_json::json!({"authorExternalId":"author-social-1"}),
        serde_json::json!({
            "kind":"author_profile","sourceObject":{"platform":"xhs","type":"author","externalId":"author-social-1"},
            "payload":{"userId":"author-social-1","nickname":"版本化作者","fans":17}
        }),
    ).await;
    submit_package(
        &database,
        "replies",
        serde_json::json!({"contentExternalId":"note-social-1"}),
        serde_json::json!({
            "kind":"reply","sourceObject":{"platform":"xhs","type":"content","externalId":"note-social-1"},
            "payload":{"commentId":"reply-without-parent","noteId":"note-social-1","text":"不能猜父级"}
        }),
    ).await;

    let relation = sqlx::query("SELECT comment_external_id,root_comment_external_id,parent_comment_external_id FROM linggan_material_comment ORDER BY is_reply")
        .fetch_all(database.pool()).await.unwrap();
    assert_eq!(relation.len(), 2);
    assert_eq!(
        relation[1].get::<String, _>("root_comment_external_id"),
        "comment-root-1"
    );
    assert_eq!(
        relation[1]
            .get::<Option<String>, _>("parent_comment_external_id")
            .as_deref(),
        Some("comment-root-1")
    );
    let author_count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_material_author_profile WHERE author_external_id='author-social-1'")
        .fetch_one(database.pool()).await.unwrap();
    assert_eq!(author_count, 1);
    submit_package(
        &database,
        "author_profile",
        serde_json::json!({"authorExternalId":"author-browser"}),
        serde_json::json!({
            "kind":"author_profile","sourceObject":{"platform":"xhs","type":"author","externalId":"author-browser"},
            "payload":{"userId":"author-browser","name":"浏览器作者","description":"作者简介","fans":0}
        }),
    ).await;
    let authors: Vec<(String, Option<String>, String, i64)> = sqlx::query_as(
        "SELECT display_name,biography,biography_state,follower_count
         FROM linggan_material_author_profile
         WHERE display_name_state='KNOWN' AND follower_count_state='KNOWN'
         ORDER BY author_external_id",
    )
    .fetch_all(database.pool())
    .await
    .unwrap();
    assert_eq!(authors, [
        ("浏览器作者".into(), Some("作者简介".into()), "KNOWN".into(), 0),
        ("版本化作者".into(), None, "UNKNOWN".into(), 17),
    ]);
    let disposition: (String,String) = sqlx::query_as("SELECT disposition,reason FROM linggan_runtime_record_disposition disposition JOIN linggan_runtime_capture_package package USING(package_ref) WHERE package.package_kind='replies' AND package.payload::text LIKE '%reply-without-parent%'")
        .fetch_one(database.pool()).await.unwrap();
    assert_eq!(
        disposition,
        (
            "quarantined".into(),
            "typed_reply_relationship_invalid".into()
        )
    );
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn relationship_conflicts_and_same_package_duplicates_are_quarantined_per_record() {
    let database = proof_database("material_discussion_attacks").await;
    let target = serde_json::json!({"contentExternalId":"note-discussion-attack"});
    submit_custom_package(
        &database,
        "xhs",
        &["comments"],
        target.clone(),
        "comments",
        "xhs",
        serde_json::json!({"target":target,"layers":[coverage_layer("comments",3)]}),
        vec![
            comment_record("duplicate-comment"),
            comment_record("duplicate-comment"),
            comment_record("healthy-comment"),
        ],
    )
    .await;
    let target = serde_json::json!({"contentExternalId":"note-discussion-attack"});
    submit_custom_package(
        &database,
        "xhs",
        &["replies"],
        target.clone(),
        "replies",
        "xhs",
        serde_json::json!({"target":target,"layers":[coverage_layer("replies",4)]}),
        vec![
            reply_record("healthy-reply", "root", Some("parent"), None),
            reply_record(
                "both-parent-fields",
                "root",
                Some("parent"),
                Some("reply-to"),
            ),
            reply_record("self-root", "self-root", Some("parent"), None),
            reply_record("self-parent", "root", Some("self-parent"), None),
        ],
    )
    .await;
    let identities: Vec<String> = sqlx::query_scalar(
        "SELECT comment_external_id FROM linggan_material_comment ORDER BY comment_external_id",
    )
    .fetch_all(database.pool())
    .await
    .unwrap();
    assert_eq!(identities, vec!["healthy-comment", "healthy-reply"]);
    let duplicates: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_runtime_record_disposition WHERE reason='typed_comment_identity_duplicate'")
        .fetch_one(database.pool()).await.unwrap();
    assert_eq!(duplicates, 2);
    let conflicts: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_runtime_record_disposition WHERE reason='typed_reply_relationship_invalid'")
        .fetch_one(database.pool()).await.unwrap();
    assert_eq!(conflicts, 3);
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn retrying_a_note_keeps_attempt_history_but_current_comments_are_idempotent_by_stable_id() {
    let database = proof_database("material_comment_current_projection").await;
    let target = serde_json::json!({"contentExternalId":"note-retry-current"});
    for (body, clock) in [
        ("first attempt", "2026-08-30T10:00:00Z"),
        ("second attempt", "2026-08-30T11:00:00Z"),
    ] {
        let set_clock = match clock {
            "2026-08-30T10:00:00Z" => {
                "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-08-30T10:00:00Z' $$"
            }
            "2026-08-30T11:00:00Z" => {
                "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-08-30T11:00:00Z' $$"
            }
            _ => unreachable!("the proof clock is a fixed fixture"),
        };
        sqlx::query(set_clock)
            .execute(database.pool())
            .await
            .unwrap();
        submit_custom_package(
            &database,
            "xhs",
            &["comments"],
            target.clone(),
            "comments",
            "xhs",
            serde_json::json!({"target":target,"layers":[coverage_layer("comments",1)]}),
            vec![serde_json::json!({
                "kind":"comment",
                "sourceObject":{"platform":"xhs","type":"content","externalId":"note-retry-current"},
                "payload":{"commentId":"stable-comment-1","noteId":"note-retry-current","text":body}
            })],
        )
        .await;
    }
    sqlx::query(
        "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-08-30T10:30:00Z' $$",
    )
    .execute(database.pool())
    .await
    .unwrap();
    let raw_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_comment WHERE comment_external_id='stable-comment-1'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    let current_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_comment_current WHERE comment_external_id='stable-comment-1'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(raw_count, 2, "both Attempt observations are retained");
    assert_eq!(
        current_count, 1,
        "current retrieval never double counts the stable comment"
    );
    let content_ref: uuid::Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='note-retry-current'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    let material = read_work_resource(&database, content_ref)
        .await
        .unwrap()
        .expect("the earlier accepted Attempt remains visible at the read as-of boundary");
    assert_eq!(
        material.inspector["commentsReceipt"]["total"],
        serde_json::json!(1),
        "a later Attempt accepted after as-of must not hide the earlier stable comment"
    );
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn comment_coverage_history_keeps_detail_window_and_independent_runs_separate() {
    let database = proof_database("material_comment_coverage_history").await;
    let content_external_id = "note-coverage-history";
    // Fix the test clock before admitting the work. Otherwise the base receipt
    // can be dated after both comment observations and invisible at their as-of.
    sqlx::query(
        "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-08-30T10:00:00Z' $$",
    )
    .execute(database.pool())
    .await
    .unwrap();
    submit_package(
        &database,
        "content_detail",
        serde_json::json!({"contentExternalId":content_external_id}),
        serde_json::json!({
            "kind":"content_detail",
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_external_id},
            "payload":{"title":"覆盖历史作品"}
        }),
    )
    .await;
    let detail_window_target = serde_json::json!({
        "basis":"known_set","contentExternalId":content_external_id,
        "commentCollection":{
            "version":1,"noteId":content_external_id,"scope":"detail_window","requestedLimit":30,
            "pageCommentCount":80,"expectedCount":30,"uniqueCollectedCount":30,"state":"complete",
            "analysisUsability":"usable","targetIdentity":"matched","stopReason":"target_reached"
        }
    });
    submit_custom_package(
        &database,
        "xhs",
        &["comments"],
        serde_json::json!({"contentExternalId":content_external_id}),
        "comments",
        "xhs",
        serde_json::json!({"target":detail_window_target,"layers":[coverage_layer("comments",30)]}),
        Vec::new(),
    )
    .await;
    sqlx::query(
        "CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE AS $$ SELECT timestamptz '2026-08-30T11:00:00Z' $$",
    )
    .execute(database.pool())
    .await
    .unwrap();
    let independent_target = serde_json::json!({
        "basis":"known_set","contentExternalId":content_external_id,
        "commentCollection":{
            "version":1,"noteId":content_external_id,"scope":"all_public_comments",
            "pageCommentCount":70,"expectedCount":70,"uniqueCollectedCount":70,"state":"complete",
            "analysisUsability":"usable","targetIdentity":"matched","stopReason":"comment_area_end"
        }
    });
    submit_custom_package(
        &database,
        "xhs",
        &["comments"],
        serde_json::json!({"contentExternalId":content_external_id}),
        "comments",
        "xhs",
        serde_json::json!({"target":independent_target,"layers":[coverage_layer("comments",70)]}),
        Vec::new(),
    )
    .await;

    let content_ref: uuid::Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE platform='xhs' AND content_external_id=$1",
    )
    .bind(content_external_id)
    .fetch_one(database.pool())
    .await
    .unwrap();
    let material = read_work_resource(&database, content_ref)
        .await
        .unwrap()
        .expect("the stable work keeps both accepted comment observations");
    let history = material
        .inspector
        .get("commentsCoverageHistory")
        .and_then(serde_json::Value::as_array)
        .expect("coverage history is an attempt-level array");
    assert_eq!(history.len(), 2);
    assert_eq!(history[0]["collectionScope"], "all_public_comments");
    assert_eq!(history[0]["pageCommentCount"], 70);
    assert_eq!(history[0]["uniqueCollectedCount"], 70);
    assert_eq!(history[1]["collectionScope"], "detail_window");
    assert_eq!(history[1]["requestedLimit"], 30);
    assert_eq!(history[1]["pageCommentCount"], 80);
    assert_eq!(history[1]["uniqueCollectedCount"], 30);
    assert_eq!(
        material.inspector["commentsCoverage"]["uniqueCollectedCount"], 70,
        "the current lane is the newest independent receipt, not a 30+70 aggregate"
    );
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn coverage_history_never_lets_many_comments_hide_a_reply_lane() {
    let database = proof_database("material_coverage_history_per_lane").await;
    let content_external_id = "note-coverage-history-per-lane";
    submit_package(
        &database,
        "content_detail",
        serde_json::json!({"contentExternalId":content_external_id}),
        serde_json::json!({
            "kind":"content_detail",
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_external_id},
            "payload":{"title":"每 lane 历史"}
        }),
    )
    .await;
    for _ in 0..201 {
        let target = serde_json::json!({"contentExternalId":content_external_id});
        submit_custom_package(
            &database,
            "xhs",
            &["comments"],
            target.clone(),
            "comments",
            "xhs",
            serde_json::json!({"target":target,"layers":[coverage_layer("comments",0)]}),
            Vec::new(),
        )
        .await;
    }
    let target = serde_json::json!({"contentExternalId":content_external_id});
    submit_custom_package(
        &database,
        "xhs",
        &["replies"],
        target.clone(),
        "replies",
        "xhs",
        serde_json::json!({"target":target,"layers":[coverage_layer("replies",0)]}),
        Vec::new(),
    )
    .await;
    let content_ref: uuid::Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE platform='xhs' AND content_external_id=$1",
    )
    .bind(content_external_id)
    .fetch_one(database.pool())
    .await
    .unwrap();
    let material = read_work_resource(&database, content_ref)
        .await
        .unwrap()
        .expect("the stable work has both social histories");
    assert_eq!(
        material
            .inspector
            .pointer("/commentsCoverageHistory")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(201),
    );
    assert_eq!(
        material
            .inspector
            .pointer("/repliesCoverageHistory")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(1),
        "a comment-heavy history must not be presented as no replies history"
    );
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn database_rejects_self_reply_and_invalid_parent_source_even_when_rust_is_bypassed() {
    let database = proof_database("material_reply_database_checks").await;
    let package_ref = submit_package(
        &database,
        "comments",
        serde_json::json!({"contentExternalId":"note-db-reply-check"}),
        serde_json::json!({
            "kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"note-db-reply-check"},
            "payload":{"commentId":"root-db-check","noteId":"note-db-reply-check","text":"root"}
        }),
    )
    .await;
    let content_ref: uuid::Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='note-db-reply-check'",
    )
    .fetch_one(database.pool())
    .await
    .unwrap();
    for (ordinal, comment_id, root_id, parent_id, source_field) in [
        (
            99,
            "self-root",
            "self-root",
            "root-db-check",
            "parentCommentId",
        ),
        (
            100,
            "self-parent",
            "root-db-check",
            "self-parent",
            "parentCommentId",
        ),
        (
            101,
            "bad-source",
            "root-db-check",
            "root-db-check",
            "inventedField",
        ),
    ] {
        sqlx::query(
            "INSERT INTO linggan_runtime_record_disposition \
             (package_ref,record_ordinal,disposition,reason) \
             VALUES($1,$2,'accepted_for_library_content','direct_sql_reply_check')",
        )
        .bind(package_ref)
        .bind(ordinal)
        .execute(database.pool())
        .await
        .unwrap();
        let result = sqlx::query(
            "INSERT INTO linggan_material_comment \
             (material_ref,content_public_ref,package_ref,record_ordinal,comment_external_id, \
              root_comment_external_id,parent_comment_external_id,parent_identity_source_field, \
              is_reply,body_state,observed_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,true,'UNKNOWN','2026-08-28T10:00:00Z')",
        )
        .bind(uuid::Uuid::new_v4())
        .bind(content_ref)
        .bind(package_ref)
        .bind(ordinal)
        .bind(comment_id)
        .bind(root_id)
        .bind(parent_id)
        .bind(source_field)
        .execute(database.pool())
        .await;
        assert!(
            result.is_err(),
            "database accepted invalid reply {comment_id}"
        );
    }
    sqlx::query(
        "INSERT INTO linggan_runtime_record_disposition \
         (package_ref,record_ordinal,disposition,reason) \
         VALUES($1,102,'accepted_for_library_content','direct_sql_comment_check')",
    )
    .bind(package_ref)
    .execute(database.pool())
    .await
    .unwrap();
    let non_reply = sqlx::query(
        "INSERT INTO linggan_material_comment \
         (material_ref,content_public_ref,package_ref,record_ordinal,comment_external_id, \
          root_comment_external_id,parent_comment_external_id,parent_identity_source_field, \
          is_reply,body_state,observed_at) \
         VALUES($1,$2,$3,102,'root-with-source','root-with-source',NULL,'parentCommentId', \
                false,'UNKNOWN','2026-08-28T10:00:00Z')",
    )
    .bind(uuid::Uuid::new_v4())
    .bind(content_ref)
    .bind(package_ref)
    .execute(database.pool())
    .await;
    assert!(
        non_reply.is_err(),
        "database accepted non-reply parent source"
    );
}

fn comment_record(comment_id: &str) -> serde_json::Value {
    serde_json::json!({
        "kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"note-discussion-attack"},
        "payload":{"commentId":comment_id,"noteId":"note-discussion-attack","text":"sensitive family material"}
    })
}

fn reply_record(
    comment_id: &str,
    root_id: &str,
    parent_id: Option<&str>,
    reply_to_id: Option<&str>,
) -> serde_json::Value {
    let mut payload = serde_json::json!({"commentId":comment_id,"noteId":if comment_id=="reply-1"{"note-social-1"}else{"note-discussion-attack"},"rootCommentId":root_id,"text":"sensitive reply material"});
    if let Some(parent_id) = parent_id {
        payload["parentCommentId"] = serde_json::json!(parent_id);
    }
    if let Some(reply_to_id) = reply_to_id {
        payload["replyToCommentId"] = serde_json::json!(reply_to_id);
    }
    let external_id = if comment_id == "reply-1" {
        "note-social-1"
    } else {
        "note-discussion-attack"
    };
    serde_json::json!({"kind":"reply","sourceObject":{"platform":"xhs","type":"content","externalId":external_id},"payload":payload})
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn thread_evidence_without_a_direct_reply_target_is_retained() {
    let db = proof_database("thread_evidence_no_direct_target").await;
    for platform in ["xhs", "douyin"] {
        let work = format!("comment-evidence-{platform}");
        let target = serde_json::json!({"contentExternalId":work});
        submit_custom_package(
            &db, platform, &["comments"], target.clone(), "comments", platform,
            serde_json::json!({"target":target,"layers":[coverage_layer("comments",1)]}),
            vec![serde_json::json!({"kind":"comment","sourceObject":{"platform":platform,"type":"content","externalId":work},
                 "payload":{"commentId":"root","noteId":work,"text":"楼主","publishedAt":1797480000000_i64}})],
        ).await;
        submit_custom_package(
            &db, platform, &["replies"], target.clone(), "replies", platform,
            serde_json::json!({"target":target,"layers":[coverage_layer("replies",2)]}),
            vec![
                serde_json::json!({"kind":"reply","sourceObject":{"platform":platform,"type":"content","externalId":work},
                    "payload":{"commentId":"first","noteId":work,"rootCommentId":"root","replyTargetSource":"unconfirmed",
                    "replyToUserName":"网页昵称","publishedAtText":"昨天 16:36","text":"第一条"}}),
                serde_json::json!({"kind":"reply","sourceObject":{"platform":platform,"type":"content","externalId":work},
                    "payload":{"commentId":"second","noteId":work,"rootCommentId":"root","replyTargetSource":"platform_comment_id",
                    "replyToCommentId":"first","publishedAtText":"9月前","text":"第二条"}}),
            ],
        ).await;
        let first = sqlx::query(
            "SELECT c.* FROM linggan_material_comment c JOIN linggan_material_content w ON w.public_ref=c.content_public_ref
             WHERE w.platform=$1 AND w.content_external_id=$2 AND c.comment_external_id='first'"
        ).bind(platform).bind(work).fetch_one(db.pool()).await.unwrap();
        assert_eq!(first.get::<String, _>("root_comment_external_id"), "root");
        assert_eq!(
            first.get::<Option<String>, _>("parent_comment_external_id"),
            None
        );
        assert_eq!(
            first.get::<String, _>("reply_target_display_name"),
            "网页昵称"
        );
        assert_eq!(
            first.get::<String, _>("published_at_source_text"),
            "昨天 16:36"
        );
        assert_eq!(first.get::<Option<i64>, _>("published_at_epoch_ms"), None);

        let page =
            linggan_evidence::read_dossier_comments(&db, first.get("content_public_ref"), None)
                .await
                .unwrap();
        let rows = page["items"].as_array().unwrap();
        let get = |body: &str| rows.iter().find(|row| row["body"] == body).unwrap();
        assert_eq!(get("第一条")["rootSourceRef"], get("楼主")["sourceRef"]);
        assert_eq!(get("第二条")["parentSourceRef"], get("第一条")["sourceRef"]);
        assert_eq!(get("第一条")["replyTargetConfirmed"], false);
        assert!(get("第一条")["parentSourceRef"].is_null());
        assert_eq!(get("第二条")["replyTargetConfirmed"], true);
        assert_eq!(get("第一条")["publishedAtText"], "昨天 16:36");
        assert_eq!(get("楼主")["publishedAtEpochMs"], 1797480000000_i64);
    }
}
