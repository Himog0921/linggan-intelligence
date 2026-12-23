//! Negative coverage for F24. These packets use the synthetic producer protocol.
use super::*;

const SCHEMA: &str = "insights_comment_delivery";

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and LINGGAN_COLLECTION_UPGRADE_PHASE=governance"]
async fn invalid_deliveries_never_prove_exhaustion() {
    // Use a separate process to test the real selected-run environment switch
    // without mutating process-global state or racing other tests.
    if std::env::var("LINGGAN_SELECTED_COLLECTION_RUN").as_deref() == Ok("fixture-invalid-scope") {
        let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").unwrap();
        let db = Database::connect_within_schema(&url, SCHEMA).await.unwrap();
        tick(&db, None).await.unwrap();
        return;
    }
    let db = fixture::proof_database(SCHEMA).await;
    let (domain, install, key) = initial_sample(&db).await;
    let before: Uuid = sqlx::query_scalar("SELECT signal_ref FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let selected = std::process::Command::new(std::env::current_exe().unwrap())
        .env("LINGGAN_SELECTED_COLLECTION_RUN", "fixture-invalid-scope")
        .args([
            "--ignored",
            "--exact",
            "reliability::invalid_deliveries_never_prove_exhaustion",
        ])
        .status()
        .unwrap();
    assert!(selected.success());
    let blocked: (Uuid, String, Option<Uuid>) = sqlx::query_as(
        "SELECT signal_ref,blocked_reason,collection_run_ref FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        blocked,
        (before, "selected_collection_run".to_owned(), None)
    );
    authorize_and_resume(&db, domain, install).await;
    for (error, retry) in [("quarantine", 1), ("wrong_empty_target", 2)] {
        bad_segment(&db, install, &key, error).await;
        let result: (String, String, i32, i64, i64, i32) = sqlx::query_as(
            "SELECT p.status,p.blocked_reason,p.retry_count,
                a.submitted_count,a.accepted_count,cardinality(a.receipt_refs)
                FROM insights_comment_plan p JOIN insights_comment_plan_attempt a USING(plan_ref)
                WHERE a.collection_run_ref=p.collection_run_ref",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert_eq!(
            result,
            (
                "retry_wait".into(),
                "discussion_partial_or_not_delivered".into(),
                retry,
                i64::from(error == "quarantine"),
                0,
                3
            )
        );
        if retry == 2 {
            sqlx::query("UPDATE collection_comment_schedule SET max_new_per_run=1")
                .execute(db.pool())
                .await
                .unwrap();
        }
        due(&db).await;
    }
    bad_segment(&db, install, &key, "identity_unreliable").await;
    let spent: (String, i64, Option<String>) = sqlx::query_as(
        "SELECT status,first_collected_count,next_attempt_at::text FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(spent, ("partial".into(), 1, None));
    tick(&db, None).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM insights_comment_plan_attempt")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(count, 3);
}

async fn bad_segment(db: &Database, install: Uuid, key: &str, error: &str) {
    let detail = next(db, install, key).await;
    let source = json!({"platform":"xhs","type":"content","externalId":NOTE});
    let target = json!({"basis":"known_set","contentExternalId":NOTE});
    deliver(db,install,&detail,"content_detail",vec![json!({
        "kind":"content_detail","sourceObject":source,
        "payload":{"noteId":NOTE,"title":"隔离测试","bodyText":"合成详情","likes":600,"collects":120,"comments":300}
    })],target.clone()).await;
    let comments = next(db, install, key).await;
    let unreliable = error == "identity_unreliable";
    let roots = if unreliable {
        vec![json!({"kind":"comment","sourceObject":source,
           "payload":{"noteId":NOTE,"commentId":"observed-id","text":"保留已接纳正文"}})]
    } else {
        vec![]
    };
    let receipt = json!({"version":1,"noteId":NOTE,"scope":"all_public_comments",
      "pageCommentCount":300,"expectedCount":300,"uniqueCollectedCount":roots.len(),
      "state":if unreliable{"partial"}else{"complete"},"analysisUsability":if unreliable{"usable"}else{"empty"},
      "targetIdentity":"matched","stopReason":if unreliable{"comment_cap_reached"}else{"comment_area_end"},
      "traversal":{"mainExhausted":true,"repliesExhausted":true,"identityReliable":!unreliable}});
    deliver(
        db,
        install,
        &comments,
        "comments",
        roots,
        json!({"basis":"known_set","contentExternalId":NOTE,
        "commentCollection":receipt}),
    )
    .await;
    let replies = next(db, install, key).await;
    let rows = if error == "quarantine" {
        vec![json!({"kind":"reply","sourceObject":source,
        "payload":{"noteId":NOTE,"commentId":"missing-parent","text":"无父级关系"}})]
    } else {
        vec![]
    };
    let returned = if error == "wrong_empty_target" {
        json!({"basis":"known_set","contentExternalId":"other"})
    } else {
        target
    };
    deliver(db, install, &replies, "replies", rows, returned).await;
    advance_runs(db).await.unwrap();
    advance(db, None).await.unwrap();
    tick(db, None).await.unwrap();
}

pub(super) async fn assert_repeated_edits(db: &Database) {
    let totals: (i64, i64) = sqlx::query_as(
        "SELECT duplicate_count,revised_count FROM insights_comment_plan_attempt
        WHERE stop_reason='no_progress_after_bounded_retries'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        totals,
        (90, 0),
        "a second observation of the same revision is a duplicate"
    );
}

// The first accepted segment survives a page timeout before the next one.
pub(super) async fn timeout_before_second_segment(db: &Database, install: Uuid, key: &str) {
    let held = next(db, install, key).await;
    assert_eq!(held["capabilitiesRequested"][0], "content_detail");
    let task = Uuid::parse_str(held["taskId"].as_str().unwrap()).unwrap();
    linggan_evidence::requeue_failed_dispatch(
        db,
        &install.to_string(),
        key,
        task,
        Uuid::new_v4(),
        linggan_evidence::DispatchFailureCode::PageTimeout,
    )
    .await
    .unwrap();
    tick(db, None).await.unwrap();
    let failed: (i64, i64, i64) = sqlx::query_as(
        "SELECT first_collected_count,
        (SELECT count(*) FROM insights_comment_plan_attempt),
        (SELECT count(*) FROM collection_work_order_lease_task_dispatch_failure
          WHERE failure_code='page_timeout' AND failure_disposition='requeued')
        FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(failed, (30, 1, 1));
    // Elapse only the fixture's backoff. The next normal dispatch must carry 60 IDs.
    let changed = sqlx::query(
        "UPDATE collection_work_order SET retry_not_before_at=scope_001_now()
        WHERE queue_state='queued' AND retry_not_before_at>scope_001_now()",
    )
    .execute(db.pool())
    .await
    .unwrap()
    .rows_affected();
    assert_eq!(changed, 1);
}

pub(super) async fn transfer_after_scope_loss(db: &Database, d: Uuid, second: Uuid) {
    let auth = linggan_evidence::grant_authorization(
        db,
        &linggan_evidence::AuthorizationGrant {
            platform: "xhs",
            target_kind: "keyword",
            lane: "deep_archive",
            purpose: &format!("insights_comments:{second}"),
            max_targets: Some(1),
            max_works_per_target: Some(1),
            valid_for_days: 1,
        },
    )
    .await
    .unwrap();
    sqlx::query("INSERT INTO collection_comment_schedule(domain_ref,authorization_ref,station_ref,daily_run_limit,only_content_ref,enabled)
        SELECT $1,$2,station_ref,1,only_content_ref,true FROM collection_comment_schedule WHERE domain_ref=$3")
        .bind(second).bind(auth).bind(d).execute(db.pool()).await.unwrap();
    sqlx::query("UPDATE observation_domain SET status=CASE WHEN domain_ref=$1 THEN 'paused' ELSE 'active' END
        WHERE domain_ref IN ($1,$2)").bind(d).bind(second).execute(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
    tick(db, None).await.unwrap();
    let stopped: (String, String, String, i32) = sqlx::query_as(
        "SELECT p.status,p.blocked_reason,r.control_intent,p.retry_count
        FROM insights_comment_plan p JOIN collection_run r ON r.run_ref=p.collection_run_ref",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        stopped,
        (
            "blocked".into(),
            "execution_scope_lost".into(),
            "stopped".into(),
            0
        )
    );
    due(db).await;
    tick(db, None).await.unwrap();
    let signals: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT signal_ref) FROM insights_comment_plan_attempt
         WHERE ended_at IS NULL OR stop_reason='execution_scope_lost'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(signals, 1);
    let transferred: (Uuid, bool, i64, i64) = sqlx::query_as(
        "SELECT execution_domain_ref,collection_comment_run_allowed(collection_run_ref,NULL),
        (SELECT count(*) FROM insights_comment_plan_attempt WHERE ended_at IS NULL),
        (SELECT count(*) FROM collection_work_order WHERE queue_state='queued')
        FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(transferred, (second, true, 1, 1));
}

pub(super) async fn assert_next_work_blocked(db: &Database) {
    let station: Uuid = sqlx::query_scalar("SELECT station_ref FROM execution_station")
        .fetch_one(db.pool())
        .await
        .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    assert_eq!(
        linggan_evidence::incremental_comments::capacity_block(&mut tx, station)
            .await
            .unwrap(),
        Some("station_daily_budget_reached")
    );
    tx.rollback().await.unwrap();
    sqlx::query("UPDATE execution_station SET daily_work_quota=10000")
        .execute(db.pool())
        .await
        .unwrap();
}

pub(super) async fn last_charged_work(db: &Database) {
    // Reproduce a live final-slot lease. Its detail has been accepted. No new
    // work may start, but this same lease must still deliver both comment lanes.
    let station: Uuid =
        sqlx::query_scalar("UPDATE execution_station SET daily_work_quota=1 RETURNING station_ref")
            .fetch_one(db.pool())
            .await
            .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let blocked = linggan_evidence::incremental_comments::capacity_block(&mut tx, station)
        .await
        .unwrap();
    // The active lease already occupies this station.
    assert_eq!(blocked, Some("station_busy"));
    tx.rollback().await.unwrap();
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and LINGGAN_COLLECTION_UPGRADE_PHASE=governance"]
async fn revisit_merges_an_independent_signal_only_once() {
    let db = fixture::proof_database("insights_comments_growth").await;
    let (domain, install, key) = initial_sample(&db).await;
    authorize_and_resume(&db, domain, install).await;
    // Exhausted after one genuine empty traversal. The next window still needs 70.
    segment(&db, install, &key, 30, 30, true).await;
    advance_runs(&db).await.unwrap();
    advance(&db, None).await.unwrap();
    tick(&db, None).await.unwrap();
    assert_eq!(status(&db).await, "exhausted");
    due(&db).await;
    let (before, gap): (Uuid, i32) =
        sqlx::query_as("SELECT signal_ref,target_new_count FROM insights_comment_plan")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(gap, 70);
    let late = external_total(&db, 400, "2026-10-12T09:00:00Z").await;
    assert_eq!(late, (before, 300));
    let (growth, total) = external_total(&db, 302, "2026-10-14T09:00:00Z").await;
    assert_ne!(growth, before);
    assert_eq!(total, 302);
    let repeated = external_total(&db, 302, "2026-10-14T10:00:00Z").await;
    assert_eq!(repeated, (growth, 302));
    segment(&db, install, &key, 30, 30, true).await;
    advance_runs(&db).await.unwrap();
    advance(&db, None).await.unwrap();
    tick(&db, None).await.unwrap();
    tick(&db, None).await.unwrap();
    let after: (Uuid, String, bool, i64) = sqlx::query_as(
        "SELECT signal_ref,status,next_attempt_at>=last_checked_at+interval '359 minutes',
        (SELECT count(*) FROM insights_comment_plan_attempt)
        FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(after, (growth, "scheduled".into(), true, 2));
}

async fn external_total(db: &Database, total: i64, observed: &str) -> (Uuid, i64) {
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":NOTE}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
               "payload":{"noteId":NOTE,"bodyText":"独立互动观察","likes":600,"collects":120,"comments":total}}),observed).await;
    advance(db, None).await.unwrap();
    sqlx::query_as("SELECT signal_ref,observed_total FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap()
}
