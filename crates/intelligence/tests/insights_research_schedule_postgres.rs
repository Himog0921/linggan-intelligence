//! P11 delta, registration and independent B handoff proof on a synthetic schema.
#[path = "support/insights_schedule_cases.rs"]
mod cases;
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;

use linggan_intelligence::insights::{
    advance,
    research::{
        schedule::{self, HistoricalDisposition},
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
        None,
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
    assert_eq!(detail["speaker_key"], Value::Null);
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
    assert_eq!(current(db, "standalone").await.0, independent);
    comment(
        db,
        "standalone",
        "孩子能口述但落笔时常常停住",
        None,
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
