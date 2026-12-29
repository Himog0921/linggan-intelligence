use super::{packet::Stage, session};
use crate::{
    ai_foundation::{
        comment_understanding::comment_fixture as fixture,
        content_endpoint::writing_wire as wire,
        executor::{
            ExecutorFence, ExecutorSession, queue::claim_next,
            service::execute_insights_research_for_test,
        },
        writing_fixture,
    },
    insights::{
        advance,
        discovery::Viewer,
        research::{
            dispatch::{
                Lane,
                test_fixture::{approve, configure_comment_lane},
            },
            maintain, materials, topics,
            write::{PolicyCommand, WriteOutcome, record_policy},
        },
    },
    model_secrets::SyntheticModelSecrets,
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio::{
    io::AsyncWriteExt,
    net::{TcpListener, TcpStream},
    sync::Notify,
    task::JoinHandle,
};
use uuid::Uuid;

const WORK: &str = "continuous-comment-production";
const INITIAL: &str = "2026-10-01T00:00:00Z";
const LATER: &str = "2026-10-02T00:00:00Z";
const LEAD: &str = "孩子口述了想法，但没写出第一行，我打算用同一道题分别记下口述和落笔。";
const RETRY: &str = "我家写作业时关掉了计时器，孩子才愿意重新读题。";
const NEEDS_CONTEXT: &str = "这一步我还需要先弄清楚具体看的是哪一种题目。";
const REVOKED: &str = "我在交作业前和孩子核对过一次页码。";
const PARENT: &str = "读两遍题目以后还是记不住第一步。";
const LATE: &str = "今天我先请孩子说出题目要找的量。";

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector and the local Pi adapter"]
async fn production_comments_publish_current_materials_topics_and_receipts() {
    let sample = Sample::prepare().await;
    comment(
        &sample.db,
        "contact",
        "我家孩子换成分段核对清单后能独立写完作业了，详情联系 12345678901。",
        "reader-8",
        INITIAL,
    )
    .await;
    sync(&sample.db).await;
    let endpoint = ReplyEndpoint::start().await;
    let (mut owner, adapter, approval) = sample.approve(&endpoint.url).await;
    let fence = owner.fence();
    let checks = async {
        sample
            .check_partial_results(fence, &adapter, &endpoint)
            .await;
        settle_both_stages(&sample.db, fence, &adapter).await;
        assert_eq!(jobs(&sample.db).await, 2, "no retry after subsequent ticks");
        sqlx::query("UPDATE insights_research_dispatch_approval SET stopped_at=clock_timestamp(),stopped_by=$2,stop_reason='重试前明确重新批准' WHERE approval_ref=$1")
            .bind(approval).bind(sample.viewer.member).execute(sample.db.pool()).await.unwrap();
        let approval = approve(
            &sample.db,
            fixture::D,
            &[sample.work],
            0,
            100_000_000_000,
            &[
                (Lane::CommentUnit, Stage::Comment.method()),
                (Lane::CommentDiscovery, Stage::Discovery.method()),
            ],
        )
        .await;
        maintain(&sample.db, Some(fixture::D)).await.unwrap();
        assert_eq!(
            jobs(&sample.db).await,
            3,
            "only known failure may enter a new approval"
        );
        settle_both_stages(&sample.db, fence, &adapter).await;
        assert_eq!(number(&sample.db,"SELECT count(*) FROM insights_comment_b_unit_target WHERE reason='contact_review_required' AND state='withheld'").await,1);
        assert_eq!(number(&sample.db,"SELECT count(*) FROM insights_research_dispatch_job WHERE user_prompt LIKE '%12345678901%'").await,0);
        let topic = sample.check_publication().await;
        sample.check_recapture(topic).await;
        sample.check_context_and_withdrawal(fence, &adapter).await;
        sample.check_stopped_window(fence, &adapter, approval).await;
    };
    tokio::pin!(checks);
    let mut heartbeat = tokio::time::interval(Duration::from_secs(5));
    heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            () = &mut checks => break,
            _ = heartbeat.tick() => owner.heartbeat().await.unwrap(),
        }
    }
    owner.request_drain().await.unwrap();
    owner.complete_drain().await.unwrap();
}

struct Sample {
    db: Database,
    viewer: Viewer,
    work: Uuid,
    profile: Uuid,
}

impl Sample {
    async fn prepare() -> Self {
        let (db, _) = fixture::setup(&format!("continuous_b_{}", Uuid::new_v4().simple())).await;
        advance(&db, None).await.unwrap();
        let member = operating_policy(&db).await;
        let viewer = Viewer::new(db.clone(), member, None).await.unwrap();
        let work = fixture::work_at(
            &db,
            WORK,
            "整理家庭作业时间",
            "原作讨论时间分配。",
            1,
            INITIAL,
        )
        .await;
        advance(&db, None).await.unwrap();
        let profile: Uuid = sqlx::query_scalar(
        "SELECT profile_ref FROM insights_note_semantic_profile WHERE subject_ref=$1 AND domain_ref=$2",
    ).bind(work).bind(fixture::D).fetch_one(db.pool()).await.unwrap();

        comment(&db, "lead", LEAD, "reader-1", INITIAL).await;
        comment(&db, "retry", RETRY, "reader-2", INITIAL).await;
        comment(&db, "needs_context", NEEDS_CONTEXT, "reader-2", INITIAL).await;
        comment(&db, "revoked", REVOKED, "reader-3", INITIAL).await;
        comment(
            &db,
            "creator",
            "这是作者追加的内容。",
            "synthetic-creator",
            INITIAL,
        )
        .await;
        fixture::fixture::submit_package_at(
            &db, "replies", json!({"contentExternalId": WORK}),
            json!({
                "kind":"reply","sourceObject":{"platform":"xhs","type":"content","externalId":WORK},
                "payload":{"commentId":"waiting","noteId":WORK,"text":"我也是！","authorId":"reader-2",
                    "rootCommentId":"parent","replyToCommentId":"parent","replyTargetSource":"platform_comment_id"},
            }), INITIAL,
        ).await;
        sync(&db).await;
        assert_eq!(jobs(&db).await, 0);
        assert_eq!(
            session::export(&db, fixture::D, &[profile])
                .await
                .unwrap()
                .len(),
            4
        );

        Self {
            db,
            viewer,
            work,
            profile,
        }
    }

    async fn approve(&self, url: &str) -> (ExecutorSession, PiAdapter, Uuid) {
        let Self {
            db, work, profile, ..
        } = self;
        let adapter = PiAdapter::configured_with_test_command(
            std::env::var_os("AI_FOUNDATION_PROOF_NODE")
                .expect("explicit proof Node")
                .into(),
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
        );
        let owner = ExecutorSession::acquire(db, "continuous-comment-proof", 4)
            .await
            .unwrap();
        let model = writing_fixture::prepare_with_actual_probe(db, url, &owner, &adapter).await;
        configure_comment_lane(db, &model, Lane::CommentUnit).await;
        configure_comment_lane(db, &model, Lane::CommentDiscovery).await;
        let approval = approve(
            db,
            fixture::D,
            &[*work],
            0,
            100_000_000_000,
            &[
                (Lane::CommentUnit, Stage::Comment.method()),
                (Lane::CommentDiscovery, Stage::Discovery.method()),
            ],
        )
        .await;
        assert!(
            session::export(db, fixture::D, &[*profile])
                .await
                .unwrap()
                .is_empty()
        );
        maintain(db, Some(fixture::D)).await.unwrap();
        maintain(db, Some(fixture::D)).await.unwrap();
        assert_eq!(
            jobs(db).await,
            1,
            "an already queued set is not charged twice"
        );

        (owner, adapter, approval)
    }

    async fn check_partial_results(
        &self,
        fence: ExecutorFence,
        adapter: &PiAdapter,
        endpoint: &ReplyEndpoint,
    ) {
        let Self { db, work, .. } = self;
        let ((), ()) = tokio::join!(execute_one(db, fence, adapter), async {
            tokio::time::timeout(Duration::from_secs(10), endpoint.called.notified())
                .await
                .unwrap();
            restrict(db, *work, "revoked").await;
            endpoint.release.notify_one();
        });
        maintain(db, Some(fixture::D)).await.unwrap();
        assert_eq!(
            states(db, "comment").await,
            vec![
                ("contact".into(), "withheld".into()),
                ("lead".into(), "accepted".into()),
                ("needs_context".into(), "needs_context".into()),
                ("retry".into(), "failed".into()),
                ("revoked".into(), "withheld".into()),
            ]
        );
        assert_eq!(
            jobs(db).await,
            2,
            "only accepted lead discovery, no failed target repack"
        );
    }

    async fn check_publication(&self) -> Uuid {
        let Self {
            db,
            viewer,
            profile,
            ..
        } = self;
        let quote_filter = materials::Search {
            profile_ref: Some(*profile),
            ..Default::default()
        };
        let topic_filter = topics::Search {
            profile_ref: Some(*profile),
            ..Default::default()
        };
        let quotes = materials::list(viewer, &quote_filter).await.unwrap();
        assert!(quotes.to_string().contains(LEAD));
        assert!(quotes.to_string().contains(RETRY));
        assert!(!quotes.to_string().contains(REVOKED));
        let listed = topics::list(viewer, &topic_filter).await.unwrap();
        assert_eq!(listed["items"].as_array().unwrap().len(), 1, "{listed}");
        let topic: Uuid = serde_json::from_value(listed["items"][0]["topic_ref"].clone()).unwrap();
        let detail = topics::detail(viewer, topic).await.unwrap();
        assert!(detail.to_string().contains(LEAD), "{detail}");
        assert_eq!(number(db, "SELECT count(DISTINCT p.invocation_ref) FROM insights_research_provenance p JOIN insights_research_dispatch_receipt r USING(invocation_ref) WHERE r.state='returned'").await, 3);
        assert_eq!(
            number(
                db,
                "SELECT count(*) FROM linggan_content_understanding_saved_core"
            )
            .await,
            0
        );

        topic
    }

    async fn check_recapture(&self, topic: Uuid) {
        let Self { db, viewer, .. } = self;
        let finished = jobs(db).await;
        comment(db, "lead", LEAD, "reader-1", LATER).await;
        sync(db).await;
        assert_eq!(
            jobs(db).await,
            finished,
            "unchanged recapture keeps the old receipt"
        );
        assert!(
            topics::detail(viewer, topic)
                .await
                .unwrap()
                .to_string()
                .contains(LEAD)
        );
    }

    async fn check_context_and_withdrawal(&self, fence: ExecutorFence, adapter: &PiAdapter) {
        let Self {
            db,
            viewer,
            work,
            profile,
        } = self;
        comment(db, "parent", PARENT, "reader-1", LATER).await;
        sync(db).await;
        settle_both_stages(db, fence, adapter).await;
        let contextual_stages: Vec<String> = sqlx::query_scalar(
            "SELECT u.stage FROM insights_comment_b_unit_target t
             JOIN insights_comment_b_unit u USING(unit_ref)
             JOIN insights_research_need n USING(need_ref)
             WHERE n.target_key='waiting' AND u.origin='production' AND t.state='accepted'
               AND t.parent_source_ref IS NOT NULL AND n.detail->>'relation_speaker'='different'
             ORDER BY u.stage",
        )
        .fetch_all(db.pool())
        .await
        .unwrap();
        assert_eq!(contextual_stages, ["comment", "discovery"]);
        assert_eq!(number(db, "SELECT count(DISTINCT payload->>'speaker_key') FROM insights_research_revision WHERE schema_version='insights-reader-material.v1' AND payload->>'target_key' IN ('parent','waiting')").await, 2);

        restrict(db, *work, "lead").await;
        let quote_filter = materials::Search {
            profile_ref: Some(*profile),
            ..Default::default()
        };
        let topic_filter = topics::Search {
            profile_ref: Some(*profile),
            ..Default::default()
        };
        let current = materials::list(viewer, &quote_filter).await.unwrap();
        assert!(!current.to_string().contains(LEAD));
        assert!(current.to_string().contains(RETRY));
        assert!(
            topics::list(viewer, &topic_filter).await.unwrap()["items"]
                .as_array()
                .unwrap()
                .is_empty()
        );
    }

    async fn check_stopped_window(
        &self,
        fence: ExecutorFence,
        adapter: &PiAdapter,
        approval: Uuid,
    ) {
        let Self {
            db,
            viewer,
            profile,
            ..
        } = self;
        let quote_filter = materials::Search {
            profile_ref: Some(*profile),
            ..Default::default()
        };
        comment(db, "late", LATE, "reader-4", LATER).await;
        sync(db).await;
        execute_one(db, fence, adapter).await;
        sqlx::query("UPDATE insights_research_dispatch_approval SET stopped_at=clock_timestamp(),stopped_by=$2,stop_reason='完成本地核验' WHERE approval_ref=$1")
        .bind(approval).bind(viewer.member).execute(db.pool()).await.unwrap();
        let held = jobs(db).await;
        maintain(db, Some(fixture::D)).await.unwrap();
        maintain(db, Some(fixture::D)).await.unwrap();
        assert_eq!(jobs(db).await, held);
        assert!(
            states(db, "comment")
                .await
                .contains(&("late".into(), "withheld".into()))
        );
        assert!(
            !materials::list(viewer, &quote_filter)
                .await
                .unwrap()
                .to_string()
                .contains(LATE)
        );
        assert!(claim_next(db, fence).await.unwrap().is_none());
    }
}

async fn settle_both_stages(db: &Database, fence: ExecutorFence, adapter: &PiAdapter) {
    for _ in 0..2 {
        run_queue(db, fence, adapter).await;
        maintain(db, Some(fixture::D)).await.unwrap();
    }
}

async fn operating_policy(db: &Database) -> Uuid {
    let member: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'comment-dispatch@example.invalid','隔离管理员','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    assert!(matches!(
        record_policy(
            db,
            &PolicyCommand {
                event_key: "continuous-comment-proof".into(),
                actor_ref: member,
                domain_ref: fixture::D,
                previous_policy_ref: None,
                purpose: "operating".into(),
                read_enabled: true,
                dispatch_enabled: false,
                reason: "隔离数据库验收".into(),
            }
        )
        .await
        .unwrap(),
        WriteOutcome::Accepted(_)
    ));
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(fixture::D).execute(db.pool()).await.unwrap();
    member
}

async fn comment(db: &Database, id: &str, text: &str, actor: &str, observed: &str) {
    fixture::comments::comment_with_author(db, WORK, id, text, Some(actor), observed).await;
}

async fn restrict(db: &Database, work: Uuid, id: &str) {
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,$2,'withdrawn')")
        .bind(work).bind(id).execute(db.pool()).await.unwrap();
}

async fn sync(db: &Database) {
    advance(db, None).await.unwrap();
    for _ in 0..4 {
        maintain(db, Some(fixture::D)).await.unwrap();
    }
}

async fn number(db: &Database, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.pool()).await.unwrap()
}

async fn jobs(db: &Database) -> i64 {
    number(db, "SELECT count(*) FROM insights_research_dispatch_job").await
}

async fn states(db: &Database, stage: &str) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT n.target_key,t.state FROM insights_comment_b_unit u
         JOIN insights_comment_b_unit_target t USING(unit_ref) JOIN insights_research_need n USING(need_ref)
         WHERE u.origin='production' AND u.stage=$1 ORDER BY n.target_key,t.state",
    ).bind(stage).fetch_all(db.pool()).await.unwrap()
}

async fn execute_one(db: &Database, fence: ExecutorFence, adapter: &PiAdapter) {
    let item = claim_next(db, fence)
        .await
        .unwrap()
        .expect("production item queued");
    execute_insights_research_for_test(db, &item, &SyntheticModelSecrets, adapter)
        .await
        .unwrap();
}

async fn run_queue(db: &Database, fence: ExecutorFence, adapter: &PiAdapter) {
    for _ in 0..4 {
        let Some(item) = claim_next(db, fence).await.unwrap() else {
            return;
        };
        execute_insights_research_for_test(db, &item, &SyntheticModelSecrets, adapter)
            .await
            .unwrap();
    }
}

struct ReplyEndpoint {
    url: String,
    called: Arc<Notify>,
    release: Arc<Notify>,
    task: JoinHandle<()>,
}

impl Drop for ReplyEndpoint {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl ReplyEndpoint {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let called = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let pause = called.clone();
        let go = release.clone();
        let task = tokio::spawn(async move {
            let mut first = true;
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let request = wire::read(&mut socket).await;
                let prompt = wire::text(&request, "user");
                let output = if prompt.contains("ai-probe.synthetic.v1") {
                    json!({"lingganProbe":"ok"})
                } else {
                    let (_, content) = prompt
                        .rsplit_once("\n\n")
                        .expect("frozen instruction and input");
                    let payload: Value = serde_json::from_str(content).unwrap();
                    if payload["targets"].is_array() {
                        let targets = payload["targets"].as_array().unwrap();
                        assert!(
                            !targets
                                .iter()
                                .any(|target| target["researchText"] == "这是作者追加的内容。")
                        );
                        if first {
                            assert!(
                                targets
                                    .iter()
                                    .any(|target| target["researchText"] == REVOKED)
                            );
                            pause.notify_one();
                            go.notified().await;
                        }
                        let output = comment_output(targets, first);
                        first = false;
                        output
                    } else {
                        discovery_output(payload["materials"].as_array().unwrap())
                    }
                };
                respond(&mut socket, &output).await;
            }
        });
        Self {
            url,
            called,
            release,
            task,
        }
    }
}

fn comment_output(targets: &[Value], omit_retry: bool) -> Value {
    let retry_text = crate::comment_cleaning::clean(RETRY).text;
    let rows: Vec<_> = targets.iter().filter_map(|target| {
        let text = target["researchText"].as_str().unwrap();
        if text == retry_text && omit_retry { return None; }
        if text == NEEDS_CONTEXT {
            assert!(omit_retry, "context-dependent target should wait after model disposition");
            return Some(json!({
                "targetKey":target["targetKey"],"outcome":"needs_context","reason":"需要确认证据中的题目种类。",
                "reasonCode":null,"signals":[],
            }));
        }
        let proposition = if text.starts_with("我也是") {
            assert!(target["parentContext"]["text"].as_str().unwrap().contains("读两遍"));
            "发言人说自己也遇到相似情况，具体尝试有待了解。"
        } else {
            text
        };
        Some(json!({
            "targetKey":target["targetKey"],"outcome":"signals","reason":null,"reasonCode":null,
            "signals":[{"kind":"experience","proposition":proposition,"evidence":text,"problem":null}],
        }))
    }).collect();
    json!({"contract":"comment-understanding.v1","newProblems":[],"targets":rows})
}

fn discovery_output(materials: &[Value]) -> Value {
    let leads: Vec<_> = materials.iter().filter(|material| material["originalText"] == LEAD).map(|material| json!({
        "materialKey":material["materialKey"],"quote":LEAD,
        "task":{"actor":"协助孩子落笔的家长","situation":"能口述思路但没写第一行",
            "decision":"怎样比较口述与书写的卡点","nextAction":"将同一道题的口述与第一行分栏记录",
            "answerBoundary":"记录口述和首次落笔"},
        "editorialUse":"提供口述和落笔的两栏观察表","limits":["还不知道怎样解决后续书写困难"],
    })).collect();
    json!({"observations":leads})
}

async fn respond(socket: &mut TcpStream, output: &Value) {
    let event = json!({
        "id":"synthetic-writing","object":"chat.completion.chunk","created":0,"model":"synthetic-writing",
        "choices":[{"index":0,"delta":{"role":"assistant","content":output.to_string()},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":17,"completion_tokens":9,
            "prompt_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},
            "completion_tokens_details":{"reasoning_tokens":0}},
    });
    let body = format!("data: {event}\n\ndata: [DONE]\n\n");
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len(),
    );
    socket.write_all(header.as_bytes()).await.unwrap();
    socket.write_all(body.as_bytes()).await.unwrap();
    socket.shutdown().await.unwrap();
}

#[path = "production_tests/offline.rs"]
mod offline;
#[path = "production_tests/reuse.rs"]
mod reuse;
