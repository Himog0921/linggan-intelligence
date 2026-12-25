//! Real PostgreSQL, executor and SDK, with a synthetic loopback transport only.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;
#[allow(dead_code)]
#[path = "support/content_understanding_fixture.rs"]
mod l1_setup;
#[path = "support/ai_writing_fixture.rs"]
mod setup;
#[allow(dead_code)]
#[path = "support/content_understanding_endpoint.rs"]
mod wire;
use dossier::{DOMAIN, fixture};
use linggan_intelligence::{
    ai_foundation::{
        content_understanding as owner,
        executor::{ExecutorSession, service},
    },
    insights::{
        advance,
        discovery::Viewer,
        research::{accounting, schedule, write::*},
    },
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use uuid::Uuid;

fn grounded_reply(packet: &Value) -> Value {
    let mut reply = wire::draft(packet);
    let title = packet["material"]["texts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["kind"] == "title")
        .expect("synthetic original title");
    reply["evidenceCandidates"]["text"][1] = json!({
      "id":"ev_title","inputCitationId":title["citationId"],"quote":title["text"]
    });
    let subject = &mut reply["core"]["knowledgeUnits"][1];
    subject["statement"] = json!("合成内容理解流程");
    subject["evidenceRefs"] = json!(["ev_title"]);
    reply["core"]["knowledgeUnits"][2]["assertionKind"] = json!("observation");
    reply
}

async fn member(db: &Database, name: &str) -> Uuid {
    sqlx::query_scalar("INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
        VALUES(gen_random_uuid(),$1,'合成编辑','admin','active','fixture',scope_001_now()) RETURNING member_ref")
        .bind(name).fetch_one(db.pool()).await.unwrap()
}

async fn consume(db: &Database) {
    for _ in 0..3 {
        schedule::tick(db, Some(DOMAIN)).await.unwrap();
    }
    let failures: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT source_kind,reason FROM insights_research_change WHERE state='retry'",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert!(failures.is_empty(), "unresolved changes: {failures:?}");
}

async fn nominate(db: &Database, profile: Uuid, who: Uuid) -> Uuid {
    let version: Uuid = sqlx::query_scalar(
        "SELECT evaluation_ref FROM insights_note_semantic_profile WHERE profile_ref=$1",
    )
    .bind(profile)
    .fetch_one(db.pool())
    .await
    .unwrap();
    Viewer::new(db.clone(), who, None)
        .await
        .unwrap()
        .nominate(profile, version, None)
        .await
        .unwrap()
        .unwrap()
}

async fn aggregate(db: &Database, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.pool()).await.unwrap()
}

#[tokio::test]
#[ignore = "controlled loopback SDK and isolated PostgreSQL only"]
async fn two_members_one_real_supplier_attempt_no_extra_inference() {
    round_trip(false).await;
}

#[tokio::test]
#[ignore = "controlled loopback SDK and isolated PostgreSQL only"]
async fn policy_revoked_while_response_held_keeps_only_the_supplier_receipt() {
    round_trip(true).await;
}

async fn round_trip(revoke: bool) {
    let db = fixture::proof_database(&format!("p11_auto_{}", Uuid::new_v4().simple())).await;
    advance(&db, None).await.unwrap();
    let endpoint = wire::Endpoint::with_draft(grounded_reply).await;
    let adapter = PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap().into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut session = ExecutorSession::acquire(&db, "p11-setup", 4).await.unwrap();
    let model = setup::prepare_with_actual_probe(&db, &endpoint.url, &session, &adapter).await;
    l1_setup::configure_high(&db, &model).await;
    session.request_drain().await.unwrap();
    session.complete_drain().await.unwrap();
    drop(session);
    let probe_count = endpoint.requests.lock().unwrap().len();
    let author = member(&db, "p11-a@example.invalid").await;
    let other = member(&db, "p11-b@example.invalid").await;
    let package=fixture::submit_package(&db,"content_detail",json!({"contentExternalId":"dossier-note"}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"title":"合成内容理解流程","bodyText":"合成说明🙂：先摆出材料，再按步骤核对。","authorId":"synthetic-author"}})).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id='dossier-note'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    dossier::register_research_use(&db, work, package).await;
    advance(&db, None).await.unwrap();
    let profile:Uuid=sqlx::query_scalar("SELECT profile_ref FROM insights_note_semantic_profile WHERE subject_ref=$1 AND domain_ref=$2 AND visible")
        .bind(work).bind(DOMAIN).fetch_one(db.pool()).await.unwrap();
    let policy = record_policy(
        &db,
        &PolicyCommand {
            event_key: "p11-setup".into(),
            domain_ref: DOMAIN,
            actor_ref: author,
            previous_policy_ref: None,
            purpose: "operating".into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离服务验收".into(),
        },
    )
    .await
    .unwrap();
    let WriteOutcome::Accepted(policy) = policy else {
        panic!("test domain was not enabled")
    };
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(DOMAIN).execute(db.pool()).await.unwrap();

    let (first, withdrawer, withdrawn, owner_view) =
        join_supply(&db, profile, author, other, work).await;
    settle_supply(
        &db,
        endpoint,
        adapter,
        probe_count,
        (withdrawer, withdrawn),
        (author, policy),
        revoke,
    )
    .await;
    consume(&db).await;
    if revoke {
        assert_eq!(aggregate(&db,"SELECT count(*) FROM insights_research_request WHERE status='blocked' AND reason='scope_changed'").await,2);
        assert_eq!(
            aggregate(&db, "SELECT count(*) FROM insights_research_fulfillment").await,
            0
        );
        assert_eq!(
            aggregate(&db, "SELECT count(*) FROM insights_research_brief_item").await,
            0
        );
        let ledger = accounting::receipts(&db, DOMAIN, "-infinity", "infinity")
            .await
            .unwrap();
        assert_eq!(ledger["totals"]["attempts"], 1);
        assert_eq!(ledger["calls"][0]["usedByRevisions"], 0);
        return;
    }

    prove_reuse(&db, profile, author, first, &owner_view).await;
    check_incremental_changes(&db, profile, author).await;
}
async fn join_supply(
    db: &Database,
    profile: Uuid,
    author: Uuid,
    other: Uuid,
    work: Uuid,
) -> (Uuid, Uuid, Uuid, Viewer) {
    let (first, second) = tokio::join!(nominate(db, profile, author), nominate(db, profile, other));
    assert_ne!(first, second);
    assert_eq!(nominate(db, profile, author).await, first);
    consume(db).await;
    assert_eq!(aggregate(db,"SELECT count(*) FROM insights_research_demand WHERE source_kind='member' AND state='active'").await,4);
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM linggan_content_understanding_request"
        )
        .await,
        0
    );
    // Existing automatic L1, not the disabled P11 dispatch path, owns this work.
    let setting = owner::read_automation(db, DOMAIN).await.unwrap();
    owner::change_automation(
        db,
        &owner::AutomationChange {
            command_ref: Uuid::new_v4(),
            domain_ref: DOMAIN,
            expected_revision: setting.revision,
            enabled: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(owner::automation_tick(db, &mut None).await.unwrap(), 1);
    assert_eq!(owner::automation_tick(db, &mut None).await.unwrap(), 0);
    let preview = owner::preview(db, DOMAIN, work).await.unwrap();
    let reused = owner::start(
        db,
        &owner::Start {
            command_ref: Uuid::new_v4(),
            work_ref: work,
            domain_ref: DOMAIN,
            knowledge_cutoff: preview["knowledgeCutoff"].as_str().unwrap().into(),
            input_hash: preview["inputHash"].as_str().unwrap().into(),
            task_config_ref: serde_json::from_value(preview["taskConfigRef"].clone()).unwrap(),
            task_revision: preview["taskRevision"].as_i64().unwrap(),
        },
    )
    .await
    .unwrap();
    assert!(reused.reused);
    consume(db).await;
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_need WHERE lane='A' AND state='joined'"
        )
        .await,
        2
    );
    assert_eq!(aggregate(db, "SELECT count(DISTINCT item_ref) FROM insights_research_binding WHERE disposition='shared'").await,1);

    let withdrawer = member(db, "p11-withdraw@example.invalid").await;
    let withdrawn = nominate(db, profile, withdrawer).await;
    consume(db).await;
    let owner_view = Viewer::new(db.clone(), author, None).await.unwrap();
    assert!(owner_view.cancel(withdrawn).await.unwrap().is_none());
    // The opt-in consumer can stop without cancelling or duplicating the old owner's queue.
    sqlx::query("UPDATE insights_research_enabled_scope SET enabled=false")
        .execute(db.pool())
        .await
        .unwrap();
    assert_eq!(schedule::tick(db, Some(DOMAIN)).await.unwrap(), 0);
    assert_eq!(owner::automation_tick(db, &mut None).await.unwrap(), 0);
    sqlx::query("UPDATE insights_research_enabled_scope SET enabled=true")
        .execute(db.pool())
        .await
        .unwrap();
    // Invalid member sources and missing parents must fail inside the database.
    for (source, code) in [
        ("gen_random_uuid(),request_ref", "23514"),
        ("absent,absent", "23503"),
    ] {
        let sql=format!("INSERT INTO insights_research_demand(need_ref,source_kind,source_ref,request_ref,component_key)
        SELECT need_ref,'member',{source},'construction' FROM insights_research_demand
        CROSS JOIN (SELECT gen_random_uuid() AS absent) seed WHERE source_kind='member' LIMIT 1");
        let err = sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(db.pool())
            .await
            .unwrap_err();
        assert_eq!(err.as_database_error().unwrap().code().unwrap(), code);
    }

    (first, withdrawer, withdrawn, owner_view)
}
async fn settle_supply(
    db: &Database,
    endpoint: wire::Endpoint,
    adapter: PiAdapter,
    probe_count: usize,
    (withdrawer, withdrawn): (Uuid, Uuid),
    (author, policy): (Uuid, Uuid),
    revoke: bool,
) {
    use std::sync::atomic::Ordering;
    endpoint.hold_response.store(true, Ordering::SeqCst);
    let drain = linggan_intelligence::model_worker_drain::ModelWorkerDrain::new();
    let worker = tokio::spawn(service::run(
        db.clone(),
        "p11-loopback",
        4,
        Arc::new(linggan_intelligence::model_secrets::SyntheticModelSecrets),
        adapter,
        drain.clone(),
    ));
    tokio::time::timeout(Duration::from_secs(60), async {
        while endpoint.requests.lock().unwrap().len() == probe_count {
            assert!(!worker.is_finished());
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("supplier saw exactly one request");
    assert!(
        Viewer::new(db.clone(), withdrawer, None)
            .await
            .unwrap()
            .cancel(withdrawn)
            .await
            .unwrap()
            .is_some()
    );

    if revoke {
        let result = record_policy(
            db,
            &PolicyCommand {
                event_key: "disable-before-reply".into(),
                domain_ref: DOMAIN,
                actor_ref: author,
                previous_policy_ref: Some(policy),
                purpose: "disabled".into(),
                read_enabled: false,
                dispatch_enabled: false,
                reason: "合成用途撤销".into(),
            },
        )
        .await
        .unwrap();
        assert!(matches!(result, WriteOutcome::Accepted(_)));
    }
    endpoint.hold_response.store(false, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(60), async {
        while aggregate(
            db,
            "SELECT count(*) FROM linggan_content_understanding_result",
        )
        .await
            == 0
        {
            assert!(!worker.is_finished());
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    })
    .await
    .expect("loopback provider settled");
    drain.request();
    worker.await.unwrap().unwrap();
    assert_eq!(endpoint.requests.lock().unwrap().len(), probe_count + 1);
    endpoint.finish().await;
}
async fn prove_reuse(db: &Database, profile: Uuid, author: Uuid, first: Uuid, owner_view: &Viewer) {
    let needs:Vec<Value>=sqlx::query_scalar("SELECT jsonb_build_array(question_key,state,reason,detail) FROM insights_research_need WHERE lane='A'").fetch_all(db.pool()).await.unwrap();
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_request WHERE status='fulfilled'"
        )
        .await,
        2,
        "{needs:?}"
    );
    assert_eq!(
        aggregate(db, "SELECT count(*) FROM insights_research_fulfillment").await,
        4
    );
    assert_eq!(
        aggregate(
            db,
            "SELECT count(DISTINCT invocation_ref) FROM insights_research_provenance"
        )
        .await,
        1
    );
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_event WHERE event_kind='rejected'"
        )
        .await,
        0
    );
    assert!(aggregate(db,"SELECT count(*) FROM insights_research_event WHERE actor_ref IS NULL AND change_ref IS NOT NULL").await>0);
    assert!(owner_view.cancel(first).await.unwrap().is_none());
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_fulfillment WHERE basis='shared'"
        )
        .await,
        4
    );
    assert_eq!(aggregate(db,"SELECT count(*) FROM insights_research_fulfillment JOIN insights_research_request USING(request_ref) WHERE status='cancelled'").await,0);
    let ledger = accounting::receipts(db, DOMAIN, "-infinity", "infinity")
        .await
        .unwrap();
    assert_eq!(ledger["totals"]["attempts"], 1);
    assert_eq!(ledger["calls"][0]["usedByRevisions"], 2);
    assert!(ledger["totals"]["settledAmount"].is_null());
    let revisions = aggregate(db, "SELECT count(*) FROM insights_research_revision").await;
    let third = nominate(db, profile, author).await;
    assert_ne!(first, third);
    // The same work and even a real successful producer call are insufficient
    // to claim a *new* paid result for this later nomination.
    let revision: Uuid = sqlx::query_scalar(
        "SELECT revision_ref FROM insights_research_brief_item WHERE profile_ref=$1 AND slot='conclusion'",
    ).bind(profile).fetch_one(db.pool()).await.unwrap();
    let invocation: Uuid =
        serde_json::from_value(ledger["calls"][0]["invocation"].clone()).unwrap();
    for forged in [invocation, Uuid::new_v4()] {
        let attempt = FulfillmentCommand {
            actor_ref: author,
            request_ref: third,
            component_key: "conclusion".into(),
            revision_ref: revision,
            invocation_ref: Some(forged),
            basis: "produced".into(),
        };
        assert_eq!(
            link_fulfillment(db, &attempt).await.unwrap(),
            WriteOutcome::Rejected("invocation_unavailable")
        );
    }
    consume(db).await;
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_request WHERE status='fulfilled'"
        )
        .await,
        3
    );
    assert_eq!(
        aggregate(db, "SELECT count(*) FROM insights_research_revision").await,
        revisions
    );
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM linggan_content_understanding_request"
        )
        .await,
        1
    );

    assert_eq!(aggregate(db,"SELECT count(*) FROM insights_research_fulfillment WHERE basis='existing' AND invocation_ref IS NULL").await,2);
}
async fn check_incremental_changes(db: &Database, profile: Uuid, author: Uuid) {
    fixture::submit_package(db,"comments",json!({"contentExternalId":"dossier-note"}),
        json!({"kind":"comment","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"commentId":"independent","noteId":"dossier-note","text":"口述到第三步，写作业时连第一行都没落笔","authorId":"synthetic-reader"}})).await;
    consume(db).await;
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_need WHERE lane='B' AND state='handed_off'"
        )
        .await,
        1
    );
    dossier::acquired_image_source(db).await;
    consume(db).await;
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_request WHERE status='fulfilled'"
        )
        .await,
        3
    );
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM linggan_content_understanding_request"
        )
        .await,
        1
    );
    // A changed original cannot keep supporting the original claim or a new fulfilment.
    fixture::submit_package_at(db,"content_detail",json!({"contentExternalId":"dossier-note"}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"dossier-note"},
        "payload":{"title":"已替换的标题","bodyText":"文字已经替换。","authorId":"synthetic-author"}}),"2026-12-26T12:00:00Z").await;
    advance(db, None).await.unwrap();
    consume(db).await;
    let next = nominate(db, profile, author).await;
    consume(db).await;
    assert_eq!(
        aggregate(
            db,
            "SELECT count(*) FROM insights_research_request WHERE status='fulfilled'"
        )
        .await,
        3
    );
    assert_eq!(
        sqlx::query_scalar::<_, String>(
            "SELECT status FROM insights_research_request WHERE request_ref=$1"
        )
        .bind(next)
        .fetch_one(db.pool())
        .await
        .unwrap(),
        "pending"
    );
    assert_eq!(
        accounting::receipts(db, DOMAIN, "-infinity", "infinity")
            .await
            .unwrap()["totals"]["attempts"],
        1
    );
}
