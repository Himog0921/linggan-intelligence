use super::{Lane, ReceiptState, receipt_in, test_fixture};
use crate::{
    ai_foundation::{
        comment_understanding::{CONTRACT, comment_fixture as source},
        content_endpoint::writing_wire,
        executor::{
            ExecutorError, ExecutorSession, queue, service::execute_insights_research_for_test,
        },
        writing_fixture,
    },
    insights::{
        advance,
        research::{
            accounting, maintain,
            write::{PolicyCommand, WriteOutcome, record_policy},
        },
    },
    model_secrets::SyntheticModelSecrets,
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{io::AsyncWriteExt, net::TcpListener, sync::Notify, task::JoinHandle};
use uuid::Uuid;

const WHEN: &str = "2026-10-01T00:00:00Z";
const FIRST: &str = "dispatch_recovery_first";
const SECOND: &str = "dispatch_recovery_second";
const CAP: i64 = 100_000_000_000;

struct ControlledReply {
    url: String,
    started: Arc<Notify>,
    release: Arc<Notify>,
    task: JoinHandle<()>,
}
impl Drop for ControlledReply {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl ControlledReply {
    async fn start(hold: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let started = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let provider_started = started.clone();
        let provider_release = release.clone();
        let task = tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let request = writing_wire::read(&mut socket).await;
                let user = writing_wire::text(&request, "user");
                if user.contains("ai-probe.synthetic.v1") {
                    writing_wire::respond(&mut socket, r#"{"lingganProbe":"ok"}"#).await;
                    continue;
                }
                provider_started.notify_one();
                if hold {
                    provider_release.notified().await;
                }
                let (_, payload) = user.rsplit_once("\n\n").unwrap();
                let packet: Value = serde_json::from_str(payload).unwrap();
                let targets: Vec<_> = packet["targets"].as_array().unwrap().iter().map(|target| {
                    json!({
                        "targetKey":target["targetKey"],"outcome":"no_signal","reason":"没有足够信息，暂缓",
                        "reasonCode":null,"signals":[]
                    })
                }).collect();
                let reply = json!({"contract":CONTRACT,"newProblems":[],"targets":targets});
                let event = json!({
                    "id":"synthetic-writing","object":"chat.completion.chunk","created":0,"model":"synthetic-writing",
                    "choices":[{"index":0,"delta":{"role":"assistant","content":reply.to_string()},"finish_reason":"stop"}],
                    "usage":{"prompt_tokens":17,"completion_tokens":9,
                              "prompt_tokens_details":{"cached_tokens":0},
                              "completion_tokens_details":{"reasoning_tokens":0}},
                });
                let body = format!("data: {event}\n\ndata: [DONE]\n\n");
                socket.write_all(format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                ).as_bytes()).await.unwrap();
                socket.write_all(body.as_bytes()).await.unwrap();
                socket.shutdown().await.unwrap();
            }
        });
        Self {
            url,
            started,
            release,
            task,
        }
    }
}

struct TestRun {
    db: Database,
    adapter: PiAdapter,
    reply: ControlledReply,
    owner: ExecutorSession,
    member: Uuid,
    approval: Uuid,
}

impl TestRun {
    async fn start(cap: i64, hold_reply: bool) -> Self {
        let (db, _) = source::setup(&format!("p16_dispatch_{}", Uuid::new_v4().simple())).await;
        let member: Uuid = sqlx::query_scalar(
            "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
             VALUES(gen_random_uuid(),'dispatch-gate@example.invalid','隔离管理员','admin','active','fixture',scope_001_now())
             RETURNING member_ref",
        ).fetch_one(db.pool()).await.unwrap();
        assert!(matches!(
            record_policy(
                &db,
                &PolicyCommand {
                    event_key: "dispatch-gate-policy".into(),
                    domain_ref: source::D,
                    actor_ref: member,
                    previous_policy_ref: None,
                    purpose: "operating".into(),
                    read_enabled: true,
                    dispatch_enabled: false,
                    reason: "隔离验证".into(),
                }
            )
            .await
            .unwrap(),
            WriteOutcome::Accepted(_)
        ));
        sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
            .bind(source::D).execute(db.pool()).await.unwrap();
        advance(&db, None).await.unwrap();
        let first =
            source::work_at(&db, FIRST, "作业落笔步骤", "先记录家长的做法。", 1, WHEN).await;
        let second =
            source::work_at(&db, SECOND, "不同的作业观察", "核对题目边界。", 1, WHEN).await;
        advance(&db, None).await.unwrap();
        let reply = ControlledReply::start(hold_reply).await;
        let adapter = PiAdapter::configured_with_test_command(
            std::env::var_os("AI_FOUNDATION_PROOF_NODE")
                .expect("explicit proof Node")
                .into(),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
        );
        let owner = ExecutorSession::acquire(&db, "research-dispatch-proof", 4)
            .await
            .unwrap();
        let model =
            writing_fixture::prepare_with_actual_probe(&db, &reply.url, &owner, &adapter).await;
        test_fixture::configure_comment_lane(&db, &model, Lane::CommentUnit).await;
        let approval = test_fixture::approve(
            &db,
            source::D,
            &[first, second],
            0,
            cap,
            &[(Lane::CommentUnit, CONTRACT)],
        )
        .await;
        seed_comment(&db, FIRST).await;
        Self {
            db,
            adapter,
            reply,
            owner,
            member,
            approval,
        }
    }

    async fn claimed(&self) -> queue::ClaimedItem {
        queue::claim_next(&self.db, self.owner.fence())
            .await
            .unwrap()
            .expect("scoped item")
    }

    async fn stop(&self) {
        sqlx::query(
            "UPDATE insights_research_dispatch_approval SET stopped_at=clock_timestamp(),stopped_by=$1,
              stop_reason='隔离验证停用' WHERE approval_ref=$2",
        ).bind(self.member).bind(self.approval).execute(self.db.pool()).await.unwrap();
    }
}

async fn seed_comment(db: &Database, note: &str) {
    source::comments::comment_with_author(
        db,
        note,
        "reply",
        "我和孩子比较了口述第一行与落笔时的区别。",
        Some("new-reader"),
        WHEN,
    )
    .await;
    advance(db, None).await.unwrap();
    for _ in 0..4 {
        maintain(db, Some(source::D)).await.unwrap();
    }
}

async fn receipt_state(db: &Database, item: &queue::ClaimedItem) -> ReceiptState {
    let job: Uuid =
        sqlx::query_scalar("SELECT job_ref FROM insights_research_dispatch_job WHERE item_ref=$1")
            .bind(item.item_ref)
            .fetch_one(db.pool())
            .await
            .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let receipt = receipt_in(&mut tx, job).await.unwrap().unwrap();
    assert!(receipt.output.is_none());
    tx.commit().await.unwrap();
    receipt.state
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK"]
async fn stops_inflight_publication_but_keeps_the_provider_charge() {
    let run = TestRun::start(CAP, true).await;
    let item = run.claimed().await;
    let (done, ()) = tokio::join!(
        execute_insights_research_for_test(&run.db, &item, &SyntheticModelSecrets, &run.adapter),
        async {
            tokio::time::timeout(Duration::from_secs(10), run.reply.started.notified())
                .await
                .unwrap();
            run.stop().await;
            run.reply.release.notify_one();
        }
    );
    done.unwrap();
    assert_eq!(receipt_state(&run.db, &item).await, ReceiptState::Withheld);
    let trace = accounting::receipts(&run.db, source::D, "-infinity", "infinity")
        .await
        .unwrap();
    assert_eq!(trace["totals"]["attempts"], 1);
    assert_eq!(trace["totals"]["quotePicoUsdTotal"], "26000000");
    assert_eq!(trace["calls"][0]["published"], false);
    assert_eq!(trace["calls"][0]["reasoningSubset"], 0);
    assert!(trace["calls"][0]["cacheWrite"].is_null());
}

async fn settle_late_usage_in_fixture(db: &Database, item: Uuid) {
    let invocation: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_ai_late_usage_receipt(invocation_ref,item_ref,instance_ref,
             lease_generation,input_tokens,output_tokens,cached_input_tokens)
         SELECT invocation_ref,item_ref,instance_ref,lease_generation,17,9,3
         FROM linggan_ai_execution_attempt WHERE item_ref=$1
         RETURNING invocation_ref",
    )
    .bind(item)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let late_state = || async {
        sqlx::query_as::<_, (Option<String>, Option<String>, bool, Option<i64>)>(
            "SELECT c.quote_pico_usd::text,i.cost_pico_usd::text,u.quota_reconciled,u.cached_write_tokens
             FROM insights_research_dispatch_cost c JOIN linggan_model_invocation i USING(invocation_ref)
             JOIN linggan_ai_budget_usage u USING(invocation_ref) WHERE invocation_ref=$1",
        )
        .bind(invocation)
        .fetch_one(db.pool())
        .await
        .unwrap()
    };
    assert_eq!(late_state().await, (None, None, false, None));
    sqlx::query(
        "INSERT INTO linggan_ai_returned_response(invocation_ref,item_ref,publication,response,lease_token)
         VALUES($1,$2,'{}',''::bytea,gen_random_uuid())",
    )
    .bind(invocation)
    .bind(item)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(late_state().await, (None, None, false, None));
    sqlx::query(
        "UPDATE linggan_ai_returned_response
         SET local_state='failed',reconciled_at=scope_001_now() WHERE invocation_ref=$1",
    )
    .bind(invocation)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(
        late_state().await,
        (Some("26000000".into()), None, true, None)
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK"]
async fn recovers_ambiguous_attempt_without_resending_and_pauses_unknown_budget() {
    let TestRun {
        db,
        adapter,
        reply,
        owner,
        ..
    } = TestRun::start(CAP, true).await;
    let item = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    {
        let dispatch =
            execute_insights_research_for_test(&db, &item, &SyntheticModelSecrets, &adapter);
        tokio::pin!(dispatch);
        tokio::select! {
            response = &mut dispatch => panic!("unexpected completion: {response:?}"),
            result = tokio::time::timeout(Duration::from_secs(10),reply.started.notified()) => result.unwrap(),
        };
    }
    // Simulate an interrupted owner after the loopback provider received the request.
    drop(owner);
    let owner = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match ExecutorSession::acquire(&db, "research-dispatch-restart", 4).await {
                Ok(owner) => break owner,
                Err(ExecutorError::Busy) => tokio::time::sleep(Duration::from_millis(20)).await,
                Err(error) => panic!("{error}"),
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(queue::recover_expired(&db, owner.fence()).await.unwrap(), 1);
    assert_eq!(
        receipt_state(&db, &item).await,
        ReceiptState::DispatchUnknown
    );
    seed_comment(&db, SECOND).await;
    let pending = queue::claim_next(&db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    assert_ne!(pending.item_ref, item.item_ref);
    execute_insights_research_for_test(&db, &pending, &SyntheticModelSecrets, &adapter)
        .await
        .unwrap();
    let (state, reason, invocation): (String,String,Option<Uuid>) = sqlx::query_as(
        "SELECT state,wait_reason,invocation_ref FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    ).bind(pending.item_ref).fetch_one(db.pool()).await.unwrap();
    assert_eq!(state, "pending");
    assert_eq!(reason, "research_dispatch_cost_unknown");
    assert!(invocation.is_none());
    let trace = accounting::receipts(&db, source::D, "-infinity", "infinity")
        .await
        .unwrap();
    assert_eq!(trace["totals"]["attempts"], 1);
    assert_eq!(trace["totals"]["quoteUnknown"], 1);
    assert!(trace["totals"]["quotePicoUsdTotal"].is_null());
    settle_late_usage_in_fixture(&db, item.item_ref).await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK"]
async fn reserves_the_next_call_against_the_window_cap() {
    let run = TestRun::start(9_192_000_000, false).await;
    let first = run.claimed().await;
    execute_insights_research_for_test(&run.db, &first, &SyntheticModelSecrets, &run.adapter)
        .await
        .unwrap();
    let quote: String =
        sqlx::query_scalar("SELECT quote_pico_usd::text FROM insights_research_dispatch_cost")
            .fetch_one(run.db.pool())
            .await
            .unwrap();
    assert_eq!(quote, "26000000");
    seed_comment(&run.db, SECOND).await;
    let pending = run.claimed().await;
    execute_insights_research_for_test(&run.db, &pending, &SyntheticModelSecrets, &run.adapter)
        .await
        .unwrap();
    let (reason, invocation): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT wait_reason,invocation_ref FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    )
    .bind(pending.item_ref)
    .fetch_one(run.db.pool())
    .await
    .unwrap();
    assert_eq!(reason, "research_dispatch_budget_exhausted");
    assert!(invocation.is_none());
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK"]
async fn research_dispatch_rejects_a_new_price_with_no_cache_write_rate() {
    let run = TestRun::start(CAP, false).await;
    sqlx::query(
        "INSERT INTO linggan_model_price(price_ref,identity_ref,endpoint_ref,source_kind,source_version,
             input_micro_usd_per_million,output_micro_usd_per_million,cached_read_micro_usd_per_million)
         SELECT gen_random_uuid(),p.identity_ref,p.endpoint_ref,'manual','incomplete-fixture-price',
             p.input_micro_usd_per_million,p.output_micro_usd_per_million,p.cached_read_micro_usd_per_million
         FROM linggan_model_price p JOIN insights_research_dispatch_task t USING(price_ref)
         WHERE t.approval_ref=$1",
    )
    .bind(run.approval)
    .execute(run.db.pool())
    .await
    .unwrap();
    let item = run.claimed().await;
    execute_insights_research_for_test(&run.db, &item, &SyntheticModelSecrets, &run.adapter)
        .await
        .unwrap();
    let (reason, invocation): (String, Option<Uuid>) = sqlx::query_as(
        "SELECT wait_reason,invocation_ref FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    )
    .bind(item.item_ref)
    .fetch_one(run.db.pool())
    .await
    .unwrap();
    assert_eq!(reason, "research_dispatch_binding_changed");
    assert!(invocation.is_none());
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and synthetic loopback SDK"]
async fn retired_automation_cannot_restart_and_only_bound_history_enters_each_lane() {
    let run = TestRun::start(CAP, false).await;
    for command in [
        "INSERT INTO linggan_comment_research_automation(domain_ref,enabled,auto_submit,enabled_from,next_run_at)
         VALUES($1,true,true,clock_timestamp(),clock_timestamp()) ON CONFLICT(domain_ref) DO UPDATE
         SET enabled=true,auto_submit=true,enabled_from=excluded.enabled_from,next_run_at=excluded.next_run_at",
        "INSERT INTO linggan_content_understanding_automation(domain_ref,enabled)
         VALUES($1,true) ON CONFLICT(domain_ref) DO UPDATE SET enabled=true",
        "INSERT INTO linggan_topic_research_automation(domain_ref,enabled)
         VALUES($1,true) ON CONFLICT(domain_ref) DO UPDATE SET enabled=true",
    ] {
        let blocked=sqlx::query(command).bind(source::D).execute(run.db.pool()).await.unwrap_err();
        assert!(blocked.as_database_error().unwrap().constraint().unwrap().ends_with("_automation_retired"));
    }
    run.stop().await;
    let item = run.claimed().await;
    execute_insights_research_for_test(&run.db, &item, &SyntheticModelSecrets, &run.adapter)
        .await
        .unwrap();
    let (state, reason, invocation): (String,String,Option<Uuid>) = sqlx::query_as(
        "SELECT state,failure_code,invocation_ref FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    ).bind(item.item_ref).fetch_one(run.db.pool()).await.unwrap();
    assert_eq!(state, "skipped");
    assert_eq!(reason, "research_dispatch_scope_closed");
    assert!(invocation.is_none());

    let (approval,works): (Uuid,Vec<Uuid>) = sqlx::query_as(
        "INSERT INTO insights_research_dispatch_approval(domain_ref,policy_revision,work_refs,approved_by,
           starts_at,ends_at,max_pico_usd,reason)
         SELECT domain_ref,policy_revision,work_refs,approved_by,starts_at,ends_at,max_pico_usd,'按路径授权'
         FROM insights_research_dispatch_approval WHERE approval_ref=$1 RETURNING approval_ref,work_refs",
    ).bind(run.approval).fetch_one(run.db.pool()).await.unwrap();
    let bind_lane="INSERT INTO insights_research_dispatch_task
         SELECT $2,lane,method,task_key,task_config_ref,model_config_ref,connection_version_ref,price_ref,max_call_pico_usd,$3,$4
         FROM insights_research_dispatch_task WHERE approval_ref=$1";
    for (history, new) in [
        (vec![], false),
        (vec![Uuid::new_v4()], false),
        (works.clone(), true),
    ] {
        let blocked = sqlx::query(bind_lane)
            .bind(run.approval)
            .bind(approval)
            .bind(history)
            .bind(new)
            .execute(run.db.pool())
            .await
            .unwrap_err();
        assert_eq!(
            blocked.as_database_error().unwrap().message(),
            "research_dispatch_lane_scope_required"
        );
    }
    assert_eq!(works.len(), 2);
    sqlx::query(bind_lane)
        .bind(run.approval)
        .bind(approval)
        .bind(&works[..1])
        .bind(false)
        .execute(run.db.pool())
        .await
        .unwrap();
    let admitted: Vec<Uuid> = sqlx::query_scalar(
        "SELECT work_ref FROM insights_research_dispatch_active_scope WHERE approval_ref=$1",
    )
    .bind(approval)
    .fetch_all(run.db.pool())
    .await
    .unwrap();
    assert_eq!(admitted, works[..1]);
}
