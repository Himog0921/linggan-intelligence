//! P11 delta, registration and independent B handoff proof on a synthetic schema.
#[path = "support/insights_schedule_cases.rs"]
mod cases;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;

use linggan_intelligence::insights::{
    advance,
    research::{
        schedule::{self, HistoricalCommentApproval, HistoricalCommentKey, HistoricalDisposition},
        write::{PolicyCommand, record_policy},
    },
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

const WORK: &str = "00000000000000000b110001";
const TIME: &str = "2026-10-22T11:00:00Z";

async fn admin(db: &Database, email: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),$1,'合成成员','admin','active','fixture',scope_001_now()) RETURNING member_ref",
    ).bind(email).fetch_one(db.pool()).await.unwrap()
}

async fn register(db: &Database, profile: Uuid, member: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO insights_research_request(member_ref,profile_ref,evaluation_ref)
         SELECT $1,profile_ref,evaluation_ref FROM insights_note_semantic_profile WHERE profile_ref=$2
         RETURNING request_ref",
    ).bind(member).bind(profile).fetch_one(db.pool()).await.unwrap()
}

async fn comment(
    db: &Database,
    id: &str,
    body: &str,
    author: Option<&str>,
    parent: Option<&str>,
    time: &str,
) {
    let mut payload = json!({"commentId":id,"noteId":WORK,"text":body});
    if let Some(author) = author {
        payload["authorId"] = json!(author);
    }
    let (kind, package, target) = if let Some(parent) = parent {
        payload["rootCommentId"] = json!("root");
        payload["replyToCommentId"] = json!(parent);
        payload["replyTargetSource"] = json!("platform_comment_id");
        ("reply", "replies", json!({"contentExternalId":WORK}))
    } else {
        ("comment", "comments", json!({"contentExternalId":WORK}))
    };
    fixture::submit_package_at(db,package,target,json!({
        "kind":kind,"sourceObject":{"platform":"xhs","type":"content","externalId":WORK},"payload":payload,
    }),time).await;
}

async fn current(db: &Database, key: &str) -> (Uuid, String, String, Value) {
    sqlx::query_as(
        "SELECT need_ref,state,reason,detail FROM insights_research_need
         WHERE lane='B' AND target_key=$1 AND state<>'superseded'",
    )
    .bind(key)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

struct Proof {
    db: Database,
    domain: Uuid,
    work: Uuid,
    profile: Uuid,
    actor: Uuid,
    other: Uuid,
    older: Uuid,
}

async fn setup(schema: &str) -> Proof {
    let db = fixture::proof_database(schema).await;
    advance(&db, None).await.unwrap();
    let domain: Uuid = sqlx::query_scalar(
        "INSERT INTO observation_domain(domain_ref,name,status)
         VALUES(gen_random_uuid(),'合成研究域','active') RETURNING domain_ref",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let actor = admin(&db, "p11-admin@example.invalid").await;
    let other = admin(&db, "p11-other@example.invalid").await;
    let older = admin(&db, "p11-older@example.invalid").await;
    fixture::submit_package_at(&db,"content_detail",json!({"contentExternalId":WORK}),json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},
        "payload":{"title":"口述与写下来的差异","bodyText":"先口述，再写下第一行。","authorId":"creator",
                   "likes":2,"collects":1,"comments":1}
    }),TIME).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(WORK)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
        SELECT gen_random_uuid(),public_ref,$2,'primary','domain_research','legacy_domain_migration',first_package_ref
        FROM linggan_material_content WHERE public_ref=$1")
        .bind(work).bind(domain).execute(db.pool()).await.unwrap();
    advance(&db, None).await.unwrap();
    let profile:Uuid=sqlx::query_scalar("SELECT profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2 AND visible")
        .bind(domain).bind(work).fetch_one(db.pool()).await.unwrap();

    record_policy(
        &db,
        &PolicyCommand {
            event_key: "p11:test-policy".into(),
            actor_ref: actor,
            domain_ref: domain,
            previous_policy_ref: None,
            purpose: "operating".into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离验证".into(),
        },
    )
    .await
    .unwrap();
    Proof {
        db,
        domain,
        work,
        profile,
        actor,
        other,
        older,
    }
}

async fn assert_historical(proof: &Proof) {
    let Proof {
        db,
        domain,
        profile,
        older,
        ..
    } = proof;
    let (domain, profile, older) = (*domain, *profile, *older);
    let old = register(db, profile, older).await;
    assert_eq!(schedule::tick(db, Some(domain)).await.unwrap(), 0);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM insights_research_checkpoint")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );

    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(domain).execute(db.pool()).await.unwrap();
    let checkpoints =
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM insights_research_checkpoint")
            .fetch_one(db.pool())
            .await
            .unwrap();
    for _ in 0..2 {
        let page = schedule::preview_historical(db, domain, None, 40)
            .await
            .unwrap();
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].request_ref, old);
        assert_eq!(page[0].disposition, HistoricalDisposition::ResearchNeeded);
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM insights_research_checkpoint")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        checkpoints
    );
}

async fn assert_comment_handoff(proof: &Proof) {
    let Proof { db, domain, .. } = proof;
    let domain = *domain;
    // Direct and context-dependent replies share a proven parent but have different needs.
    comment(
        db,
        "root",
        "我家做口算时能先讲思路",
        Some("root-speaker"),
        None,
        TIME,
    )
    .await;
    comment(
        db,
        "standalone",
        "孩子能口述但落笔时常常停住",
        Some("standalone-reader"),
        Some("parent"),
        TIME,
    )
    .await;
    comment(
        db,
        "dependent",
        "我家也是",
        Some("dependent-speaker"),
        Some("parent"),
        TIME,
    )
    .await;
    comment(
        db,
        "creator",
        "作者这次补充一下原例",
        Some("creator"),
        None,
        TIME,
    )
    .await;
    assert!(schedule::tick(db, Some(domain)).await.unwrap() >= 4);
    let (independent, state, reason, detail) = current(db, "standalone").await;
    assert_eq!(
        (state.as_str(), reason.as_str()),
        ("handed_off", "awaiting_p12")
    );
    assert_eq!(detail["relation_speaker"], "unknown");
    assert!(detail["speaker_key"].is_string());
    assert_eq!(detail["context"]["type"], "none");
    assert_eq!(detail["legacy"], Value::Null);
    assert_eq!(current(db, "creator").await.2, "creator_voice");
    assert_eq!(current(db, "dependent").await.2, "comment_context_missing");
    let first_dependent = current(db, "dependent").await.0;
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM insights_research_need WHERE lane='A'")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        0
    );

    assert_parent_change(proof, independent, first_dependent).await;
}

async fn assert_parent_change(proof: &Proof, independent: Uuid, first_dependent: Uuid) {
    let Proof {
        db, domain, work, ..
    } = proof;
    let (domain, work) = (*domain, *work);
    comment(
        db,
        "parent",
        "我想比较的是独立写下第一行",
        Some("parent-speaker"),
        Some("root"),
        TIME,
    )
    .await;
    schedule::tick(db, Some(domain)).await.unwrap();
    let (dependent, _, _, detail) = current(db, "dependent").await;
    assert_ne!(dependent, first_dependent);
    assert_eq!(detail["context"]["type"], "parent");
    assert_eq!(detail["relation_speaker"], "different");
    comment(
        db,
        "parent",
        "我想比较的是独立写下第一行",
        Some("changed-parent-speaker"),
        Some("root"),
        "2026-10-22T11:30:00Z",
    )
    .await;
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_ne!(current(db, "dependent").await.0, dependent);
    assert_eq!(current(db, "standalone").await.0, independent);
    comment(
        db,
        "standalone",
        "孩子能口述但落笔时常常停住",
        Some("standalone-reader"),
        Some("parent"),
        "2026-10-22T12:00:00Z",
    )
    .await;
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_eq!(current(db, "standalone").await.0, independent);
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_need WHERE target_key='standalone'"
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        1
    );

    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
                 VALUES($1,'parent','隔离撤证')").bind(work).execute(db.pool()).await.unwrap();
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_eq!(current(db, "parent").await.2, "comment_restricted");
    assert_eq!(current(db, "dependent").await.2, "comment_context_missing");
    assert_eq!(current(db, "standalone").await.0, independent);
}

async fn assert_shared_demands(proof: &Proof) {
    let Proof {
        db,
        domain,
        profile,
        actor,
        other,
        ..
    } = proof;
    let (domain, profile, actor, other) = (*domain, *profile, *actor, *other);
    let first = register(db, profile, actor).await;
    let second = register(db, profile, other).await;
    schedule::tick(db, Some(domain)).await.unwrap();
    let demands:(i64,i64)=sqlx::query_as(
        "SELECT count(*),count(DISTINCT need_ref) FROM insights_research_demand WHERE state='active'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(demands, (4, 2));
    sqlx::query("UPDATE insights_research_request SET status='cancelled' WHERE request_ref=$1")
        .bind(first)
        .execute(db.pool())
        .await
        .unwrap();
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_demand
                   WHERE state='active' AND request_ref=$1"
        )
        .bind(second)
        .fetch_one(db.pool())
        .await
        .unwrap(),
        2
    );

    sqlx::query("UPDATE insights_research_request SET status='cancelled' WHERE request_ref=$1")
        .bind(second)
        .execute(db.pool())
        .await
        .unwrap();
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM insights_research_need WHERE lane='A' AND state='cancelled'"
        )
        .fetch_one(db.pool())
        .await
        .unwrap(),
        2
    );
    let paid: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_ai_batch),
                (SELECT count(*) FROM linggan_model_invocation),
                (SELECT count(*) FROM insights_research_fulfillment)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(paid, (0, 0, 0));
}

#[tokio::test]
#[ignore = "requires isolated local PostgreSQL with PGVector"]
async fn independent_comments_and_nomination_demands_use_committed_changes() {
    let proof = setup("insights_p11_schedule").await;
    assert_historical(&proof).await;
    assert_comment_handoff(&proof).await;
    assert_shared_demands(&proof).await;
    cases::assert_comment_page(&proof).await;
    cases::assert_retry_and_unknown_author(&proof).await;
    cases::assert_row_error_replay(&proof).await;
    cases::assert_auto_requalification_and_reconcile(&proof).await;
    cases::assert_roles_and_member_revocation(&proof).await;
}

#[tokio::test]
#[ignore = "requires isolated local PostgreSQL with PGVector"]
async fn unavailable_work_stops_retrying_without_affecting_pending_projections_or_revocation() {
    let proof = setup("insights_schedule_unavailable").await;
    assert_historical(&proof).await;
    cases::assert_unavailable_without_profile(&proof).await;
    cases::assert_retry_and_unknown_author(&proof).await;
    cases::assert_unavailable_with_profile(&proof).await;
}

#[tokio::test]
#[ignore = "requires isolated local PostgreSQL with PGVector"]
async fn historical_intake_is_exact_versioned_bounded_and_replayable() {
    let proof = setup("insights_d5_history").await;
    seed_historical_comments(&proof.db).await;
    assert_historical(&proof).await;
    assert_history_inventory(&proof.db, proof.domain, proof.work).await;
    let before = research_counts(&proof.db).await;
    let second = assert_history_replay(&proof).await;
    assert_history_version_difference(&proof, &second).await;
    assert_history_batch_tail(&proof).await;
    let after = research_counts(&proof.db).await;
    assert_eq!(
        (after.1, after.2, after.3, before.1, before.2, before.3),
        (0, 0, 0, 0, 0, 0)
    );
    assert_history_waiting_parent(&proof).await;
    assert_history_approval_window(&proof).await;
    assert_featured_history(&proof).await;
}

async fn seed_historical_comments(db: &Database) {
    for (key, body, speaker, parent) in [
        (
            "historical-root",
            "孩子能先口述一道题的做法",
            Some("reader-a"),
            None,
        ),
        (
            "historical-reply",
            "孩子能讲思路却常卡在写第一行",
            Some("reader-b"),
            Some("missing-parent"),
        ),
        (
            "historical-context",
            "我家也是",
            Some("reader-c"),
            Some("missing-parent"),
        ),
        (
            "historical-outside",
            "我把口述录音再转成文字",
            Some("reader-d"),
            None,
        ),
        (
            "historical-author",
            "作者补充一下是几点写的",
            Some("creator"),
            None,
        ),
        ("historical-unknown", "孩子会卡在题目第二部分", None, None),
    ] {
        comment(db, key, body, speaker, parent, TIME).await;
    }
}

async fn assert_history_inventory(db: &Database, domain: Uuid, work: Uuid) {
    let before = research_counts(db).await;
    let history = schedule::inventory_historical_comments(db, domain, work, None)
        .await
        .unwrap();
    assert_eq!(history.len(), 6);
    assert_eq!(
        history
            .iter()
            .find(|row| row.key.target_key == "historical-context")
            .unwrap()
            .reason,
        "comment_context_missing"
    );
    assert_eq!(
        history
            .iter()
            .find(|row| row.key.target_key == "historical-author")
            .unwrap()
            .reason,
        "creator_voice"
    );
    let anonymous = history
        .iter()
        .find(|row| row.key.target_key == "historical-unknown")
        .unwrap();
    assert_eq!(anonymous.state, "handed_off");
    assert_eq!(anonymous.reason, "awaiting_p12");
    assert!(anonymous.source["speaker_key"].is_null());
    assert!(anonymous.legacy.is_none());
    assert!(
        history
            .iter()
            .all(|row| row.featured == Some(false) && row.work_has_comment_need == Some(false))
    );
    assert_eq!(research_counts(db).await, before);
}

fn history_key(work: Uuid, target: &str) -> HistoricalCommentKey {
    HistoricalCommentKey {
        work_ref: work,
        target_key: target.into(),
    }
}

fn approved_history(
    rows: Vec<schedule::HistoricalCommentPreview>,
) -> Vec<HistoricalCommentApproval> {
    rows.into_iter()
        .map(|row| {
            assert!(row.eligible_for_intake, "{row:?}");
            HistoricalCommentApproval {
                key: row.key,
                version: row.version.unwrap(),
            }
        })
        .collect()
}

async fn assert_history_replay(proof: &Proof) -> Vec<HistoricalCommentApproval> {
    let (db, domain, work, actor) = (&proof.db, proof.domain, proof.work, proof.actor);
    let keys = vec![
        history_key(work, "historical-root"),
        history_key(work, "historical-reply"),
    ];
    let first = approved_history(
        schedule::preview_historical_comments(db, domain, &keys[..1])
            .await
            .unwrap(),
    );
    let batch = Uuid::new_v4();
    assert!(
        schedule::intake_historical_comments(db, domain, batch, actor, true, &first)
            .await
            .is_err()
    );
    let first_run = schedule::intake_historical_comments(db, domain, batch, actor, false, &first)
        .await
        .unwrap();
    assert_eq!(first_run.len(), 1);
    assert!(first_run[0].newly_enqueued);
    assert_eq!(
        first_run[0].change_reason.as_deref(),
        Some("history_comment_registered")
    );
    assert_eq!(first_run[0].preview.coverage, "equivalent");

    let existing = schedule::preview_historical_comments(db, domain, &keys)
        .await
        .unwrap();
    assert!(
        existing
            .iter()
            .all(|row| row.work_has_comment_need == Some(true))
    );
    assert_eq!(existing[0].coverage, "equivalent");
    assert_eq!(existing[1].coverage, "missing");
    let second = approved_history(existing.into_iter().skip(1).collect());
    assert!(
        schedule::intake_historical_comments(db, domain, batch, actor, false, &second)
            .await
            .is_err()
    );
    let second_run =
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, &second)
            .await
            .unwrap();
    assert!(second_run[0].newly_enqueued);
    assert_eq!(second_run[0].preview.coverage, "equivalent");
    let replay = schedule::intake_historical_comments(db, domain, batch, actor, false, &first)
        .await
        .unwrap();
    let new_batch_replay =
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, &first)
            .await
            .unwrap();
    assert!(!replay[0].newly_enqueued);
    assert_eq!(replay[0].change_ref, first_run[0].change_ref);
    assert_eq!(new_batch_replay[0].change_ref, first_run[0].change_ref);
    assert!(!new_batch_replay[0].newly_enqueued);
    assert_eq!(
        all_b_keys(db).await,
        ["historical-reply", "historical-root"]
    );

    second
}

async fn assert_history_version_difference(proof: &Proof, second: &[HistoricalCommentApproval]) {
    let (db, domain, work, actor) = (&proof.db, proof.domain, proof.work, proof.actor);
    let reply = [history_key(work, "historical-reply")];
    let original_need = current(db, "historical-reply").await.0;
    comment(
        db,
        "historical-reply",
        "孩子能讲思路却常卡在写第一行",
        Some("reader-b"),
        Some("missing-parent"),
        "2026-10-22T12:00:00Z",
    )
    .await;
    let recapture = schedule::preview_historical_comments(db, domain, &reply)
        .await
        .unwrap();
    assert_eq!(recapture[0].coverage, "equivalent");
    assert_eq!(recapture[0].current_need_ref, Some(original_need));
    comment(
        db,
        "historical-reply",
        "孩子能讲思路却常卡在写第一行",
        Some("reader-b"),
        Some("different-parent"),
        "2026-10-22T13:00:00Z",
    )
    .await;
    let version_delta = schedule::preview_historical_comments(db, domain, &reply)
        .await
        .unwrap();
    assert_eq!(version_delta[0].coverage, "different");
    assert!(
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, second)
            .await
            .is_err()
    );
    schedule::intake_historical_comments(
        db,
        domain,
        Uuid::new_v4(),
        actor,
        false,
        &approved_history(version_delta),
    )
    .await
    .unwrap();
    assert_ne!(current(db, "historical-reply").await.0, original_need);
    let old: String =
        sqlx::query_scalar("SELECT state FROM insights_research_need WHERE need_ref=$1")
            .bind(original_need)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(old, "superseded");
}

async fn assert_history_batch_tail(proof: &Proof) {
    let (db, domain, work, profile) = (&proof.db, proof.domain, proof.work, proof.profile);
    // The last item in an explicit discovery batch cannot start archive discovery.
    comment(
        db,
        "archive-outside",
        "不在清单的旧档回复可以留在后续增量",
        Some("archive-reader"),
        None,
        "2026-10-22T14:00:00Z",
    )
    .await;
    sqlx::query(
        "UPDATE insights_research_change SET state='blocked',reason='fixture_missing_capture_event'
         WHERE work_ref=$1 AND source_kind='comment' AND target_key='archive-outside'",
    )
    .bind(work)
    .execute(db.pool())
    .await
    .unwrap();
    let discovery = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO insights_research_change(change_ref,source_kind,source_key,event_version,
             domain_ref,work_ref,profile_ref,target_key)
         VALUES($1,'comment_discovered',$3::uuid::text,'fixture-explicit',$2,$3,$4,'historical-root')",
    ).bind(discovery).bind(domain).bind(work).bind(profile).execute(db.pool()).await.unwrap();
    assert_eq!(
        schedule::tick_changes(db, domain, &[discovery])
            .await
            .unwrap(),
        1
    );
    assert_eq!(
        all_b_keys(db).await,
        ["historical-reply", "historical-reply", "historical-root"]
    );
    assert!(!sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT FROM insights_research_change WHERE source_kind='comment_discovered'
         AND work_ref=$1 AND target_key='archive-outside')",
    ).bind(work).fetch_one(db.pool()).await.unwrap());
}

async fn assert_history_waiting_parent(proof: &Proof) {
    let (db, domain, work, actor) = (&proof.db, proof.domain, proof.work, proof.actor);
    let waiting_key = history_key(work, "historical-context");
    let waiting =
        schedule::preview_historical_comments(db, domain, std::slice::from_ref(&waiting_key))
            .await
            .unwrap()
            .pop()
            .unwrap();
    assert!(waiting.eligible_for_waiting_intake);
    let waiting_result = schedule::intake_historical_comments(
        db,
        domain,
        Uuid::new_v4(),
        actor,
        false,
        &[HistoricalCommentApproval {
            key: waiting_key,
            version: waiting.version.unwrap(),
        }],
    )
    .await
    .unwrap();
    assert_eq!(
        waiting_result[0].change_reason.as_deref(),
        Some("history_comment_waiting_for_parent")
    );
    assert_eq!(current(db, "historical-context").await.1, "waiting");
    comment(
        db,
        "missing-parent",
        "孩子讲完后还是要提醒写第一行",
        Some("parent-reader"),
        Some("different-anchor"),
        "2026-10-22T14:00:00Z",
    )
    .await;
    schedule::tick(db, Some(domain)).await.unwrap();
    assert_eq!(current(db, "historical-context").await.1, "handed_off");
    assert!(
        all_b_keys(db)
            .await
            .iter()
            .all(|key| key != "historical-outside")
    );
}

async fn assert_history_approval_window(proof: &Proof) {
    let (db, domain, work, profile, actor) = (
        &proof.db,
        proof.domain,
        proof.work,
        proof.profile,
        proof.actor,
    );
    let remaining = schedule::preview_historical_comments(
        db,
        domain,
        &[history_key(work, "historical-outside")],
    )
    .await
    .unwrap();
    let remaining = approved_history(remaining);
    sqlx::query(
        "INSERT INTO insights_research_dispatch_approval(domain_ref,policy_revision,work_refs,approved_by,
             starts_at,ends_at,max_pico_usd,reason)
         VALUES($1,1,ARRAY[$2],$3,clock_timestamp()-interval '1 day',
              clock_timestamp()+interval '1 day',1,'合成审批窗口')",
    ).bind(domain).bind(work).bind(actor).execute(db.pool()).await.unwrap();
    let held = schedule::preview_historical_comments(
        db,
        domain,
        &[history_key(work, "historical-outside")],
    )
    .await
    .unwrap();
    assert_eq!(held[0].dispatch_window_open, Some(true));
    assert!(!held[0].eligible_for_intake);
    assert!(
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, &remaining)
            .await
            .is_err()
    );
    let held_change: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_research_change(source_kind,source_key,event_version,
           domain_ref,work_ref,profile_ref,target_key)
         VALUES('history_comment','history-comment.v1',$1,$2,$3,$4,'historical-outside')
         RETURNING change_ref",
    )
    .bind(&remaining[0].version)
    .bind(domain)
    .bind(work)
    .bind(profile)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        schedule::tick_changes(db, domain, &[held_change])
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT reason FROM insights_research_change WHERE change_ref=$1"
        )
        .bind(held_change)
        .fetch_one(db.pool())
        .await
        .unwrap(),
        "history_comment_outside_scope"
    );
    sqlx::query(
        "UPDATE insights_research_dispatch_approval SET stopped_at=clock_timestamp(),
         stopped_by=$2,stop_reason='合成审批关闭' WHERE domain_ref=$1",
    )
    .bind(domain)
    .bind(actor)
    .execute(db.pool())
    .await
    .unwrap();
    let resumed =
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, &remaining)
            .await
            .unwrap();
    assert_eq!(resumed[0].change_ref, Some(held_change));
    assert!(!resumed[0].newly_enqueued);
    assert!(resumed[0].resumed);
    assert_eq!(resumed[0].change_state.as_deref(), Some("applied"));
}

async fn assert_featured_history(proof: &Proof) {
    let (db, domain, work, actor) = (&proof.db, proof.domain, proof.work, proof.actor);
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":WORK}),json!({
        "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},
        "payload":{"title":"口述与写下来的差异","bodyText":"先口述，再写下第一行。","authorId":"creator",
                   "likes":700,"collects":1,"comments":1}
    }),"2026-10-23T10:00:00Z").await;
    advance(db, None).await.unwrap();
    let featured =
        schedule::preview_historical_comments(db, domain, &[history_key(work, "archive-outside")])
            .await
            .unwrap();
    assert_eq!(featured[0].featured, Some(true));
    let featured = approved_history(featured);
    assert!(
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, false, &featured)
            .await
            .is_err()
    );
    let featured =
        schedule::intake_historical_comments(db, domain, Uuid::new_v4(), actor, true, &featured)
            .await
            .unwrap();
    assert_eq!(
        featured[0].change_reason.as_deref(),
        Some("history_comment_registered")
    );
}

async fn research_counts(db: &Database) -> (i64, i64, i64, i64) {
    sqlx::query_as(
        "SELECT (SELECT count(*) FROM insights_research_need),
                (SELECT count(*) FROM insights_research_dispatch_job),
                (SELECT count(*) FROM linggan_model_invocation),
                (SELECT count(*) FROM collection_work_order)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn all_b_keys(db: &Database) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT target_key FROM insights_research_need WHERE lane='B' ORDER BY target_key",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}
