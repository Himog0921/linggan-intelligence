//! F24. Only synthetic packages on the normal dispatch → lease → admission chain.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;
#[path = "../../evidence/tests/support/collection_station.rs"]
mod station;
use linggan_evidence::collection_run::{
    CommentMode, CreateRun, RunCommand, RunSource, command_run, create_run,
};
use linggan_evidence::collection_run_progress::advance_runs;
use linggan_intelligence::insights::{advance, plans::tick};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use station::{deliver, next, station};
use uuid::Uuid;

const NOTE: &str = "insights-fixture";

async fn segment(
    db: &Database,
    install: Uuid,
    key: &str,
    start: usize,
    end: usize,
    complete: bool,
) {
    let detail = next(db, install, key).await;
    assert_eq!(detail["capabilitiesRequested"][0], "content_detail");
    let source = json!({"platform":"xhs","type":"content","externalId":NOTE});
    let target = json!({"basis":"known_set","contentExternalId":NOTE});
    deliver(db,install,&detail,"content_detail",vec![json!({
        "kind":"content_detail","sourceObject":source,
        "payload":{"noteId":NOTE,"title":"隔离测试","bodyText":"合成详情","authorId":"fixture-author","authorName":"合成作者",
                   "likes":600,"collects":120,"comments":300,"publishedAt":1791417600000_i64,
                   "publishedAtSourceField":"time","publishedAtSourceKind":"platform_epoch",
                   "publishedAtPrecision":"millisecond","publishedAtParserVersion":"xhs-detail-time-v2"}
    })],target.clone()).await;
    if start == 0 {
        let media = next(db, install, key).await;
        assert_eq!(media["capabilitiesRequested"][0], "media_slots");
        deliver(db, install, &media, "media_slots", vec![], target.clone()).await;
    }
    if start == 30 {
        last_charged_work(db).await;
    }
    let comments = next(db, install, key).await;
    assert_eq!(comments["capabilitiesRequested"][0], "comments");
    check_incremental_budget(&comments, start);
    let mut receipt = json!({"version":1,"noteId":NOTE,"scope":if start>0{"all_public_comments"}else{"detail_window"},
      "pageCommentCount":300,"expectedCount":if start>0{300}else{30},"uniqueCollectedCount":end-start,
      "state":if complete{"complete"}else{"partial"},"analysisUsability":if start==end{"empty"}else{"usable"},
      "targetIdentity":"matched","stopReason":if complete{"comment_area_end"}else{"comment_cap_reached"}});
    if start > 0 {
        receipt["traversal"] = json!({"mainExhausted":complete || start==end,"repliesExhausted":complete,"identityReliable":true});
    } else {
        receipt["requestedLimit"] = json!(30);
    }
    let record = |i: usize| {
        let mut p = json!({"noteId":NOTE,"commentId":format!("comment-{i}"),
           "text":if i<4 || (30..78).contains(&i) {"扣１"} else {"分享具体经历，长期记录学习情况"}});
        if i == 100 || i == 101 {
            p["sourceTier"] = json!("api");
            p["publishedAt"] = json!(if i == 100 {
                1791676800000_i64
            } else {
                1791504000000_i64
            });
        }
        if i == 102 || i == 103 {
            p["publishedAtText"] = json!(if i == 102 { "2026-07-21" } else { "2026-10-10" });
        }
        if start == 100 && i == 5 {
            p["text"] = json!("原编号正文修订");
        }
        if i >= 30 {
            p["rootCommentId"] = json!("comment-0");
            p["parentCommentId"] = json!("comment-0");
        }
        json!({"kind":if i>=30 {"reply"} else {"comment"},"sourceObject":source,"payload":p})
    };
    // Repeat all 30 old IDs in a later run. Only six new replies may count.
    let roots = if start == 0 || start == 100 && end > start || start == 112 && !complete {
        (0..30).map(record).collect()
    } else {
        vec![]
    };
    deliver(
        db,
        install,
        &comments,
        "comments",
        roots,
        json!({"basis":"known_set","contentExternalId":NOTE,"commentCollection":receipt}),
    )
    .await;
    let replies = next(db, install, key).await;
    assert_eq!(replies["capabilitiesRequested"][0], "replies");
    deliver(
        db,
        install,
        &replies,
        "replies",
        (start.max(30)..end).map(record).collect(),
        target,
    )
    .await;
    if start == 30 {
        assert_next_work_blocked(db).await;
    }
}
async fn assert_next_work_blocked(db: &Database) {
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

async fn last_charged_work(db: &Database) {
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

async fn profile(db: &Database) -> Value {
    sqlx::query_scalar("SELECT facts FROM insights_note_semantic_profile JOIN insights_semantic_evaluation USING(evaluation_ref) WHERE visible")
        .fetch_one(db.pool()).await.unwrap()
}
async fn status(db: &Database) -> String {
    sqlx::query_scalar("SELECT status FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap()
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and LINGGAN_COLLECTION_UPGRADE_PHASE=governance"]
async fn authorized_segments_reclassify_and_revisit_without_recursive_runs() {
    let db = fixture::proof_database("insights_comments").await;
    let (d, i, key) = initial_sample(&db).await;
    authorize_and_resume(&db, d, i).await;
    reclassify(&db, d, i, &key).await;
    revisit_and_check_budget(&db, i, &key).await;
    interrupted_attempt(&db, i, &key).await;
    restrict_one_hook(&db).await;
    shared_scope_and_cancellation(&db, d).await;
}

async fn initial_sample(db: &Database) -> (Uuid, Uuid, String) {
    let d = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,'隔离评论演练','active')",
    )
    .bind(d)
    .execute(db.pool())
    .await
    .unwrap();
    // Complete the migration-time snapshot before inserting new evidence.
    advance(db, None).await.unwrap();
    let (i, key) = station(db).await;
    create_run(
        db,
        &CreateRun {
            idempotency_key: Uuid::new_v4(),
            domain_ref: d,
            source: RunSource::TemporaryKeyword {
                query: "隔离评论演练".into(),
            },
            ranking: None,
            work_limit: 1,
            comment_mode: CommentMode::Sample30,
            comment_target: None,
        },
    )
    .await
    .unwrap();
    let search = next(db, i, &key).await;
    deliver(db,i,&search,"discovery_search",vec![json!({"kind":"discovery_card","resultPosition":1,
      "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
      "payload":{"noteId":NOTE,"url":format!("https://www.xiaohongshu.com/explore/{NOTE}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user"),"title":"合成作品"}})],
      json!({"basis":"maximum_quota","query":"隔离评论演练","maximumQuota":1})).await;
    advance_runs(db).await.unwrap();
    segment(db, i, &key, 0, 30, true).await;
    advance_runs(db).await.unwrap();
    advance(db, None).await.unwrap();
    let first = profile(db).await;
    assert_eq!(first["external_tier"], "high_discussion");
    assert_eq!(first["hook_matched_count"], 4);
    assert_eq!(first["sampled_comment_count"], 30);
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "blocked");
    let target: i32 = sqlx::query_scalar("SELECT target_new_count FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(target, 70);
    (d, i, key)
}

async fn authorize_and_resume(db: &Database, d: Uuid, i: Uuid) {
    let auth = linggan_evidence::grant_authorization(
        db,
        &linggan_evidence::AuthorizationGrant {
            platform: "xhs",
            target_kind: "keyword",
            lane: "deep_archive",
            purpose: &format!("insights_comments:{d}"),
            max_targets: Some(1),
            max_works_per_target: Some(1),
            valid_for_days: 1,
        },
    )
    .await
    .unwrap();
    sqlx::query("INSERT INTO collection_comment_schedule(domain_ref,authorization_ref,station_ref,daily_run_limit,only_content_ref,enabled)
      SELECT $1,$2,i.station_ref,3,p.content_public_ref,true FROM plugin_installation i CROSS JOIN insights_comment_plan p
      WHERE i.installation_ref=$3").bind(d).bind(auth).bind(i).execute(db.pool()).await.unwrap();
    let station_ref: Uuid =
        sqlx::query_scalar("SELECT station_ref FROM collection_comment_schedule")
            .fetch_one(db.pool())
            .await
            .unwrap();
    linggan_evidence::set_station_accepting(db, station_ref, false, "person")
        .await
        .unwrap();
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "blocked");
    let blocked: (i32, Option<Uuid>) =
        sqlx::query_as("SELECT retry_count,collection_run_ref FROM insights_comment_plan")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(blocked, (0, None));
    linggan_evidence::set_station_accepting(db, station_ref, true, "person")
        .await
        .unwrap();
    sqlx::query("UPDATE insights_comment_plan SET next_attempt_at=scope_001_now()")
        .execute(db.pool())
        .await
        .unwrap();
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "queued");
    tick(db, None).await.unwrap();
    advance_runs(db).await.unwrap();
}

async fn reclassify(db: &Database, d: Uuid, i: Uuid, key: &str) {
    for (start, end) in [(30, 60), (60, 90), (90, 100)] {
        segment(db, i, key, start, end, false).await;
        advance_runs(db).await.unwrap();
        advance(db, None).await.unwrap();
        tick(db, None).await.unwrap();
        if end == 90 {
            pause_and_continue(db, d).await;
        }
        let current = profile(db).await;
        assert_eq!(current["sampled_comment_count"], end);
        assert_eq!(
            current["hook_matched_count"],
            if end == 60 { 34 } else { 52 }
        );
        assert_eq!(current["external_tier"], "hook_induced");
        assert_eq!(current["channel_a_eligible"], false);
        assert_eq!(current["channel_b_eligible"], true);
        assert_eq!(
            status(db).await,
            if end == 100 { "satisfied" } else { "running" }
        );
    }
    tick(db, None).await.unwrap();
    let outcome:(i64,i64,i64,i64)=sqlx::query_as("SELECT cardinality(baseline_ids)::bigint,first_collected_count,sample_after,hook_after FROM insights_comment_plan_attempt")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(outcome, (30, 70, 100, 52));
}

async fn revisit_and_check_budget(db: &Database, i: Uuid, key: &str) {
    sqlx::query("UPDATE insights_comment_plan SET last_checked_at='2026-10-10T00:00:00Z'")
        .execute(db.pool())
        .await
        .unwrap();
    for (start, end) in [(100, 106), (106, 106)] {
        sqlx::query("UPDATE insights_comment_plan SET next_attempt_at=scope_001_now()")
            .execute(db.pool())
            .await
            .unwrap();
        tick(db, None).await.unwrap();
        advance_runs(db).await.unwrap();
        segment(db, i, key, start, end, true).await;
        advance_runs(db).await.unwrap();
        advance(db, None).await.unwrap();
        tick(db, None).await.unwrap();
        assert_eq!(status(db).await, "exhausted");
    }
    let results:Vec<(i64,i64,i64)>=sqlx::query_as("SELECT accepted_count,duplicate_count,first_collected_count FROM insights_comment_plan_attempt ORDER BY started_at")
        .fetch_all(db.pool()).await.unwrap();
    assert_eq!(results, vec![(70, 0, 70), (36, 29, 6), (0, 0, 0)]);
    let counts:(i64,i64,i64)=sqlx::query_as("SELECT revised_count,newly_published_count,unknown_time_count FROM insights_comment_plan_attempt WHERE first_collected_count=6").fetch_one(db.pool()).await.unwrap();
    // Two missing times, one impossible day before publication and one day
    // overlapping the cutoff. The original display dates must stay intact.
    let days: (i64, i64) = sqlx::query_as(
        "SELECT count(*),count(*) FILTER(WHERE t.published_at+interval '24 hours'<(e.facts->>'published_at')::timestamptz)
         FROM linggan_material_comment_platform_time t JOIN insights_note_semantic_profile p
         ON p.subject_ref=t.content_public_ref JOIN insights_semantic_evaluation e USING(evaluation_ref)
         WHERE t.precision='day'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(days, (2, 1));
    assert_eq!(counts, (1, 1, 4));
    sqlx::query("UPDATE insights_comment_plan SET next_attempt_at=scope_001_now()")
        .execute(db.pool())
        .await
        .unwrap();
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "blocked");
    let reason: String = sqlx::query_scalar("SELECT blocked_reason FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(reason, "comment_run_budget");
}

async fn pause_and_continue(db: &Database, d: Uuid) {
    let run: Uuid = sqlx::query_scalar("SELECT collection_run_ref FROM insights_comment_plan")
        .fetch_one(db.pool())
        .await
        .unwrap();
    for (action, expected_revision) in [("pause", 1), ("continue", 2)] {
        command_run(
            db,
            run,
            &RunCommand {
                command_ref: Uuid::new_v4(),
                domain_ref: d,
                expected_revision,
                action: action.into(),
            },
        )
        .await
        .unwrap();
        advance_runs(db).await.unwrap();
        tick(db, None).await.unwrap();
        let actual:(Uuid,bool,i64)=sqlx::query_as("SELECT collection_run_ref,collection_comment_run_allowed(collection_run_ref,NULL),first_collected_count FROM insights_comment_plan")
            .fetch_one(db.pool()).await.unwrap();
        assert_eq!(actual, (run, action == "continue", 60));
    }
}

async fn due(db: &Database) {
    sqlx::query("UPDATE insights_comment_plan SET next_attempt_at=scope_001_now()")
        .execute(db.pool())
        .await
        .unwrap();
    tick(db, None).await.unwrap();
    advance_runs(db).await.unwrap();
}

async fn interrupted_attempt(db: &Database, i: Uuid, key: &str) {
    // The cap of three applies to the first part of this isolated proof.
    sqlx::query("UPDATE collection_comment_schedule SET daily_run_limit=6")
        .execute(db.pool())
        .await
        .unwrap();
    due(db).await;
    for (start, end) in [(106, 112), (112, 112), (112, 112), (112, 112)] {
        segment(db, i, key, start, end, false).await;
        advance_runs(db).await.unwrap();
        advance(db, None).await.unwrap();
        tick(db, None).await.unwrap();
    }
    let failed:(String,String,bool,i32,i64)=sqlx::query_as("SELECT status,blocked_reason,
        next_attempt_at BETWEEN scope_001_now()+interval '14 minutes' AND scope_001_now()+interval '15 minutes',
        target_new_count,first_collected_count FROM insights_comment_plan")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        failed,
        (
            "retry_wait".into(),
            "no_progress_after_bounded_retries".into(),
            true,
            24,
            6
        )
    );
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "retry_wait");
    due(db).await;
    segment(db, i, key, 112, 112, true).await;
    advance_runs(db).await.unwrap();
    advance(db, None).await.unwrap();
    tick(db, None).await.unwrap();
    assert_eq!(status(db).await, "exhausted");
    let result: (i32, i32, i64, i64) = sqlx::query_as(
        "SELECT cardinality(baseline_ids),target_new_count,first_collected_count,sample_after
          FROM insights_comment_plan_attempt ORDER BY started_at DESC LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(result, (112, 24, 0, 112));
}

async fn restrict_one_hook(db: &Database) {
    let before = profile(db).await;
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
       SELECT content_public_ref,'comment-0','撤回口令样本' FROM insights_comment_plan")
        .execute(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
    let after = profile(db).await;
    for field in ["sampled_comment_count", "hook_matched_count"] {
        assert_eq!(
            after[field].as_i64().unwrap() + 1,
            before[field].as_i64().unwrap()
        );
    }
    assert_ne!(before["comment_version"], after["comment_version"]);
}

async fn shared_scope_and_cancellation(db: &Database, d: Uuid) {
    let second = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,'并域演练','active')",
    )
    .bind(second)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
       SELECT gen_random_uuid(),content_public_ref,$1,'reference','legacy_domain_migration',package_ref
       FROM linggan_material_domain_usage LIMIT 1").bind(second).execute(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
    due(db).await;
    let active: (i64, i32, Uuid) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM insights_comment_plan_attempt WHERE ended_at IS NULL),
        cardinality(domain_refs),execution_domain_ref FROM insights_comment_plan",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(active, (1, 2, d));
    sqlx::query("UPDATE observation_domain SET status='paused' WHERE domain_ref=$1")
        .bind(second)
        .execute(db.pool())
        .await
        .unwrap();
    advance(db, None).await.unwrap();
    tick(db, None).await.unwrap();
    let remaining:(Vec<Uuid>,bool)=sqlx::query_as("SELECT domain_refs,collection_comment_run_allowed(collection_run_ref,NULL) FROM insights_comment_plan").fetch_one(db.pool()).await.unwrap();
    assert_eq!(remaining, (vec![d], true));
    sqlx::query("INSERT INTO insights_ownership_history(platform,native_id,publication_ref) VALUES('xhs',$1,gen_random_uuid())").bind(NOTE).execute(db.pool()).await.unwrap();
    assert!(!sqlx::query_scalar::<_,bool>("SELECT collection_comment_run_allowed(collection_run_ref,NULL) FROM insights_comment_plan")
        .fetch_one(db.pool()).await.unwrap());
    sqlx::query("INSERT INTO insights_dirty SELECT 'external_material',content_public_ref,scope_001_now() FROM insights_comment_plan ON CONFLICT DO NOTHING")
        .execute(db.pool()).await.unwrap();
    advance(db, None).await.unwrap();
    assert_eq!(status(db).await, "cancelled");
    let stopped:(String,i64,i64)=sqlx::query_as("SELECT r.control_intent,(SELECT count(*) FROM collection_work_order WHERE queue_state='queued'),
        (SELECT count(*) FROM linggan_material_comment_first_admission) FROM insights_comment_plan p JOIN collection_run r ON r.run_ref=p.collection_run_ref")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(stopped, ("stopped".into(), 0, 112));
}

fn check_incremental_budget(comments: &Value, start: usize) {
    if start > 0 {
        assert_eq!(comments["commentMode"], "all_public");
        let budget = &comments["incrementalCommentBudget"];
        assert_eq!(budget["knownCommentIds"].as_array().unwrap().len(), start);
        assert_eq!(
            budget["newUniqueLimit"],
            match start {
                90 => 10,
                112 => 24,
                _ => 30,
            }
        );
    }
}
