//! Real PostgreSQL, the production research loop, and the real adapter against synthetic loopback.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;
#[path = "support/research_method_fixture.rs"]
mod method;
#[path = "support/ai_writing_fixture.rs"]
mod setup;
#[allow(dead_code)]
#[path = "support/ai_writing_endpoint.rs"]
mod wire;

use dossier::{DOMAIN, fixture};
use linggan_intelligence::{
    ai_foundation::{
        TaskKey,
        capability::{Capability, ModelLimits},
        control::BudgetPolicy,
        control_store::ControlScope,
        executor::{ExecutorSession, service},
        provider_store::{
            CapabilitySource, MaterialClass, OutputMode, SaveCapability, save_capability,
        },
        task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    },
    insights::{
        advance,
        discovery::Viewer,
        research::{maintain, read, topics, write::*},
    },
    model_secrets::SyntheticModelSecrets,
    model_worker_drain::ModelWorkerDrain,
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
};
use uuid::Uuid;

const DECISION: &str = "老师把作业发给家长，孩子怎样确认自己看到的是最新版？";
const HOLD: &str = "只用一个共享清单就能让孩子长期不拖作业吗？";
const FIRST_TEXT: &str = "老师把作业发给家长后，把今天的任务抄进孩子可以自己打开的清单。有更正就更新同一条，并注明时间。";
const SECOND_TEXT: &str =
    "老师把作业发给家长后，小朋友先去固定清单找作业，再看更新标记确认老师有没有发更正。";

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK only"]
async fn new_originals_become_proven_topics_with_no_new_and_hold() {
    let db = fixture::proof_database(&format!("insights_a_{}", Uuid::new_v4().simple())).await;
    let member = open_research(&db).await;
    advance(&db, None).await.unwrap();
    let viewer = Viewer::new(db.clone(), member, None).await.unwrap();
    let filter = topics::Search {
        domain_ref: Some(DOMAIN),
        ..Default::default()
    };
    let endpoint = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", endpoint.local_addr().unwrap());
    let wire = tokio::spawn(serve(endpoint));
    let adapter = PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE").unwrap().into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut session = ExecutorSession::acquire(&db, "insights-a-setup", 4)
        .await
        .unwrap();
    let model = setup::prepare_with_actual_probe(&db, &url, &session, &adapter).await;
    let config = configure_work_task(&db, &model, &adapter).await;
    session.request_drain().await.unwrap();
    session.complete_drain().await.unwrap();
    drop(session);

    let preapproval = original(&db, "preapproval", FIRST_TEXT, "2026-08-28T10:00:00Z").await;
    maintain(&db, Some(DOMAIN)).await.unwrap();
    assert_eq!(work_jobs(&db).await, 0);
    approve_new_works(&db, member, config).await;

    let first = original(&db, "first", FIRST_TEXT, "2026-08-28T10:01:00Z").await;
    let filter_first = topics::Search {
        profile_ref: Some(first),
        domain_ref: Some(DOMAIN),
        ..Default::default()
    };
    assert_eq!(
        topics::list(&viewer, &filter_first).await.unwrap()["items"],
        json!([])
    );
    assert_eq!(
        work_jobs(&db).await,
        0,
        "the read path cannot enqueue a paid job"
    );
    maintain(&db, Some(DOMAIN)).await.unwrap();
    assert_eq!(work_jobs(&db).await, 1);
    let claimed_preapproval: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_dispatch_job j
         JOIN insights_note_semantic_profile p ON p.subject_ref=j.work_ref WHERE p.profile_ref=$1)",
    )
    .bind(preapproval)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(!claimed_preapproval);

    let drain = ModelWorkerDrain::new();
    let worker = tokio::spawn(service::run(
        db.clone(),
        "insights-a-loopback",
        4,
        Arc::new(SyntheticModelSecrets),
        adapter,
        drain.clone(),
    ));
    returned(&db, 1).await;
    maintain(&db, Some(DOMAIN)).await.unwrap();

    let (topic_id, held_id) = verify_first(&db, &viewer, &filter, first).await;
    verify_merge_no_new_and_withdrawals(&db, &viewer, &filter, topic_id, held_id).await;

    drain.request();
    worker.await.unwrap().unwrap();
    assert_eq!(
        wire.await.unwrap(),
        3,
        "only the three approved work calls reached loopback"
    );
}

async fn verify_first(
    db: &Database,
    viewer: &Viewer,
    filter: &topics::Search,
    first: Uuid,
) -> (Uuid, Uuid) {
    let list = topics::list(viewer, filter).await.unwrap();
    let items = list["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{list}");
    let ready = items
        .iter()
        .find(|item| item["decision"] == DECISION)
        .unwrap();
    assert_eq!(ready["status"], "candidate");
    assert_eq!(ready["lead_source"], "original");
    let topic_id = serde_json::from_value(ready["topic_ref"].clone()).unwrap();
    let held = items.iter().find(|item| item["decision"] == HOLD).unwrap();
    assert_eq!(held["on_hold"], true);
    let held_id = serde_json::from_value(held["topic_ref"].clone()).unwrap();
    let held = topics::detail(viewer, held_id).await.unwrap();
    assert_eq!(
        held["angles"][0]["next_check"],
        "补同一家庭连续两周的作业记录后再复看。"
    );
    assert_eq!(held["angles"][0]["disposition"], "hold");
    let brief = read::brief(viewer, first, None).await.unwrap();
    assert_eq!(brief["original_task"]["decision"], DECISION);

    let detail = topics::detail(viewer, topic_id).await.unwrap();
    assert_eq!(detail["evidence"][0]["quote"], FIRST_TEXT);
    assert_eq!(detail["angles"][0]["profile_ref"], json!(first));
    reject_forged_task(db, viewer.member, first, &detail).await;
    let method_revisions = count(
        db,
        "SELECT count(*) FROM insights_research_revision WHERE method_version='insights-work-reader-tasks.v1'",
    )
    .await;
    assert_eq!(method_revisions, 2);
    assert_eq!(
        count(
            db,
            "SELECT count(*) FROM insights_research_work_task_check WHERE state='partial'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            db,
            "SELECT count(*) FROM linggan_content_understanding_request"
        )
        .await,
        0,
        "the authorized narrow original-text lane does not trigger L1"
    );
    original(db, "first", FIRST_TEXT, "2026-08-28T10:02:00Z").await;
    maintain(db, Some(DOMAIN)).await.unwrap();
    maintain(db, Some(DOMAIN)).await.unwrap();
    assert_eq!(work_jobs(db).await, 1);
    assert_eq!(
        count(db, "SELECT count(*) FROM insights_research_revision WHERE method_version='insights-work-reader-tasks.v1'").await,
        method_revisions
    );
    (topic_id, held_id)
}

async fn verify_merge_no_new_and_withdrawals(
    db: &Database,
    viewer: &Viewer,
    filter: &topics::Search,
    topic_id: Uuid,
    held_id: Uuid,
) {
    let second = original(db, "second", SECOND_TEXT, "2026-08-28T10:03:00Z").await;
    maintain(db, Some(DOMAIN)).await.unwrap();
    returned(db, 2).await;
    maintain(db, Some(DOMAIN)).await.unwrap();
    let (prompt, frozen_topics): (String, Value) = sqlx::query_as(
        "SELECT d.user_prompt,j.available_topics FROM insights_research_dispatch_job d
         JOIN insights_research_work_task_job j USING(job_ref)
         WHERE d.work_ref=(SELECT subject_ref FROM insights_note_semantic_profile WHERE profile_ref=$1)",
    )
    .bind(second)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(
        frozen_topics
            .as_array()
            .unwrap()
            .iter()
            .any(|topic| topic["topic_ref"] == json!(topic_id))
    );
    assert!(!prompt.contains(&topic_id.to_string()));
    assert!(!prompt.contains(&held_id.to_string()));
    let merged = topics::detail(viewer, topic_id).await.unwrap();
    assert_eq!(merged["angles"].as_array().unwrap().len(), 2);
    assert!(merged["angles"].as_array().unwrap().iter().any(|angle| {
        angle["profile_ref"] == json!(second) && angle["disposition"] == "add_angle"
    }));
    assert_eq!(
        merged["status"], "candidate",
        "two author materials do not constitute reader votes"
    );

    original(
        db,
        "no-new",
        "点赞后私信领取资料包，资料内容并未展示。",
        "2026-08-28T10:04:00Z",
    )
    .await;
    maintain(db, Some(DOMAIN)).await.unwrap();
    returned(db, 3).await;
    maintain(db, Some(DOMAIN)).await.unwrap();
    assert_eq!(
        count(
            db,
            "SELECT count(*) FROM insights_research_work_task_check WHERE state='no_new'"
        )
        .await,
        1
    );
    assert_eq!(
        topics::list(viewer, filter).await.unwrap()["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    original(
        db,
        "first",
        "此处原来的做法已经删去。",
        "2026-08-28T10:05:00Z",
    )
    .await;
    let remaining = topics::detail(viewer, topic_id).await.unwrap();
    assert_eq!(remaining["evidence"][0]["quote"], SECOND_TEXT);
    assert_eq!(remaining["angles"].as_array().unwrap().len(), 1);
    assert!(topics::detail(viewer, held_id).await.is_err());

    fixture::set_usage_role(db, DOMAIN, "insights-a-second", "reference").await;
    assert!(topics::detail(viewer, topic_id).await.is_err());
    assert_eq!(
        topics::list(viewer, filter).await.unwrap()["items"],
        json!([])
    );
}

async fn original(db: &Database, id: &str, text: &str, observed: &str) -> Uuid {
    let id = format!("insights-a-{id}");
    let package = fixture::submit_package_at(
        db,
        "content_detail",
        json!({"contentExternalId":id}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},
            "payload":{"title":"作业发给家长后的当日核对","bodyText":text,"authorId":format!("synthetic-{id}"),
            "likeCount":305,"collectCount":10,"commentCount":17}}),
        observed,
    )
    .await;
    let work = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    dossier::register_research_use(db, work, package).await;
    advance(db, None).await.unwrap();
    sqlx::query_scalar(
        "SELECT p.profile_ref FROM insights_note_semantic_profile p JOIN insights_semantic_evaluation e USING(evaluation_ref)
         WHERE p.domain_ref=$1 AND p.subject_ref=$2 AND p.visible AND e.facts->'channel_a_auto'='true'::jsonb",
    )
    .bind(DOMAIN)
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn open_research(db: &Database) -> Uuid {
    let member = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'insights-a@example.invalid','合成原作编辑','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let policy = record_policy(
        db,
        &PolicyCommand {
            event_key: "insights-a-open".into(),
            domain_ref: DOMAIN,
            actor_ref: member,
            previous_policy_ref: None,
            purpose: "operating".into(),
            read_enabled: true,
            dispatch_enabled: false,
            reason: "隔离合成原作测试".into(),
        },
    )
    .await
    .unwrap();
    assert!(matches!(policy, WriteOutcome::Accepted(_)));
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(DOMAIN).execute(db.pool()).await.unwrap();
    member
}

async fn reject_forged_task(db: &Database, member: Uuid, profile: Uuid, topic: &Value) {
    let evidence = serde_json::from_value(topic["evidence"][0]["evidence_ref"].clone()).unwrap();
    let outcome = accept_revision(
        db,
        &RevisionCommand {
            event_key: "a-reject-manual-schema".into(),
            actor_ref: member,
            profile_ref: profile,
            object_ref: Uuid::new_v4(),
            kind: "task".into(),
            business_key: "original-task:forged".into(),
            previous_revision_ref: None,
            method_version: "insights-work-reader-tasks.v1".into(),
            schema_version: "insights-work-reader-tasks.v1".into(),
            state: "ready".into(),
            reason_code: None,
            payload: json!({
                "origin":"original","reader":"家长","scene":"作业通知","decision":"如何记录更正？",
                "answer_scope":"只记录时间。","disposition":"propose","fragments":[],
                "evidence_refs":[evidence]
            }),
            origin: "computed".into(),
            projection: Some(Projection {
                slot: "task".into(),
                ordinal: 10,
            }),
            dependencies: vec![Dependency {
                fragment_key: "task".into(),
                group_key: "original_text".into(),
                evidence_ref: Some(evidence),
                upstream_revision_ref: None,
                role: "support".into(),
                use_kind: "quote".into(),
            }],
        },
    )
    .await
    .unwrap();
    assert_eq!(
        outcome,
        WriteOutcome::Rejected("invalid_work_task_authority")
    );
}

async fn configure_work_task(
    db: &Database,
    model: &setup::Configured,
    adapter: &PiAdapter,
) -> Uuid {
    let identity: Uuid = sqlx::query_scalar(
        "SELECT identity_ref FROM linggan_model_capability WHERE capability_ref=$1",
    )
    .bind(model.capability)
    .fetch_one(db.pool())
    .await
    .unwrap();
    // This declares our loopback endpoint, not a real provider's thinking capability.
    let capability = save_capability(
        db,
        &SaveCapability {
            command_ref: Uuid::new_v4(),
            identity_ref: identity,
            endpoint_ref: model.endpoint,
            expected_capability_ref: Some(model.capability),
            source: CapabilitySource::Manual,
            source_version: "synthetic-insights-work-high-only-not-provider-qualification".into(),
            probe_invocation_ref: None,
            limits: Capability {
                context_tokens: 32768,
                max_output_tokens: 8192,
                max_timeout_seconds: 60,
                thinking_levels: ["off".into(), "high".into()].into(),
            },
            compat: json!({"maxTokensField":"max_tokens","supportsReasoningEffort":true}),
            thinking_level_map: json!({}),
            output_mode: OutputMode::JsonObject,
            strict_schema: false,
        },
    )
    .await
    .unwrap();
    let task = TaskKey::ContentUnderstandingDeep;
    let skill = method::assign(db, adapter, task, "synthetic-work-reader-proof", None).await;
    let revision =
        sqlx::query_scalar("SELECT revision FROM linggan_ai_task_setting WHERE task_key=$1")
            .bind(task.as_str())
            .fetch_one(db.pool())
            .await
            .unwrap();
    let config = save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: task,
            expected_revision: revision,
            model: Some(ModelSelection {
                model_ref: model.model,
                capability_ref: capability.revision_ref,
                limits: ModelLimits {
                    input_tokens: 12_000,
                    output_tokens: 2_048,
                    timeout_seconds: 30,
                    attempts: 1,
                    thinking_level: "high".into(),
                },
            }),
            skill_version_ref: Some(skill),
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    assert!(config.applied);
    setup::enable(db, ControlScope::Task(task)).await;
    setup::allow(db, model.endpoint, task, MaterialClass::NoteMaterial).await;
    config.task_config_ref
}

async fn approve_new_works(db: &Database, member: Uuid, config: Uuid) {
    let approval: Uuid = sqlx::query_scalar(
        "INSERT INTO insights_research_dispatch_approval(domain_ref,policy_revision,max_new_works,approved_by,
            starts_at,ends_at,max_pico_usd,reason)
         VALUES($1,1,4,$2,clock_timestamp()-interval '1 minute',clock_timestamp()+interval '1 hour',
            1000000000000,'隔离新作回归') RETURNING approval_ref",
    )
    .bind(DOMAIN)
    .bind(member)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let task = sqlx::query(
        "INSERT INTO insights_research_dispatch_task(approval_ref,lane,method,task_key,task_config_ref,
            model_config_ref,connection_version_ref,price_ref,max_call_pico_usd,allow_new)
         SELECT $1,'work_l2','insights-work-reader-tasks.v1',c.task_key,c.task_config_ref,m.config_ref,
            e.connection_version_ref,p.price_ref,100000000000,true
         FROM linggan_ai_task_config c JOIN linggan_model_config m ON m.config_ref=c.model_config_ref
         JOIN linggan_model_entry e USING(model_ref)
         JOIN linggan_ai_connection_endpoint endpoint ON endpoint.version_ref=e.connection_version_ref
         JOIN linggan_model_price p ON p.endpoint_ref=endpoint.endpoint_ref
         WHERE c.task_config_ref=$2",
    )
    .bind(approval)
    .bind(config)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(task.rows_affected(), 1);
}

async fn work_jobs(db: &Database) -> i64 {
    count(
        db,
        "SELECT count(*) FROM insights_research_dispatch_job WHERE lane='work_l2'",
    )
    .await
}

async fn count(db: &Database, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.pool()).await.unwrap()
}

async fn returned(db: &Database, expected: i64) {
    tokio::time::timeout(Duration::from_secs(25), async {
        loop {
            let rows: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT r.state,r.reason FROM insights_research_dispatch_receipt r
                 JOIN insights_research_dispatch_job j USING(job_ref) WHERE j.lane='work_l2'",
            )
            .fetch_all(db.pool())
            .await
            .unwrap();
            assert!(
                rows.iter().all(|(state, _)| state == "returned"),
                "{rows:?}"
            );
            if rows.len() as i64 >= expected {
                return;
            }
            let failed: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT c.state,c.failure_code FROM linggan_ai_batch_item_control c
                 JOIN insights_research_dispatch_job j USING(item_ref)
                 WHERE j.lane='work_l2' AND c.state IN ('failed','skipped','cancelled')",
            )
            .fetch_all(db.pool())
            .await
            .unwrap();
            assert!(failed.is_empty(), "{failed:?}");
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .expect("real executor saved the synthetic loopback receipt");
}

async fn serve(listener: TcpListener) -> usize {
    let mut count = 0;
    loop {
        let (mut socket, _) = listener.accept().await.unwrap();
        let request = wire::read(&mut socket).await;
        let prompt = wire::text(&request, "user");
        let output = if prompt.contains("ai-probe.synthetic.v1") {
            json!({"lingganProbe":"ok"})
        } else {
            count += 1;
            let input: Value = serde_json::from_str(prompt.as_str()).expect("original packet");
            let body = input["original_materials"]
                .as_array()
                .unwrap()
                .iter()
                .find(|material| material["id"] == "body")
                .unwrap()["text"]
                .as_str()
                .unwrap();
            match body {
                FIRST_TEXT => {
                    json!({"outcome":"tasks","reason":"正文展示核对清单及更正的方法。","tasks":[
                        task(DECISION, FIRST_TEXT, "propose", Value::Null, "在清单里给更正标明时间。"),
                        task(HOLD, FIRST_TEXT, "hold", Value::Null, "先约定一个观察期。"),
                    task("家长能核对作业正确率吗？", "每个孩子都能提高正确率。", "propose", Value::Null, "核对正确率。")
                    ]})
                }
                SECOND_TEXT => {
                    let topic = input["available_topics"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .find(|topic| topic["frame"]["decision"] == DECISION)
                        .expect("the existing same-domain task is recalled");
                    let alias = topic["topic_ref"]
                        .as_str()
                        .expect("packet-local topic alias");
                    assert_eq!(alias, "topic_1");
                    assert!(Uuid::parse_str(alias).is_err());
                    assert!(
                        input["prior_text_research"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .all(|entry| {
                                entry.get("key").is_none()
                                    && entry.get("slot").is_some()
                                    && entry.get("text").is_some()
                            })
                    );
                    json!({"outcome":"tasks","reason":"同一决定补另一种核对动作。","tasks":[
                        task("孩子如何知道老师有没有改作业？", SECOND_TEXT, "add_angle", json!(alias), "先自己打开清单，看更正标记。")
                    ]})
                }
                _ => json!({"outcome":"no_new","reason":"正文只有领取资料的口令。","tasks":[]}),
            }
        };
        respond(&mut socket, &output.to_string()).await;
        if count == 3 {
            return count;
        }
    }
}

fn task(decision: &str, quote: &str, disposition: &str, matched: Value, action: &str) -> Value {
    json!({
        "disposition":disposition,"match_id":matched,
        "frame":{"reader":"已经能自行查看作业的小学生及家长","scene":"老师先把作业发给家长",
            "decision":decision,"answer_scope":"只写把原任务与更正集中到孩子能自行核对的地方。"},
        "citations":[{"id":"body","quote":quote}],
        "reason":"正文交代了任务来源与更正发生的位置。","next_action":action,
        "editorial_use":"用同一份清单依次展示原通知和更正位置。",
        "limits":["不承诺减少拖延或提高成绩。"],
        "next_check":(disposition=="hold").then_some("补同一家庭连续两周的作业记录后再复看。")
    })
}

async fn respond(socket: &mut TcpStream, text: &str) {
    let chunk = json!({
        "id":"synthetic-writing","object":"chat.completion.chunk","created":0,
        "model":"synthetic-writing","choices":[{
            "index":0,"delta":{"role":"assistant","content":text},"finish_reason":"stop"
        }],
        "usage":{"prompt_tokens":17,"completion_tokens":9,
            "prompt_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},
            "completion_tokens_details":{"reasoning_tokens":0}}
    });
    let body = format!("data: {chunk}\n\ndata: [DONE]\n\n");
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(header.as_bytes()).await.unwrap();
    socket.write_all(body.as_bytes()).await.unwrap();
    socket.shutdown().await.unwrap();
}
