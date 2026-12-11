//! The unit flow end to end against an owned PostgreSQL: a synthetic saved L1, the real executor
//! and an owned loopback provider. No real model is called and no credential is read.
//!
//! The provider's reply is decided by what each comment says (see
//! `tests/support/comment_understanding_response.rs`), so each test writes the situation it needs.
#![allow(dead_code)]
use super::{Cancel, Selection, Start, cancel, preview, read_run, read_runs, start};
use crate::{
    ai_foundation::{
        TaskKey,
        capability::ModelLimits,
        content_understanding::topic_tests,
        control::BudgetPolicy,
        control_store::ControlScope,
        executor::ExecutorSession,
        provider_store::{MaterialClass, OutputMode},
        task_config::{ModelSelection, SaveTaskConfig, save_task_config},
    },
    comment_study_source::StudySourceRole,
    pi_adapter::PiAdapter,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use uuid::Uuid;

#[path = "../../../tests/support/ai_writing_fixture.rs"]
mod setup;
#[path = "../../topic_map_research/tests/saved_source_fixture.rs"]
mod support;
#[path = "../../../tests/support/ai_writing_endpoint.rs"]
mod wire;

struct Env {
    db: Database,
    endpoint: wire::Endpoint,
    adapter: PiAdapter,
    task_config: Uuid,
    task_revision: i64,
    probes: usize,
}

async fn environment(name: &str, variant: &'static str) -> Env {
    let (db, l1_model_config) = support::setup(name).await;
    // The saved L1 Cores are synthetic and need their own task configuration; they are made
    // before the comment task is configured so that nothing else touches its revision.
    topic_tests::configure_tasks_for_test(&db, l1_model_config).await;
    let endpoint = wire::Endpoint::variant(variant == "withdrawn_catalog", variant).await;
    let adapter = PiAdapter::configured_with_test_command(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE")
            .expect("runner supplies explicit Node")
            .into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/pi-adapter/src/adapter.mjs"),
    );
    let mut owner = ExecutorSession::acquire(&db, "synthetic-comment-understanding", 4)
        .await
        .unwrap();
    let consolidation = variant.starts_with("consolidation");
    let output_mode = if consolidation { OutputMode::JsonObject } else { OutputMode::PromptOnly };
    let configured = setup::prepare_with_probe_profile(&db, &endpoint.url, &owner, &adapter, output_mode).await;
    owner.request_drain().await.unwrap();
    owner.complete_drain().await.unwrap();
    drop(owner);
    let config = configure_comment_task(
        &db,
        &configured,
        TaskKey::CommentUnderstanding,
        &[MaterialClass::NoteMaterial, MaterialClass::CommentMaterial],
    )
    .await;
    if consolidation {
        configure_comment_task(
            &db,
            &configured,
            TaskKey::CommentProblemConsolidation,
            &[MaterialClass::CommentMaterial],
        )
        .await;
    }
    let probes = endpoint.requests.lock().unwrap().len();
    Env {
        db,
        endpoint,
        adapter,
        task_config: config.task_config_ref,
        task_revision: config.revision,
        probes,
    }
}

async fn configure_comment_task(
    db: &Database,
    configured: &setup::Configured,
    task: TaskKey,
    materials: &[MaterialClass],
) -> crate::ai_foundation::task_config::TaskConfigReceipt {
    let revision: i64 =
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
                model_ref: configured.model,
                capability_ref: configured.capability,
                limits: ModelLimits {
                    input_tokens: 24576,
                    ..configured.limits.clone()
                },
            }),
            skill_version_ref: None,
            material_columns: Default::default(),
            budget: BudgetPolicy::Unlimited,
        },
    )
    .await
    .unwrap();
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(task),
    ] {
        setup::enable(db, scope).await;
    }
    for &material in materials {
        setup::allow(db, configured.endpoint, task, material).await;
    }
    config
}

impl Env {
    /// A work with a saved L1 Core, so its comments can be researched.
    async fn work_with_l1(&self, external_id: &str, l1_model_config: Uuid) -> Uuid {
        let work = support::work(&self.db, external_id, "合成正文：讲孩子做事的习惯。").await;
        topic_tests::seed_core(&self.db, work, l1_model_config, false).await;
        work
    }

    async fn comment(&self, work_external_id: &str, id: &str, text: &str, author: &str) -> Uuid {
        support::comments::comment_with_author(
            &self.db,
            work_external_id,
            id,
            text,
            Some(author),
            "2026-10-14T00:00:00Z",
        )
        .await
    }

    async fn run(&self, selections: &[Selection], rerun: bool) -> (Value, Uuid) {
        let plan = preview(&self.db, support::D, selections, rerun)
            .await
            .unwrap();
        let receipt = start(
            &self.db,
            &Start {
                command_ref: Uuid::new_v4(),
                domain_ref: support::D,
                selections: selections.to_vec(),
                knowledge_cutoff: plan["knowledgeCutoff"].as_str().unwrap().into(),
                expected_plan_hash: plan["planHash"].as_str().unwrap().into(),
                task_config_ref: self.task_config,
                expected_task_revision: self.task_revision,
                rerun,
            },
        )
        .await
        .unwrap();
        (plan, receipt.batch_ref)
    }

    /// Runs the real executor until every unit of the batch has settled.
    async fn settle(&self, batch: Uuid) {
        let drain = crate::model_worker_drain::ModelWorkerDrain::new();
        let running = tokio::spawn(crate::ai_foundation::executor::service::run(
            self.db.clone(),
            "synthetic-comment-understanding-service",
            4,
            Arc::new(crate::model_secrets::SyntheticModelSecrets),
            self.adapter.clone(),
            drain.clone(),
        ));
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let states: Vec<(String, Option<String>)> = sqlx::query_as(
                    "SELECT c.state,c.wait_reason FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1",
                )
                .bind(batch)
                .fetch_all(self.db.pool())
                .await
                .unwrap();
                assert!(states.iter().all(|(_, wait)| wait.is_none()), "executor deferred: {states:?}");
                if states.iter().all(|(state, _)| state != "pending" && state != "running") {
                    break;
                }
                assert!(!running.is_finished(), "executor stopped: {states:?}");
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .expect("the batch did not settle");
        drain.request();
        let _ = running.await;
    }

    /// (comment id, stored result, failure code) of every V2 research.
    async fn results(&self) -> Vec<(String, Option<Value>, Option<String>)> {
        sqlx::query_as(
            "SELECT m.comment_external_id,x.result,x.failure_code FROM linggan_comment_research_request r JOIN linggan_comment_research_result x USING(request_ref) JOIN linggan_material_comment m ON m.material_ref=r.source_ref WHERE r.method_version='comment-understanding.v1' ORDER BY m.comment_external_id",
        )
        .fetch_all(self.db.pool())
        .await
        .unwrap()
    }

    /// label, state, signals, comments, authors, works of every live Problem.
    async fn problems(&self) -> Vec<(String, String, i64, i64, i64, i64)> {
        sqlx::query_as(
            "SELECT label,state,signal_count,comment_count,author_count,work_count FROM linggan_comment_problem_current WHERE domain_ref=$1 ORDER BY label",
        )
        .bind(support::D)
        .fetch_all(self.db.pool())
        .await
        .unwrap()
    }

    /// Requests the provider received for research units, in order.
    fn unit_requests(&self) -> Vec<Value> {
        self.endpoint
            .requests
            .lock()
            .unwrap()
            .iter()
            .skip(self.probes)
            .map(|request| serde_json::from_str(&wire::text(request, "user")).unwrap())
            .collect()
    }
}

fn selection(work: Uuid, source: Uuid) -> Selection {
    Selection {
        work_ref: work,
        source_ref: source,
        observation_role: StudySourceRole::Primary,
    }
}

/// The per-work plan and the left-out list must add up to the plan-wide counts.
fn assert_preview_reconciles(plan: &Value) {
    let groups = plan["groups"].as_array().unwrap();
    let sum = |key: &str| -> i64 { groups.iter().map(|g| g[key].as_i64().unwrap()).sum() };
    assert_eq!(
        sum("selectedCount"),
        plan["selectedCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("researchableCount"),
        plan["researchableCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("unitCount"),
        plan["unitCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("alreadyResearchedCount"),
        plan["alreadyResearchedCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("activeCount"),
        plan["alreadyQueuedCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("dispatchUnresolvedCount"),
        plan["dispatchUnresolvedCount"].as_i64().unwrap(),
        "{plan}"
    );
    assert_eq!(
        sum("waitingL1TargetCount"),
        plan["waitingL1"]["targetCount"].as_i64().unwrap(),
        "{plan}"
    );
    let excluded: i64 = plan["excludedCounts"]
        .as_object()
        .unwrap()
        .values()
        .map(|n| n.as_i64().unwrap())
        .sum();
    assert_eq!(sum("excludedCount"), excluded, "{plan}");
    let mut waiting: Vec<Value> = groups
        .iter()
        .filter(|g| g["waitingL1"] == true)
        .map(|g| g["workRef"].clone())
        .collect();
    waiting.sort_by_key(|v| v.to_string());
    let mut listed = plan["waitingL1"]["workRefs"].as_array().unwrap().clone();
    listed.sort_by_key(|v| v.to_string());
    assert_eq!(waiting, listed, "{plan}");
    for group in groups {
        let parts: i64 = [
            "researchableCount",
            "alreadyResearchedCount",
            "activeCount",
            "dispatchUnresolvedCount",
            "waitingL1TargetCount",
            "excludedCount",
        ]
        .iter()
        .map(|key| group[*key].as_i64().unwrap())
        .sum();
        assert_eq!(parts, group["selectedCount"].as_i64().unwrap(), "{group}");
    }
    // Every selection left out of the plan is listed (up to 200) with exactly one reason.
    let left_out =
        plan["selectedCount"].as_i64().unwrap() - plan["researchableCount"].as_i64().unwrap();
    let targets = plan["excludedTargets"].as_array().unwrap();
    assert_eq!(targets.len() as i64, left_out.min(200), "{plan}");
    assert_eq!(plan["excludedTargetsTruncated"], left_out > 200, "{plan}");
    let count = |reason: &str| targets.iter().filter(|t| t["reason"] == reason).count() as i64;
    if left_out <= 200 {
        assert_eq!(
            count("waiting_l1"),
            plan["waitingL1"]["targetCount"].as_i64().unwrap()
        );
        assert_eq!(
            count("already_queued"),
            plan["alreadyQueuedCount"].as_i64().unwrap()
        );
        assert_eq!(
            count("already_researched"),
            plan["alreadyResearchedCount"].as_i64().unwrap()
        );
        assert_eq!(
            count("dispatch_unresolved"),
            plan["dispatchUnresolvedCount"].as_i64().unwrap()
        );
        for (code, n) in plan["excludedCounts"].as_object().unwrap() {
            assert_eq!(count(code), n.as_i64().unwrap(), "{plan}");
        }
    }
    let text = plan["excludedTargets"].to_string();
    assert!(!text.contains("author"), "{text}");
}

/// What a preview could have written: nothing.
async fn write_footprint(db: &Database) -> Vec<i64> {
    let mut counts = Vec::new();
    for table in [
        "linggan_ai_command",
        "linggan_ai_batch",
        "linggan_comment_research_request",
        "linggan_comment_research_unit",
        "linggan_comment_research_unit_target",
        "linggan_model_invocation",
    ] {
        counts.push(
            sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(format!(
                "SELECT count(*) FROM {table}"
            )))
            .fetch_one(db.pool())
            .await
            .unwrap(),
        );
    }
    counts
}

fn failure_of<'a>(
    results: &'a [(String, Option<Value>, Option<String>)],
    id: &str,
) -> Option<&'a str> {
    results
        .iter()
        .find(|(comment, ..)| comment == id)
        .and_then(|(_, _, f)| f.as_deref())
}

fn result_of<'a>(results: &'a [(String, Option<Value>, Option<String>)], id: &str) -> &'a Value {
    results
        .iter()
        .find(|(comment, ..)| comment == id)
        .and_then(|(_, r, _)| r.as_ref())
        .unwrap_or_else(|| panic!("{id} has no stored result: {results:?}"))
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn topic_queue_prefers_recent_comments_and_reserves_history_slots() {
    use crate::ai_foundation::topic_research_automation::{Change, change};

    let env = environment("topic_comment_priority", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let work = env.work_with_l1("priority-work", l1_config).await;
    let mut selections = Vec::new();
    let mut historical = Vec::new();
    for i in 0..10 {
        let comment = env
            .comment(
                "priority-work",
                &format!("priority-{i}"),
                "我家孩子每天都要提醒才动笔",
                &format!("reader-{i}"),
            )
            .await;
        selections.push(selection(work, comment));
        if i < 3 {
            historical.push(comment);
        }
    }
    // Age only these synthetic first admissions. Research for both groups will finish today.
    let mut tx = env.db.pool().begin().await.unwrap();
    sqlx::query(
        "ALTER TABLE linggan_runtime_capture_package DISABLE TRIGGER linggan_runtime_package_is_append_only",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE linggan_runtime_capture_package SET accepted_at=statement_timestamp()-interval '2 days'
         WHERE package_ref IN (
           SELECT f.first_package_ref FROM linggan_material_comment m
           JOIN linggan_material_comment_first_admission f USING(content_public_ref,comment_external_id)
           WHERE m.material_ref=ANY($1))",
    )
    .bind(&historical)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "ALTER TABLE linggan_runtime_capture_package ENABLE TRIGGER linggan_runtime_package_is_append_only",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let (_, batch) = env.run(&selections, false).await;
    env.settle(batch).await;
    let other_domains = [
        Uuid::from_u128(support::D.as_u128() + 1),
        Uuid::from_u128(support::D.as_u128() + 2),
    ];
    // Give the other fixture domains an equally deep queue. Only the scheduling query
    // is exercised for these copies, so they need no additional provider dispatch.
    sqlx::query(
        "WITH copies AS (
           INSERT INTO linggan_comment_research_request
             (request_ref,command_ref,domain_ref,work_ref,source_ref,observation_role,
              knowledge_cutoff,input_hash,input_fingerprint,task_config_ref,batch_ref,method_version)
           SELECT md5(r.request_ref::text||d.domain_ref::text)::uuid,r.command_ref,d.domain_ref,
                  r.work_ref,r.source_ref,r.observation_role,r.knowledge_cutoff,r.input_hash,
                  r.input_fingerprint,r.task_config_ref,r.batch_ref,r.method_version
           FROM linggan_comment_research_request r CROSS JOIN unnest($1::uuid[]) d(domain_ref)
           WHERE r.batch_ref=$2
           RETURNING request_ref,domain_ref)
         INSERT INTO linggan_comment_research_result(request_ref,invocation_ref,result,failure_code)
         SELECT copies.request_ref,x.invocation_ref,x.result,x.failure_code
         FROM linggan_comment_research_request r JOIN linggan_comment_research_result x USING(request_ref)
         JOIN copies ON copies.request_ref=md5(r.request_ref::text||copies.domain_ref::text)::uuid
         WHERE r.batch_ref=$2",
    )
    .bind(other_domains.as_slice())
    .bind(batch)
    .execute(env.db.pool())
    .await
    .unwrap();

    async fn page(
        db: &Database,
        cursors: &Value,
        last_domain: Option<Uuid>,
    ) -> Vec<(Uuid, Uuid, bool)> {
        sqlx::query_as(include_str!(
            "../topic_research_automation/comment_candidates.sql"
        ))
        .bind(cursors)
        .bind(last_domain)
        .fetch_all(db.pool())
        .await
        .unwrap()
    }

    let mut cursors = json!({});
    let mut last_domain = None;
    let mut first_page = Vec::new();
    for domain in [support::D, other_domains[0], other_domains[1]] {
        change(
            &env.db,
            &Change {
                command_ref: Uuid::new_v4(),
                domain_ref: domain,
                expected_revision: 0,
                enabled: true,
            },
        )
        .await
        .unwrap();
    }
    for domain in [support::D, other_domains[0], other_domains[1]] {
        let ranked = page(&env.db, &cursors, last_domain).await;
        assert!(ranked.iter().all(|(d, _, _)| *d == domain));
        assert_eq!(
            ranked
                .iter()
                .map(|(_, _, recent)| *recent)
                .collect::<Vec<_>>(),
            [true, true, true, false, true, true, true, false, true, false]
        );
        // A scan can now carry more than one source per slot. Simulate a
        // partially consumed scan so the remaining sources lead each lane.
        let consumed = &ranked[..8];
        cursors[domain.to_string()] = json!({"recent": consumed[6].1, "historical": consumed[7].1});
        last_domain = Some(domain);
        if domain == support::D {
            first_page = consumed.to_vec();
        }
    }
    let wrapped = page(&env.db, &cursors, last_domain).await;
    assert!(wrapped.iter().all(|(domain, _, _)| *domain == support::D));
    assert!(
        !first_page.contains(&wrapped[0]),
        "recent cursor advances in the first domain"
    );
    assert!(
        !first_page.contains(&wrapped[3]),
        "historical cursor advances in the first domain"
    );
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn one_call_per_work_places_every_comment_and_the_next_unit_reuses_the_catalog() {
    let env = environment("cu_flow", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let (one, two) = ("work-one", "work-two");
    let w1 = env.work_with_l1(one, l1_config).await;
    let w2 = env.work_with_l1(two, l1_config).await;
    let c1 = env
        .comment(one, "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let c2 = env
        .comment(one, "c2", "我家也是不提醒就不动", "reader-b")
        .await;
    let c3 = env
        .comment(one, "c3", "点合成咨询入口联系助理", "reader-c")
        .await;
    let c4 = env.comment(one, "c4", "写作业特别磨蹭", "reader-d").await;
    let c5 = env.comment(one, "c5", "MISSING 也要提醒", "reader-e").await;
    let c6 = env.comment(one, "c6", "BADEVIDENCE", "reader-f").await;
    let x1 = env
        .comment(two, "x1", "我家孩子也要提醒才写", "reader-g")
        .await;
    let selections: Vec<_> = [
        (w1, c1),
        (w1, c2),
        (w1, c3),
        (w1, c4),
        (w1, c5),
        (w1, c6),
        (w2, x1),
    ]
    .into_iter()
    .map(|(w, c)| selection(w, c))
    .collect();

    let (plan, batch) = env.run(&selections, false).await;
    // Two works make two units, and every unit is one model call; the busier work goes first.
    assert_eq!(plan["researchableCount"], 7, "{plan}");
    assert_eq!(plan["unitCount"], 2);
    assert_eq!(plan["expectedModelCalls"], 2);
    assert_eq!(plan["workCount"], 2);
    assert_eq!(plan["waitingL1"]["targetCount"], 0);
    assert_eq!(plan["units"][0]["workRef"], json!(w1));
    assert_preview_reconciles(&plan);
    assert_eq!(plan["groups"][0]["workRef"], json!(w1), "{plan}");
    assert_eq!(plan["groups"][0]["selectedCount"], 6, "{plan}");
    assert_eq!(plan["groups"][0]["unitCount"], 1, "{plan}");
    assert_eq!(plan["excludedTargets"], json!([]), "{plan}");
    assert_eq!(plan["excludedTargetsTruncated"], false, "{plan}");
    env.settle(batch).await;

    // The comment directory shows V2 research: the state of the latest study and the signal kinds.
    crate::comment_study_catalog::refresh_clean_cache(&env.db, support::D, 200)
        .await
        .unwrap();
    let catalog = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &serde_json::from_value(json!({"domain": support::D, "workRef": w1, "limit": 50})).unwrap(),
    )
    .await
    .unwrap();
    let mut shown: Vec<(String, String, Vec<String>)> = catalog["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["commentKey"]["commentExternalId"]
                    .as_str()
                    .unwrap()
                    .to_owned(),
                item["latestStudy"]["state"].as_str().unwrap().to_owned(),
                item["signalKinds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| k.as_str().unwrap().to_owned())
                    .collect(),
            )
        })
        .collect();
    shown.sort();
    let row = |id: &str, state: &str, kinds: &[&str]| {
        (
            id.to_owned(),
            state.to_owned(),
            kinds.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>(),
        )
    };
    assert_eq!(
        shown,
        [
            row("c1", "succeeded", &["need"]),
            row("c2", "succeeded", &["need"]),
            row("c3", "succeeded", &["promotion"]),
            row("c4", "succeeded", &["problem"]),
            row("c5", "failed", &[]),
            row("c6", "failed", &[]),
        ]
    );
    let promotions = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &serde_json::from_value(json!({
            "domain": support::D,
            "workRef": w1,
            "signalKind": "promotion",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(promotions["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        promotions["items"][0]["commentKey"]["commentExternalId"],
        "c3"
    );
    // The receipt of the run: calls and tokens come from the ledger, targets from their results.
    let run = read_run(&env.db, support::D, batch).await.unwrap();
    assert_eq!(run["usage"]["modelCalls"], 2);
    assert!(run["usage"]["inputTokens"].as_i64().unwrap() > 0, "{run}");
    assert_eq!(
        run["targets"],
        json!([
            {"state":"failed","failureCode":"target_all_signals_invalid","count":1},
            {"state":"failed","failureCode":"target_missing","count":1},
            {"state":"succeeded","failureCode":null,"count":5},
        ])
    );
    assert_eq!(run["units"].as_array().unwrap().len(), 2);
    // Each unit names its work like the directory does and carries what it stored.
    let unit_of = |work: Uuid| {
        run["units"]
            .as_array()
            .unwrap()
            .iter()
            .find(|unit| unit["workRef"] == json!(work))
            .unwrap()
            .clone()
    };
    // Titles of the plan, the run and the directory come from one source.
    let titled = catalog["items"][0]["workTitle"].clone();
    assert!(catalog["items"][0].get("workTitle").is_some(), "{catalog}");
    assert_eq!(unit_of(w1)["workTitle"], titled, "{run}");
    assert_eq!(plan["groups"][0]["workTitle"], titled, "{plan}");
    assert_eq!(
        unit_of(w1)["outcomes"],
        json!({"signals":3,"needsContext":0,"noSignal":1}),
        "{run}"
    );
    assert_eq!(
        unit_of(w2)["outcomes"],
        json!({"signals":1,"needsContext":0,"noSignal":0}),
        "{run}"
    );
    assert!(!run.to_string().contains("reader-"), "{run}");
    assert!(
        read_run(&env.db, Uuid::new_v4(), batch).await.is_err(),
        "another domain cannot read the run"
    );
    // The run list carries the same receipt in summary: scale, unit states and the outcomes
    // stored by completed units. The two failed comments have no outcome.
    let runs = read_runs(&env.db, support::D).await.unwrap();
    let listed = runs["runs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["batchRef"] == json!(batch))
        .unwrap();
    assert_eq!(listed["targetCount"], 7, "{listed}");
    assert_eq!(listed["workCount"], 2, "{listed}");
    assert_eq!(
        listed["unitCounts"],
        json!({"completed":2,"failed":0,"pending":0,"cancelled":0}),
        "{listed}"
    );
    assert_eq!(
        listed["outcomes"],
        json!({"signals":4,"needsContext":0,"noSignal":1}),
        "{listed}"
    );
    let other_domain = read_runs(&env.db, Uuid::new_v4()).await.unwrap();
    assert_eq!(other_domain["runs"], json!([]));

    // The overview splits every eligible comment into exactly one research part.
    let overview = crate::ai_foundation::comment_research_overview::read(&env.db, support::D)
        .await
        .unwrap();
    let parts = &overview["researchBreakdown"];
    let eligible = overview["corpusSummary"]["eligibleCommentCount"]
        .as_i64()
        .unwrap();
    let sum: i64 = ["withResult", "running", "failedWithoutResult", "never"]
        .iter()
        .map(|key| parts[*key].as_i64().unwrap())
        .sum();
    assert_eq!(sum, eligible, "{overview}");
    assert_eq!(parts["withResult"], 5, "{overview}");
    assert_eq!(parts["running"], 0, "{overview}");
    assert_eq!(parts["failedWithoutResult"], 2, "{overview}");
    // Recent signals: at most five, newest accepted first, without commenter IDs.
    let recent = overview["recentSignals"].as_array().unwrap();
    let current = overview["researchSummary"]["currentSignalCount"]
        .as_u64()
        .unwrap() as usize;
    assert_eq!(recent.len(), current.min(5), "{overview}");
    assert!(!recent.is_empty(), "{overview}");
    let times: Vec<&str> = recent
        .iter()
        .map(|item| item["acceptedAt"].as_str().unwrap())
        .collect();
    assert!(times.windows(2).all(|pair| pair[0] >= pair[1]), "{times:?}");
    for item in recent {
        assert!(item["requestRef"].is_string(), "{item}");
        assert!(item["proposition"].is_string(), "{item}");
        assert!(item["kind"].is_string(), "{item}");
        assert!(item["commentKey"]["workRef"].is_string(), "{item}");
        assert!(
            item["commentKey"]["commentExternalId"].is_string(),
            "{item}"
        );
        assert!(item.get("authorExternalId").is_none(), "{item}");
    }
    let recent_text = overview["recentSignals"].to_string();
    for private in ["reader-a", "reader-b", "reader-g"] {
        assert!(!recent_text.contains(private), "{recent_text}");
    }

    // Numbered pages read the same order as the cursor and report the filter's total.
    let page = |extra: Value| {
        let mut value = json!({"domain": support::D, "workRef": w1, "limit": 2});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value::<crate::comment_study_catalog::CommentCatalogQuery>(value).unwrap()
    };
    let first = crate::comment_study_catalog::read_comment_catalog(&env.db, &page(json!({})))
        .await
        .unwrap();
    assert_eq!(first["page"]["totalCount"], 6, "{first}");
    let by_cursor = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &page(json!({"cursor": first["page"]["nextCursor"]})),
    )
    .await
    .unwrap();
    let by_offset = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &page(json!({"offset": 2, "cursor": "ignored-when-an-offset-is-given"})),
    )
    .await
    .unwrap();
    assert_eq!(by_offset["items"], by_cursor["items"]);
    assert_eq!(by_offset["page"]["totalCount"], 6);
    assert_eq!(by_offset["page"]["offset"], 2);
    assert_eq!(by_offset["page"]["hasMore"], true);
    let past_end =
        crate::comment_study_catalog::read_comment_catalog(&env.db, &page(json!({"offset": 6})))
            .await
            .unwrap();
    assert_eq!(past_end["items"], json!([]));
    assert_eq!(past_end["page"]["hasMore"], false);
    assert_eq!(past_end["page"]["totalCount"], 6);
    let requests = env.unit_requests();
    assert_eq!(
        requests.len(),
        2,
        "one provider call per unit, none per comment"
    );
    assert_eq!(requests[0]["targets"].as_array().unwrap().len(), 6);
    assert_eq!(requests[0]["catalog"].as_array().unwrap().len(), 0);
    assert_eq!(requests[1]["targets"].as_array().unwrap().len(), 1);
    // The second unit was read against what the first unit wrote.
    assert_eq!(requests[1]["catalog"].as_array().unwrap().len(), 2);
    assert!(requests[0]["workContext"]["analysisRef"].is_string());
    assert_ne!(
        requests[0]["workContext"]["analysisRef"],
        requests[1]["workContext"]["analysisRef"]
    );
    let sent = requests[0].to_string();
    for private in ["reader-a", "reader-b", "reader-g", "sourceRef", "authorRef"] {
        assert!(!sent.contains(private), "the call carries {private}");
    }

    let results = env.results().await;
    assert_eq!(failure_of(&results, "c5"), Some("target_missing"));
    assert_eq!(
        failure_of(&results, "c6"),
        Some("target_all_signals_invalid")
    );
    assert_eq!(result_of(&results, "c3")["outcome"], "no_signal");
    let first = &result_of(&results, "c1")["signals"][0];
    assert_eq!(first["kind"], "need");
    assert_eq!(first["eligibilityState"], "eligible");
    // The evidence span points at "提醒" in the original text.
    let text = "我家孩子每天都要提醒才动笔";
    let start_at = text.chars().position(|ch| ch == '提').unwrap();
    assert_eq!(
        first["evidenceSpan"],
        json!({"start": start_at, "end": start_at + 2})
    );
    let reminder = result_of(&results, "c1")["signals"][0]["problemRef"].clone();
    assert!(reminder.is_string());
    for id in ["c2", "x1"] {
        assert_eq!(
            result_of(&results, id)["signals"][0]["problemRef"],
            reminder,
            "{id}"
        );
    }
    assert_ne!(
        result_of(&results, "c4")["signals"][0]["problemRef"],
        reminder
    );

    // Two Problems, not three: the second work matched instead of creating a duplicate. Three
    // authors across two works make the reminder need formal.
    assert_eq!(
        env.problems().await,
        [
            (
                "孩子写作业磨蹭".to_owned(),
                "candidate".to_owned(),
                1,
                1,
                1,
                1
            ),
            (
                "孩子需要每天有人提醒".to_owned(),
                "formal".to_owned(),
                3,
                3,
                3,
                2
            ),
        ]
    );
    let dispatched: Vec<(i32,)> = sqlx::query_as("SELECT cardinality(catalog_problem_refs) FROM linggan_comment_research_unit_dispatch d JOIN linggan_comment_research_unit u USING(unit_ref) JOIN linggan_ai_batch_item i ON i.item_ref=u.item_ref JOIN linggan_ai_batch b USING(batch_ref) WHERE b.batch_ref=$1 ORDER BY i.position")
        .bind(batch)
        .fetch_all(env.db.pool())
        .await
        .unwrap();
    assert_eq!(dispatched, [(0,), (2,)]);
    let item: Value = sqlx::query_scalar("SELECT c.output FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1 AND i.position=0")
        .bind(batch)
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    assert_eq!(
        (
            item["acceptedTargets"].clone(),
            item["rejectedTargets"].clone(),
            item["newProblems"].clone()
        ),
        (json!(4), json!(2), json!(2))
    );
    let invocations: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation WHERE task_key='comment_understanding' AND state='succeeded'")
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    assert_eq!(invocations, 2);

    // The invariants that must hold for every stored result, counted independently of the views:
    // every evidence span lies inside its own comment, every signal points at its own source,
    // and no support points at a Problem of another domain.
    let violations: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM linggan_comment_research_result x
           JOIN linggan_comment_research_request r USING(request_ref)
           JOIN linggan_material_comment m ON m.material_ref=r.source_ref
           CROSS JOIN LATERAL jsonb_array_elements(x.result->'signals') s
          WHERE x.result IS NOT NULL AND r.method_version='comment-understanding.v1'
            AND ((s->'evidenceSpan'->>'start')::int<0
              OR (s->'evidenceSpan'->>'end')::int<=(s->'evidenceSpan'->>'start')::int
              OR (s->'evidenceSpan'->>'end')::int>char_length(m.body_text)
              OR s->>'sourceRef'<>r.source_ref::text))
         + (SELECT count(*) FROM linggan_comment_problem_membership mb
           JOIN linggan_comment_problem_definition d ON d.definition_ref=mb.definition_ref
           JOIN linggan_comment_research_request r ON r.request_ref=mb.request_ref
          WHERE d.domain_ref<>r.domain_ref)
         + (SELECT count(*) FROM linggan_comment_problem_current WHERE state='formal' AND author_count<2)",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(violations, 0);

    // The directory filtered by a Problem lists the comments whose current result supports it,
    // across works, with the page total and summary of that filter.
    let reminder_ref: Uuid = serde_json::from_value(reminder.clone()).unwrap();
    let by_problem = |problem: Uuid, extra: Value| {
        let mut value = json!({"domain": support::D, "problemRef": problem, "limit": 50});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let query: crate::comment_study_catalog::CommentCatalogQuery =
            serde_json::from_value(value).unwrap();
        let db = env.db.clone();
        async move {
            crate::comment_study_catalog::read_comment_catalog(&db, &query)
                .await
                .unwrap()
        }
    };
    let ids = |page: &Value| {
        let mut ids: Vec<String> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                item["commentKey"]["commentExternalId"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        ids.sort();
        ids
    };
    let filtered = by_problem(reminder_ref, json!({})).await;
    assert_eq!(ids(&filtered), ["c1", "c2", "x1"], "{filtered}");
    assert_eq!(filtered["page"]["totalCount"], 3, "{filtered}");
    assert_eq!(
        filtered["summary"]["displayableCommentCount"], 3,
        "{filtered}"
    );
    assert_eq!(filtered["summary"]["studiedCommentCount"], 3, "{filtered}");
    let narrowed = by_problem(
        reminder_ref,
        json!({"workRef": w1, "limit": 1, "offset": 1}),
    )
    .await;
    assert_eq!(narrowed["page"]["totalCount"], 2, "{narrowed}");
    assert_eq!(narrowed["items"].as_array().unwrap().len(), 1, "{narrowed}");
    assert_eq!(narrowed["page"]["hasMore"], false, "{narrowed}");
    let summary = crate::comment_study_catalog::read_catalog_summary(
        &env.db,
        &serde_json::from_value(json!({"domain": support::D, "problemRef": reminder_ref})).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(summary["summary"], filtered["summary"], "{summary}");
    let unknown = by_problem(Uuid::new_v4(), json!({})).await;
    assert_eq!(unknown["items"], json!([]), "{unknown}");
    assert_eq!(unknown["page"]["totalCount"], 0, "{unknown}");
    let filtered_cursor =
        by_problem(reminder_ref, json!({"limit": 1})).await["page"]["nextCursor"].clone();
    let other_scope = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &serde_json::from_value(
            json!({"domain": support::D, "limit": 1, "cursor": filtered_cursor}),
        )
        .unwrap(),
    )
    .await;
    assert!(
        other_scope.is_err(),
        "a problem-filtered cursor is not valid without the filter"
    );

    // Each listed problem carries a one-sentence summary built from its definition.
    let listed = super::read_problems(&env.db, support::D).await.unwrap();
    let listed = listed["problems"].as_array().unwrap();
    assert_eq!(listed.len(), 2);
    for problem in listed {
        let summary = problem["summary"].as_str().unwrap();
        assert!(summary.ends_with('。'), "{problem}");
    }

    // Researched comments are not researched again; the two that failed are.
    let again = preview(&env.db, support::D, &selections, false)
        .await
        .unwrap();
    assert_eq!(again["alreadyResearchedCount"], 5);
    assert_eq!(again["researchableCount"], 2);
    assert_eq!(again["unitCount"], 1);
    assert_preview_reconciles(&again);
    let mut researched: Vec<&str> = again["excludedTargets"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["reason"] == "already_researched")
        .map(|t| t["commentExternalId"].as_str().unwrap())
        .collect();
    researched.sort();
    assert_eq!(researched, ["c1", "c2", "c3", "c4", "x1"], "{again}");
    let w2_group = again["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["workRef"] == json!(w2))
        .unwrap();
    assert_eq!(
        (
            w2_group["selectedCount"].clone(),
            w2_group["researchableCount"].clone(),
            w2_group["unitCount"].clone()
        ),
        (json!(1), json!(0), json!(0)),
        "{again}"
    );
    let forced = preview(&env.db, support::D, &selections, true)
        .await
        .unwrap();
    assert_eq!(forced["researchableCount"], 7);
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn a_cut_off_response_fails_every_comment_of_its_unit_and_nothing_else() {
    let env = environment("cu_truncated", "understanding_truncated").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let w = env.work_with_l1("work-one", l1_config).await;
    super::automation::change(
        &env.db,
        &super::automation::Change {
            domain_ref: support::D,
            command_ref: Uuid::new_v4(),
            expected_revision: 0,
            enabled: true,
            auto_submit: Some(true),
            cadence: None,
            interval_minutes: None,
            minute_of_day: 540,
            time_zone: "Asia/Shanghai".into(),
            selection_limit: 16,
        },
    )
    .await
    .unwrap();
    let a = env
        .comment("work-one", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let b = env
        .comment("work-one", "c2", "我家也是不提醒就不动", "reader-b")
        .await;
    let (_, batch) = env.run(&[selection(w, a), selection(w, b)], false).await;
    env.settle(batch).await;
    let results = env.results().await;
    assert_eq!(results.len(), 2);
    assert!(results.iter().all(
        |(_, result, failure)| result.is_none() && failure.as_deref() == Some("unit_truncated")
    ));
    assert!(env.problems().await.is_empty());
    let (state, failure, counts): (String, Option<String>, bool) = sqlx::query_as("SELECT c.state,c.failure_code,c.counts_as_failure FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1")
        .bind(batch)
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    assert_eq!(
        (state.as_str(), failure.as_deref(), counts),
        ("failed", Some("unit_truncated"), true)
    );
    let invocation: Option<String> = sqlx::query_scalar(
        "SELECT failure_code FROM linggan_model_invocation WHERE task_key='comment_understanding'",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(invocation.as_deref(), Some("unit_truncated"));
    // A pending manual request and previously sent failures must all stay out of the new batch.
    let active = env
        .comment(
            "work-one",
            "c3",
            "我们家的孩子也迟迟无法开始写作业",
            "reader-c",
        )
        .await;
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now() WHERE domain_ref=$1")
        .bind(support::D).execute(env.db.pool()).await.unwrap();
    super::automation::generate(&env.db).await.unwrap();
    env.run(&[selection(w, active)], false).await;
    super::automation::tick(&env.db).await.unwrap();
    let status = super::automation::read(&env.db, support::D, None)
        .await
        .unwrap();
    assert_eq!(
        status["selections"][0]["submissionCounts"]["skipped"], 3,
        "{status}"
    );
    assert_eq!(
        status["selections"][0]["submissionReasons"],
        json!(["already_queued", "previous_dispatch"])
    );
    assert_eq!(status["selections"][0]["batchRefs"], json!([]));

    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn an_unusable_response_is_a_unit_failure_and_writes_no_problem() {
    let env = environment("cu_invalid", "understanding_invalid").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let w = env.work_with_l1("work-one", l1_config).await;
    let a = env
        .comment("work-one", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let (_, batch) = env.run(&[selection(w, a)], false).await;
    env.settle(batch).await;
    let results = env.results().await;
    assert_eq!(failure_of(&results, "c1"), Some("unit_output_invalid"));
    assert!(env.problems().await.is_empty());
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL only"]
async fn comments_of_a_work_without_l1_wait_and_are_not_planned() {
    let (db, l1_config) = support::setup("cu_waiting_l1").await;
    let _ = l1_config;
    let work = support::work(&db, "work-one", "合成正文").await;
    let comment = support::comments::comment_with_author(
        &db,
        "work-one",
        "c1",
        "我家孩子每天都要提醒才动笔",
        Some("reader-a"),
        "2026-10-14T00:00:00Z",
    )
    .await;
    let plan = preview(&db, support::D, &[selection(work, comment)], false)
        .await
        .unwrap();
    assert_eq!(plan["researchableCount"], 0);
    assert_eq!(plan["unitCount"], 0);
    assert_eq!(plan["waitingL1"]["targetCount"], 1);
    assert_eq!(plan["waitingL1"]["workRefs"], json!([work]));
    assert_preview_reconciles(&plan);
    assert_eq!(
        plan["excludedTargets"],
        json!([{"workRef": work, "sourceRef": comment, "commentExternalId": "c1", "reason": "waiting_l1"}])
    );
    assert_eq!(plan["groups"][0]["waitingL1"], true, "{plan}");

    // More than 200 left-out selections: the list stops at 200, the counts cover all of them,
    // and the preview writes nothing.
    let mut many = vec![selection(work, comment)];
    many.extend((1..=250).map(|n| selection(work, Uuid::from_u128(n))));
    let before = write_footprint(&db).await;
    let plan = preview(&db, support::D, &many, false).await.unwrap();
    assert_eq!(write_footprint(&db).await, before);
    assert_preview_reconciles(&plan);
    assert_eq!(plan["excludedCounts"]["source_unavailable"], 250, "{plan}");
    assert_eq!(plan["excludedTargets"].as_array().unwrap().len(), 200);
    assert_eq!(plan["excludedTargetsTruncated"], true);
    let unknown = plan["excludedTargets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["reason"] == "source_unavailable")
        .unwrap();
    assert!(unknown["commentExternalId"].is_null(), "{unknown}");
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL only"]
async fn scheduled_selections_are_ordered_bounded_and_do_not_enqueue_models() {
    use super::automation;
    let (db, _) = support::setup("cu_scheduled_selections").await;
    let domain = support::D;
    let work = support::work(&db, "schedule-work", "合成正文").await;
    let before_enabling = support::comments::comment_with_author(
        &db,
        "schedule-work",
        "before-enabling",
        "之前收录的评论有很具体的家庭作业困难",
        Some("reader-old"),
        "2026-10-14T00:00:00Z",
    )
    .await;
    assert_eq!(
        automation::read(&db, domain, None).await.unwrap()["setting"]["enabled"],
        false
    );
    let change = automation::Change {
        command_ref: Uuid::new_v4(),
        domain_ref: domain,
        expected_revision: 0,
        enabled: true,
        auto_submit: None,
        cadence: None,
        interval_minutes: None,
        minute_of_day: 540,
        time_zone: "Asia/Shanghai".into(),
        selection_limit: 1,
    };
    let receipt = automation::change(&db, &change).await.unwrap();
    assert_eq!(receipt["revision"], 1);
    assert_eq!(automation::change(&db, &change).await.unwrap(), receipt);

    let set_due = |seconds: i32| {
        sqlx::query(
            "UPDATE linggan_comment_research_automation
             SET next_run_at=scope_001_now()-make_interval(secs=>$1::int)
             WHERE domain_ref=$2",
        )
        .bind(seconds)
        .bind(domain)
        .execute(db.pool())
    };
    let earlier = support::comments::comment_with_author(
        &db,
        "schedule-work",
        "z-first",
        "我家孩子每天都要提醒才愿意动笔",
        Some("reader-a"),
        "2026-10-14T00:00:00Z",
    )
    .await;
    let later = support::comments::comment_with_author(
        &db,
        "schedule-work",
        "a-second",
        "孩子到了睡前总是想起来没有完成作业",
        Some("reader-b"),
        "2026-10-14T00:00:00Z",
    )
    .await;
    set_due(60).await.unwrap();
    let (first_tick, competing_tick) = tokio::join!(automation::tick(&db), automation::tick(&db));
    first_tick.unwrap();
    competing_tick.unwrap();
    let indexed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT source_ref FROM linggan_comment_clean_cache WHERE source_ref=ANY($1)",
    )
    .bind([before_enabling, earlier, later].as_slice())
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(indexed.len(), 2);
    assert!(!indexed.contains(&before_enabling));
    let rows = automation::read(&db, domain, None).await.unwrap();
    let items = rows["selections"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["targetCount"], 1);
    let first_ref: Uuid = serde_json::from_value(items[0]["selectionRef"].clone()).unwrap();
    let first = automation::read_selection(&db, domain, first_ref)
        .await
        .unwrap();
    assert_eq!(first["selections"][0]["sourceRef"], json!(earlier));
    assert!(matches!(
        automation::read_selection(&db, Uuid::new_v4(), first_ref).await,
        Err(crate::ai_foundation::store::FoundationError::NotFound)
    ));
    let reobserved = support::comments::comment_with_author(
        &db,
        "schedule-work",
        "z-first",
        "我家孩子每天都要提醒才愿意动笔",
        Some("reader-a"),
        "2026-10-15T00:00:00Z",
    )
    .await;
    assert_ne!(earlier, reobserved);
    let first = automation::read_selection(&db, domain, first_ref)
        .await
        .unwrap();
    let source = serde_json::from_value(first["selections"][0]["sourceRef"].clone()).unwrap();
    assert_eq!(source, reobserved);
    let recorded: Uuid = sqlx::query_scalar(
        "SELECT source_ref FROM linggan_comment_research_selection_target WHERE selection_ref=$1",
    )
    .bind(first_ref)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(recorded, earlier);
    let plan = preview(&db, domain, &[selection(work, source)], false)
        .await
        .unwrap();
    assert_eq!(plan["waitingL1"]["targetCount"], 1);

    set_due(30).await.unwrap();
    automation::tick(&db).await.unwrap();
    let rows = automation::read(&db, domain, None).await.unwrap();
    let items = rows["selections"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["targetCount"], 1);
    let second_ref = serde_json::from_value(items[0]["selectionRef"].clone()).unwrap();
    let second = automation::read_selection(&db, domain, second_ref)
        .await
        .unwrap();
    assert_eq!(second["selections"][0]["sourceRef"], json!(later));

    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         VALUES($1,'z-first','synthetic restriction')",
    )
    .bind(work)
    .execute(db.pool())
    .await
    .unwrap();
    let first = automation::read_selection(&db, domain, first_ref)
        .await
        .unwrap();
    assert_eq!(first["selections"], json!([]));
    let off = automation::Change {
        command_ref: Uuid::new_v4(),
        expected_revision: 1,
        enabled: false,
        ..change
    };
    let paused = automation::change(&db, &off).await.unwrap();
    assert_eq!(paused["enabledFrom"], receipt["enabledFrom"]);
    assert!(paused["nextRunAt"].is_null());
    let (batches, calls): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_ai_batch), (SELECT count(*) FROM linggan_model_invocation)",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((batches, calls), (0, 0));
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn downstream_readers_see_v2_research_and_stop_at_a_restricted_comment() {
    let env = environment("cu_readers", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let w = env.work_with_l1("work-one", l1_config).await;
    let c1 = env
        .comment("work-one", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let c2 = env
        .comment("work-one", "c2", "我家也是不提醒就不动", "reader-b")
        .await;
    let c3 = env
        .comment("work-one", "c3", "MISSING 也要提醒", "reader-c")
        .await;
    let (plan, batch) = env
        .run(
            &[selection(w, c1), selection(w, c2), selection(w, c3)],
            false,
        )
        .await;
    env.settle(batch).await;
    let as_of = plan["knowledgeCutoff"].as_str().unwrap().to_owned();
    let later: String = sqlx::query_scalar("SELECT scope_001_now()::text")
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    let _ = as_of;

    // Topic Map reads a research by its stored result, not by the state of a batch item that
    // happens to share the batch: both researched comments appear, the failed one does not.
    use sqlx::Row;
    let mut rows: Vec<String> =
        sqlx::query(include_str!("../../topic_map_research/comment_signals.sql"))
            .bind(support::D)
            .bind(vec![c1, c2, c3])
            .bind(&later)
            .fetch_all(env.db.pool())
            .await
            .unwrap()
            .into_iter()
            .map(|row| row.get("comment_external_id"))
            .collect();
    rows.sort();
    assert_eq!(rows, ["c1", "c2"]);

    let request_of = |comment: Uuid| {
        let db = env.db.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "SELECT request_ref FROM linggan_comment_research_request WHERE source_ref=$1",
            )
            .bind(comment)
            .fetch_one(db.pool())
            .await
            .unwrap()
        }
    };
    let (r1, r2) = (request_of(c1).await, request_of(c2).await);
    let mut tx = env.db.pool().begin().await.unwrap();
    let source = crate::ai_foundation::comment_understanding::current_source_in(&mut tx, r1)
        .await
        .unwrap();
    assert_eq!(
        (
            source.comment_external_id.as_str(),
            source.raw_text.as_str()
        ),
        ("c1", "我家孩子每天都要提醒才动笔")
    );
    assert_eq!(source.work_ref, w);
    let input = crate::ai_foundation::topic_comment_source::load_in(&mut tx, r1)
        .await
        .unwrap();
    assert!(
        input.fragments.iter().any(|f| f.text == "提醒"),
        "the evidence reaches the topic reader"
    );
    tx.rollback().await.unwrap();
    assert_eq!(
        env.problems().await,
        [(
            "孩子需要每天有人提醒".to_owned(),
            "formal".to_owned(),
            2,
            2,
            2,
            1
        )]
    );

    // A restricted comment stops counting at once: the Problem falls back to a candidate, and no
    // reader hands out the withdrawn text.
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'c2','synthetic restriction')")
        .bind(w)
        .execute(env.db.pool())
        .await
        .unwrap();
    assert_eq!(
        env.problems().await,
        [(
            "孩子需要每天有人提醒".to_owned(),
            "candidate".to_owned(),
            1,
            1,
            1,
            1
        )]
    );
    let mut tx = env.db.pool().begin().await.unwrap();
    assert!(
        crate::ai_foundation::comment_understanding::current_source_in(&mut tx, r2)
            .await
            .is_err()
    );
    tx.rollback().await.unwrap();
    let problem: Uuid =
        sqlx::query_scalar("SELECT problem_ref FROM linggan_comment_problem_definition")
            .fetch_one(env.db.pool())
            .await
            .unwrap();
    assert!(
        super::read_problem(&env.db, support::D, problem)
            .await
            .is_ok()
    );
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason) VALUES($1,'c1','synthetic defining source withdrawal')")
        .bind(w).execute(env.db.pool()).await.unwrap();
    assert!(matches!(
        super::read_problem(&env.db, support::D, problem).await,
        Err(crate::ai_foundation::store::FoundationError::NotFound)
    ));
    assert_eq!(
        super::read_problems(&env.db, support::D).await.unwrap()["problems"],
        json!([])
    );
    let mut tx = env.db.pool().begin().await.unwrap();
    assert!(
        super::catalog::read_in(&mut tx, support::D)
            .await
            .unwrap()
            .is_empty()
    );
    tx.rollback().await.unwrap();
    let historical: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_comment_problem_definition WHERE problem_ref=$1)",
    )
    .bind(problem)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert!(historical);
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and an owned loopback provider"]
async fn a_definition_withdrawn_in_flight_withholds_the_full_response() {
    let mut env = environment("cu_withdrawn_catalog", "withdrawn_catalog").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let work = env.work_with_l1("withdraw-catalog-work", l1_config).await;
    let defining = env
        .comment(
            "withdraw-catalog-work",
            "defining",
            "这个计划每天需要提醒",
            "reader-a",
        )
        .await;
    let (_, first) = env.run(&[selection(work, defining)], false).await;
    env.settle(first).await;
    assert_eq!(env.problems().await.len(), 1);

    let other = env
        .comment(
            "withdraw-catalog-work",
            "other",
            "这个步骤需要提醒 GATED",
            "reader-b",
        )
        .await;
    let (_, second) = env.run(&[selection(work, other)], false).await;
    let seen = env.endpoint.seen.take().unwrap();
    let release = env.endpoint.release.take().unwrap();
    let withdraw = async {
        tokio::time::timeout(Duration::from_secs(10), seen)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            env.unit_requests()[1]["catalog"].as_array().unwrap().len(),
            1
        );
        sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
             VALUES($1,'defining','synthetic withdrawal during call')")
            .bind(work).execute(env.db.pool()).await.unwrap();
        release.send(()).unwrap();
    };
    tokio::join!(env.settle(second), withdraw);
    let receipt = read_run(&env.db, support::D, second).await.unwrap();
    assert_eq!(receipt["usage"]["modelCalls"], 1);
    assert!(receipt["usage"]["inputTokens"].as_i64().unwrap() > 0);
    assert_eq!(
        receipt["units"][0]["failureCode"],
        "comment_publication_withheld"
    );
    let results = env.results().await;
    assert_eq!(
        failure_of(&results, "other"),
        Some("comment_publication_withheld")
    );
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "isolated PostgreSQL and an owned loopback provider"]
async fn a_valid_envelope_without_any_target_is_a_failed_unit_with_usage() {
    let env = environment("cu_all_targets_missing", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let work = env.work_with_l1("missing-work", l1_config).await;
    let source = env
        .comment(
            "missing-work",
            "missing",
            "这个计划每天需要提醒 MISSING",
            "reader",
        )
        .await;
    let (_, batch) = env.run(&[selection(work, source)], false).await;
    env.settle(batch).await;
    let receipt = read_run(&env.db, support::D, batch).await.unwrap();
    assert_eq!(receipt["usage"]["modelCalls"], 1);
    assert_eq!(receipt["units"][0]["state"], "failed");
    assert_eq!(receipt["units"][0]["failureCode"], "unit_output_invalid");
    assert_eq!(receipt["targets"][0]["failureCode"], "target_missing");
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn a_cancelled_run_calls_no_provider_and_cancels_every_comment() {
    let env = environment("cu_cancel", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let w = env.work_with_l1("work-one", l1_config).await;
    let a = env
        .comment("work-one", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let b = env
        .comment("work-one", "c2", "我家也是不提醒就不动", "reader-b")
        .await;
    let (_, batch) = env.run(&[selection(w, a), selection(w, b)], false).await;
    let stop = Cancel {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        batch_ref: batch,
    };
    let receipt = cancel(&env.db, &stop).await.unwrap();
    assert_eq!(
        cancel(&env.db, &stop).await.unwrap(),
        receipt,
        "the same command replays"
    );
    let elsewhere = Cancel {
        command_ref: Uuid::new_v4(),
        domain_ref: Uuid::new_v4(),
        ..stop.clone()
    };
    assert!(
        cancel(&env.db, &elsewhere).await.is_err(),
        "another domain cannot cancel the run"
    );
    env.settle(batch).await;
    assert!(
        env.unit_requests().is_empty(),
        "a cancelled run must not reach the provider"
    );
    let run = read_run(&env.db, support::D, batch).await.unwrap();
    assert_eq!(run["cancelRequested"], true);
    assert_eq!(
        run["targets"],
        json!([{"state":"cancelled","failureCode":null,"count":2}])
    );
    assert_eq!(run["usage"]["modelCalls"], 0);
    assert!(env.results().await.is_empty());
    env.endpoint.finish().await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn a_start_is_idempotent_and_refuses_a_plan_that_no_longer_matches() {
    use crate::ai_foundation::store::FoundationError;
    let env = environment("cu_start", "normal").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let w = env.work_with_l1("work-one", l1_config).await;
    let a = env
        .comment("work-one", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    let b = env
        .comment("work-one", "c2", "我家也是不提醒就不动", "reader-b")
        .await;
    let plan = preview(&env.db, support::D, &[selection(w, a)], false)
        .await
        .unwrap();
    let request = Start {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        selections: vec![selection(w, a)],
        knowledge_cutoff: plan["knowledgeCutoff"].as_str().unwrap().into(),
        expected_plan_hash: plan["planHash"].as_str().unwrap().into(),
        task_config_ref: env.task_config,
        expected_task_revision: env.task_revision,
        rerun: false,
    };
    let first = start(&env.db, &request).await.unwrap();
    assert_eq!(
        start(&env.db, &request).await.unwrap(),
        first,
        "the same command replays"
    );
    let requests: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_comment_research_request WHERE method_version='comment-understanding.v1'")
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    assert_eq!(requests, 1, "a replay creates nothing");

    // A different command over a plan whose inputs changed is refused, not run as something else.
    let changed = Start {
        command_ref: Uuid::new_v4(),
        selections: vec![selection(w, a), selection(w, b)],
        ..request.clone()
    };
    assert!(matches!(
        start(&env.db, &changed).await,
        Err(FoundationError::Conflict)
    ));
    // The comment already queued is not planned twice.
    let again = preview(&env.db, support::D, &[selection(w, a)], false)
        .await
        .unwrap();
    assert_eq!(
        (
            again["alreadyQueuedCount"].clone(),
            again["researchableCount"].clone()
        ),
        (json!(1), json!(0))
    );
    let nothing = Start {
        command_ref: Uuid::new_v4(),
        expected_plan_hash: again["planHash"].as_str().unwrap().into(),
        knowledge_cutoff: again["knowledgeCutoff"].as_str().unwrap().into(),
        ..request.clone()
    };
    assert!(matches!(
        start(&env.db, &nothing).await,
        Err(FoundationError::AdmissionDenied(_))
    ));
    // A stale task revision is a conflict too.
    let stale_revision = Start {
        command_ref: Uuid::new_v4(),
        expected_task_revision: env.task_revision + 1,
        ..request
    };
    assert!(start(&env.db, &stale_revision).await.is_err());
    env.endpoint.finish().await;
}

async fn published_work_with_l1(env: &Env, external_id: &str, l1_config: Uuid) -> Uuid {
    let package = support::fixture::submit_package_at(
        &env.db,
        "content_detail",
        json!({"contentExternalId":external_id}),
        json!({
            "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":external_id},
            "payload":{
                "title":"合成作品","bodyText":"合成正文：讲孩子做事的习惯。","authorId":"synthetic-creator",
                "publishedAt":1791849600000_i64,"publishedAtSourceField":"publishTime",
                "publishedAtSourceKind":"platform_epoch","publishedAtPrecision":"second",
                "publishedAtParserVersion":"xhs-detail-time-v2",
            },
        }),
        "2026-10-13T00:00:00Z",
    )
    .await;
    let work: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
         SELECT gen_random_uuid(),content_public_ref,$2,'primary','legacy_domain_migration',$1
         FROM linggan_material_content_detail WHERE package_ref=$1 RETURNING content_public_ref",
    )
    .bind(package)
    .bind(support::D)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    topic_tests::seed_core(&env.db, work, l1_config, false).await;
    work
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn resource_requests_share_one_need_and_bare_keywords_do_not_support_it() {
    let env = environment("cu_resource_requests", "normal").await;
    let l1_config = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let work = env.work_with_l1("resources", l1_config).await;
    let mut selections = Vec::new();
    for index in 0..6 {
        let text = if index < 4 {
            "我也想领学习记录表"
        } else {
            "记录表"
        };
        let comment = env
            .comment(
                "resources",
                &format!("res-{index}"),
                text,
                &format!("reader-{index}"),
            )
            .await;
        selections.push(selection(work, comment));
    }
    for (id, text) in [
        ("legacy", "旧式引流夹具"),
        ("explicit-null", "显式空值夹具"),
    ] {
        let comment = env.comment("resources", id, text, id).await;
        selections.push(selection(work, comment));
    }
    let (_, batch) = env.run(&selections, false).await;
    env.settle(batch).await;
    assert_eq!(
        env.problems().await,
        vec![("获取学习记录表".into(), "formal".into(), 4, 4, 4, 1)]
    );
    crate::comment_study_catalog::refresh_clean_cache(&env.db, support::D, 200)
        .await
        .unwrap();
    let promotions = crate::comment_study_catalog::read_comment_catalog(
        &env.db,
        &serde_json::from_value(json!({
            "domain": support::D,
            "workRef": work,
            "signalKind": "promotion",
        }))
        .unwrap(),
    )
    .await
    .unwrap();
    let promotions = promotions["items"].as_array().unwrap();
    assert_eq!(promotions.len(), 1);
    assert_eq!(promotions[0]["commentKey"]["commentExternalId"], "legacy");
    assert!(
        env.unit_requests()[0]["responseRequirements"]
            .as_str()
            .unwrap()
            .contains("学习记录表")
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and local loopback adapter"]
async fn consolidates_duplicate_candidates_once_and_restores_opportunity_on_revoke() {
    use super::{RevokeRedirect, consolidation_queue, revoke_redirect};
    use crate::opportunity::{
        CommenterDigest, project_comment_mentions_for_domain, refresh_v2_snapshot,
        v2_read::read_detail,
    };

    let env = environment("cu_consolidation", "consolidation").await;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let first = published_work_with_l1(&env, "first-work", l1_config).await;
    let second = published_work_with_l1(&env, "second-work", l1_config).await;
    let reminder = env
        .comment("first-work", "c1", "我的孩子得提醒才开始", "reader-a")
        .await;
    let prodding = env
        .comment("second-work", "c2", "我家孩子要催促才动笔", "reader-b")
        .await;
    let slow = env
        .comment("first-work", "c3", "我家孩子写作业磨蹭", "reader-c")
        .await;
    let (_, research_batch) = env
        .run(
            &[
                selection(first, reminder),
                selection(first, slow),
                selection(second, prodding),
            ],
            false,
        )
        .await;
    let queued = || async {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT batch_ref FROM linggan_comment_problem_consolidation_batch WHERE research_batch_ref=$1 AND registration_no=1",
        )
        .bind(research_batch)
        .fetch_optional(env.db.pool())
        .await
        .unwrap()
    };
    consolidation_queue::tick(&env.db).await.unwrap();
    assert_eq!(
        queued().await,
        None,
        "open research cannot queue consolidation"
    );
    // The worker ticks in the background. Hold this fixture's consolidation switch until
    // the candidate-only state has been checked, regardless of how long the two calls take.
    use crate::ai_foundation::control_store::{Actor, ChangeControl, change_control};
    let scope = ControlScope::Task(TaskKey::CommentProblemConsolidation);
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
        .bind(scope.key())
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    change_control(
        &env.db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope: scope.clone(),
            expected_revision: revision,
            enabled: false,
            reason: "Observe synthetic candidates before their automatic merge".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
    env.settle(research_batch).await;

    let before = env.problems().await;
    assert_eq!(before.len(), 3);
    assert!(
        before
            .iter()
            .all(|(_, state, _, _, authors, _)| state == "candidate" && *authors == 1)
    );
    let digest = CommenterDigest::from_key(vec![7; 32]).unwrap();
    project_comment_mentions_for_domain(&env.db, &digest, support::D)
        .await
        .unwrap();
    refresh_v2_snapshot(&env.db, support::D).await.unwrap();

    setup::enable(&env.db, scope).await;
    consolidation_queue::tick(&env.db).await.unwrap();
    let original = queued().await.expect("one batch for the completed run");
    consolidation_queue::tick(&env.db).await.unwrap();
    assert_eq!(queued().await, Some(original));

    let mut tx = env.db.pool().begin().await.unwrap();
    let revised = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,execution_contract,
             skill_version_ref,material_columns,budget_mode,daily_token_limit,origin,prompt_version_ref)
         SELECT $1,cfg.task_key,cfg.model_config_ref,cfg.execution_contract,cfg.skill_version_ref,
           cfg.material_columns,cfg.budget_mode,cfg.daily_token_limit,'seed',cfg.prompt_version_ref
         FROM linggan_ai_task_config cfg JOIN linggan_ai_batch b USING(task_config_ref)
         WHERE b.batch_ref=$2",
    ).bind(revised).bind(original).execute(&mut *tx).await.unwrap();
    sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key='comment_problem_consolidation'")
        .bind(revised).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_batch_control WHERE batch_ref=$1")
        .bind(original).fetch_one(env.db.pool()).await.unwrap();
    let cancelled = crate::ai_foundation::batch_control::cancel_batch(
        &env.db,
        &crate::ai_foundation::batch_control::CancelBatch {
            command_ref: Uuid::new_v4(),
            batch_ref: original,
            expected_revision: revision,
            reason: "SYNTHETIC replacement with the new configuration".into(),
            replacement_task_config_ref: Some(revised),
        },
    ).await.unwrap();
    assert_eq!(cancelled.state, "cancelled");

    let (first_tick, second_tick) = tokio::join!(consolidation_queue::tick(&env.db), consolidation_queue::tick(&env.db));
    first_tick.unwrap();
    second_tick.unwrap();
    let (consolidation_batch, new_config): (Uuid, Uuid) = sqlx::query_as(
        "SELECT batch_ref,task_config_ref FROM linggan_comment_problem_consolidation_batch
         JOIN linggan_ai_batch USING(batch_ref) WHERE research_batch_ref=$1 AND registration_no=2",
    ).bind(research_batch).fetch_one(env.db.pool()).await.unwrap();
    assert_eq!(new_config, revised);
    assert_eq!(queued().await, Some(original), "the first registration remains readable");
    env.settle(consolidation_batch).await;
    consolidation_queue::tick(&env.db).await.unwrap();
    let count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_comment_problem_consolidation_batch WHERE research_batch_ref=$1",
    ).bind(research_batch).fetch_one(env.db.pool()).await.unwrap();
    assert_eq!(count, 2);
    let requests = env.unit_requests();
    assert_eq!(
        requests.len(),
        3,
        "two research units and one consolidation"
    );
    assert_eq!(requests[2]["contract"], super::CONSOLIDATION_WIRE);
    assert!(requests[2].get("targets").is_none());
    assert!(!requests[2].to_string().contains("reader-"));
    assert_eq!(
        env.problems().await.len(),
        3,
        "a model judgment does not merge"
    );
    let (invocation, receipts, mapped_pairs): (Uuid, Value, i32) = sqlx::query_as(
        "SELECT invocation_ref, invocation.result->'pairReceipts',
          (SELECT count(*)::int FROM jsonb_object_keys(dispatch.pairs))
         FROM linggan_comment_problem_consolidation_dispatch dispatch
         JOIN linggan_model_invocation invocation USING(invocation_ref) WHERE invocation.batch_ref=$1",
    )
    .bind(consolidation_batch)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(mapped_pairs, 3);
    let receipts = receipts.as_array().unwrap();
    for verdict in ["same", "narrower", "different"] {
        let pair = receipts
            .iter()
            .find(|pair| pair["verdict"] == verdict)
            .unwrap();
        assert!(pair["basis"].is_object());
        assert!(pair.get("reason").is_none());
    }
    let pair = |verdict: &str| {
        receipts
            .iter()
            .find(|pair| pair["verdict"] == verdict)
            .unwrap()["pairKey"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let mut approval = super::ApproveConsolidation {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        invocation_ref: invocation,
        pair_key: pair("narrower"),
    };
    assert!(
        super::approve_consolidation(&env.db, &approval)
            .await
            .is_err()
    );
    approval.pair_key = pair("same");
    let approved = super::approve_consolidation(&env.db, &approval)
        .await
        .unwrap();
    assert_eq!(
        approved,
        super::approve_consolidation(&env.db, &approval)
            .await
            .unwrap()
    );
    let winner: Uuid = serde_json::from_value(approved["toProblemRef"].clone()).unwrap();
    let loser: Uuid = serde_json::from_value(approved["fromProblemRef"].clone()).unwrap();
    let redirect: Uuid = serde_json::from_value(approved["redirectRef"].clone()).unwrap();
    let after = env.problems().await;
    assert_eq!(after.len(), 2, "narrower is not merged");
    assert!(
        after
            .iter()
            .any(|(_, state, _, _, authors, works)| state == "formal"
                && *authors == 2
                && *works == 2)
    );
    project_comment_mentions_for_domain(&env.db, &digest, support::D)
        .await
        .unwrap();
    refresh_v2_snapshot(&env.db, support::D).await.unwrap();

    let mention_author_count = async |problem: Uuid| {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(DISTINCT commenter_hash)
             FROM linggan_opportunity_current_comment_mention
             WHERE problem_ref=$1 AND excluded_reason IS NULL",
        )
        .bind(problem)
        .fetch_one(env.db.pool())
        .await
        .unwrap()
    };
    assert_eq!(mention_author_count(winner).await, 2);
    let redirected_detail = read_detail(&env.db, support::D, loser, "current")
        .await
        .unwrap();
    assert_eq!(redirected_detail["problemRef"], json!(winner));
    assert_eq!(redirected_detail["redirectedFrom"], json!(loser));
    // Filtering the directory by the merged-away Problem lists the winner's supporting comments.
    crate::comment_study_catalog::refresh_clean_cache(&env.db, support::D, 200)
        .await
        .unwrap();
    let problem_ids = async |problem: Uuid| {
        let page = crate::comment_study_catalog::read_comment_catalog(
            &env.db,
            &serde_json::from_value(json!({"domain": support::D, "problemRef": problem})).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(
            page["page"]["totalCount"].as_u64().unwrap() as usize,
            page["items"].as_array().unwrap().len(),
            "{page}"
        );
        let mut ids: Vec<String> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                item["commentKey"]["commentExternalId"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        ids.sort();
        ids
    };
    let merged = problem_ids(winner).await;
    assert_eq!(merged.len(), 2, "{merged:?}");
    assert_eq!(problem_ids(loser).await, merged);
    let active_loser_support: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_opportunity_current_comment_mention WHERE problem_ref=$1",
    )
    .bind(loser)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(active_loser_support, 0);
    let revoke = RevokeRedirect {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        redirect_ref: redirect,
    };
    let wrong_domain = RevokeRedirect {
        domain_ref: Uuid::new_v4(),
        ..revoke
    };
    assert!(matches!(
        revoke_redirect(&env.db, &wrong_domain).await,
        Err(crate::ai_foundation::store::FoundationError::NotFound)
    ));
    let winner_source: (Uuid, String) = sqlx::query_as(
        "SELECT source.content_public_ref,source.comment_external_id
         FROM linggan_comment_problem_definition definition
         JOIN linggan_comment_research_request request ON request.request_ref=definition.source_request_ref
         JOIN linggan_material_comment source ON source.material_ref=request.source_ref WHERE definition.problem_ref=$1",
    ).bind(winner).fetch_one(env.db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
                  VALUES($1,$2,'synthetic winner withdrawal')").bind(winner_source.0).bind(&winner_source.1)
        .execute(env.db.pool()).await.unwrap();
    let masked = super::read_problem(&env.db, support::D, loser)
        .await
        .unwrap();
    assert_eq!(masked["label"], "需求来源已撤回");
    assert_eq!(masked["evidence"], json!([]));
    assert_eq!(masked["history"][0]["toLabel"], "需求来源已撤回");
    assert_eq!(masked["history"][0]["redirectRef"], json!(redirect));
    let receipt = revoke_redirect(&env.db, &revoke).await.unwrap();
    assert_eq!(receipt["changed"], true);
    assert_eq!(revoke_redirect(&env.db, &revoke).await.unwrap(), receipt);
    let runs = super::read_runs(&env.db, support::D).await.unwrap();
    assert_eq!(
        runs["consolidations"][0]["pairReviews"][&approval.pair_key],
        "revoked"
    );
    assert!(runs["reviewDefinitions"][winner.to_string()].is_null());
    assert_eq!(runs["reviewDefinitions"][loser.to_string()]["current"], true);
    assert!(
        super::read_problem(&env.db, support::D, loser)
            .await
            .is_ok()
    );
    project_comment_mentions_for_domain(&env.db, &digest, support::D)
        .await
        .unwrap();
    refresh_v2_snapshot(&env.db, support::D).await.unwrap();
    assert_eq!(mention_author_count(loser).await, 1);
    // After the revoke the loser stands alone again as a single-author candidate; the winner's
    // defining source is withdrawn, so its filter reads as an unreadable Problem, and V2 detail
    // only exposes formal problems (no redirect and below formal threshold).
    assert_eq!(problem_ids(loser).await.len(), 1);
    assert!(problem_ids(winner).await.is_empty());
    let restored_problem = super::read_problem(&env.db, support::D, loser)
        .await
        .unwrap();
    assert_ne!(restored_problem["label"], "需求来源已撤回");
    assert!(matches!(
        read_detail(&env.db, support::D, loser, "current").await,
        Err(crate::opportunity::v2_read::ReadError::Problem)
    ));
    sqlx::query(
        "INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
         SELECT source.content_public_ref,source.comment_external_id,'synthetic definition withdrawal'
         FROM linggan_comment_problem_definition definition
         JOIN linggan_comment_research_request request ON request.request_ref=definition.source_request_ref
         JOIN linggan_material_comment source ON source.material_ref=request.source_ref
         WHERE definition.problem_ref=$1",
    )
    .bind(loser).execute(env.db.pool()).await.unwrap();
    project_comment_mentions_for_domain(&env.db, &digest, support::D)
        .await
        .unwrap();
    refresh_v2_snapshot(&env.db, support::D).await.unwrap();
    let withdrawn_loser = super::read_problem(&env.db, support::D, loser)
        .await
        .unwrap();
    assert_eq!(withdrawn_loser["label"], "需求来源已撤回");
    assert!(matches!(
        read_detail(&env.db, support::D, loser, "current").await,
        Err(crate::opportunity::v2_read::ReadError::Problem)
    ));
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL only"]
async fn preview_allows_unknown_work_author_and_excludes_confirmed_creator_voice() {
    let env = environment("cu_v2_author_gate", "normal").await;
    let (known, unknown) = ("known-author-work", "unknown-author-work");
    let work_known = support::work(&env.db, known, "合成正文：家长记录写作业。").await;
    let no_author_package = support::fixture::submit_package_at(
        &env.db,
        "content_detail",
        json!({"contentExternalId":unknown}),
        json!({
            "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":unknown},
            "payload":{"title":"合成作品","bodyText":"合成正文：家长记录写作业。"},
        }),
        "2026-10-13T00:00:00Z",
    )
    .await;
    let work_unknown: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref)
         SELECT gen_random_uuid(),content_public_ref,$2,'primary','legacy_domain_migration',$1
         FROM linggan_material_content_detail WHERE package_ref=$1 RETURNING content_public_ref",
    )
    .bind(no_author_package)
    .bind(support::D)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let creator = env
        .comment(known, "creator", "需要提醒才能动笔", "synthetic-creator")
        .await;
    let unknown_creator = env
        .comment(
            unknown,
            "unknown",
            "孩子需要提醒才能动笔",
            "distinct-reader",
        )
        .await;
    let result = preview(
        &env.db,
        support::D,
        &[
            selection(work_known, creator),
            selection(work_unknown, unknown_creator),
        ],
        false,
    )
    .await
    .unwrap();
    assert_eq!(result["excludedCounts"]["creatorVoice"], 1);
    assert_eq!(result["waitingL1"]["workRefs"], json!([work_unknown]));
    assert_eq!(result["waitingL1"]["targetCount"], 1);
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn scheduled_submission_waits_for_core_respects_pause_and_starts_once() {
    use super::automation;
    let env = environment("cu_auto_submit", "normal").await;
    let db = &env.db;
    let domain = support::D;
    let setting = automation::Change {
        domain_ref: domain,
        command_ref: Uuid::new_v4(),
        expected_revision: 0,
        enabled: true,
        auto_submit: Some(true),
        cadence: None,
        interval_minutes: None,
        minute_of_day: 540,
        time_zone: "Asia/Shanghai".into(),
        selection_limit: 12,
    };
    assert_eq!(
        automation::change(db, &setting).await.unwrap()["autoSubmit"],
        true
    );
    let work = support::work(db, "auto-core", "合成正文：讲孩子做事的习惯。").await;
    env.comment("auto-core", "c1", "我家孩子每天都要提醒才动笔", "reader-a")
        .await;
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now() WHERE domain_ref=$1")
        .bind(domain).execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let status = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        status["selections"][0]["submissionCounts"]["waiting_l1"], 1,
        "{status}"
    );
    let pause = automation::Change {
        command_ref: Uuid::new_v4(),
        expected_revision: 1,
        auto_submit: Some(false),
        ..setting
    };
    automation::change(db, &pause).await.unwrap();
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    topic_tests::seed_core(db, work, l1, false).await;
    sqlx::query("UPDATE linggan_comment_research_selection_target SET next_check_at=scope_001_now() WHERE submission_state='waiting_l1'").execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    assert_eq!(
        automation::read(db, domain, None).await.unwrap()["selections"][0]["batchRefs"],
        json!([])
    );
    let resume = automation::Change {
        command_ref: Uuid::new_v4(),
        expected_revision: 2,
        auto_submit: Some(true),
        cadence: Some(automation::Cadence::Incremental),
        ..pause
    };
    let settings = automation::change(db, &resume).await.unwrap();
    assert_eq!(settings["cadence"], "incremental");
    use crate::ai_foundation::control_store::{Actor, ChangeControl, change_control};
    let scope = ControlScope::Task(TaskKey::CommentUnderstanding);
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
        .bind(scope.key())
        .fetch_one(db.pool())
        .await
        .unwrap();
    change_control(
        db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope: scope.clone(),
            expected_revision: revision,
            enabled: false,
            reason: "Isolated submission gate regression".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
    automation::tick(db).await.unwrap();
    let blocked = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        blocked["selections"][0]["submissionCounts"]["admission_blocked"], 1,
        "{blocked}"
    );
    assert_eq!(blocked["selections"][0]["batchRefs"], json!([]));
    setup::enable(db, scope).await;
    sqlx::query("UPDATE linggan_comment_research_selection_target SET next_check_at=scope_001_now() WHERE submission_state='admission_blocked'")
        .execute(db.pool()).await.unwrap();
    let (first, second) = tokio::join!(automation::tick(db), automation::tick(db));
    first.unwrap();
    second.unwrap();
    let status = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        status["selections"][0]["submissionCounts"]["submitted"], 1,
        "{status}"
    );
    let batches = status["selections"][0]["batchRefs"].as_array().unwrap();
    assert_eq!(batches.len(), 1);
    let batch = serde_json::from_value(batches[0].clone()).unwrap();
    let kind: String = sqlx::query_scalar("SELECT kind FROM linggan_ai_batch WHERE batch_ref=$1")
        .bind(batch)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(kind, "automatic");
    env.settle(batch).await;
    assert_eq!(env.results().await.len(), 1);
    automation::tick(db).await.unwrap();
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_ai_batch WHERE task_key='comment_understanding'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(queued, 1);
}

/// The 2026-11-30 deadlock: a catalog past the full-catalog limit skipped every research unit,
/// and scheduled comments whose unit was skipped were never selected again. They now wait in
/// their selection and are researched once the catalog is back under the limit.
#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn targets_skipped_for_an_oversized_catalog_wait_and_return() {
    use super::{automation, catalog::CATALOG_FULL_MAX};
    let env = environment("cu_catalog_deadlock", "normal").await;
    let db = &env.db;
    let domain = support::D;
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let work = published_work_with_l1(&env, "catalog-work", l1).await;
    let seed = env
        .comment("catalog-work", "c0", "我的孩子得提醒才开始", "reader-a")
        .await;
    let (_, first) = env.run(&[selection(work, seed)], false).await;
    env.settle(first).await;
    assert_eq!(env.problems().await.len(), 1);

    let setting = automation::Change {
        domain_ref: domain,
        command_ref: Uuid::new_v4(),
        expected_revision: 0,
        enabled: true,
        auto_submit: Some(true),
        cadence: None,
        interval_minutes: None,
        minute_of_day: 540,
        time_zone: "Asia/Shanghai".into(),
        selection_limit: 10,
    };
    automation::change(db, &setting).await.unwrap();
    env.comment("catalog-work", "c1", "我家孩子要催促才动笔", "reader-b")
        .await;
    env.comment("catalog-work", "c2", "我家孩子写作业磨蹭", "reader-c")
        .await;
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now() WHERE domain_ref=$1")
        .bind(domain).execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let status = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        status["selections"][0]["submissionCounts"]["submitted"], 2,
        "{status}"
    );
    let skipped_batch: Uuid =
        serde_json::from_value(status["selections"][0]["batchRefs"][0].clone()).unwrap();

    // Other units grow the catalog past the limit before this unit runs: "合成目录N" and a
    // duplicate "合成目录N副本" for each N.
    let fillers = (CATALOG_FULL_MAX / 2 + 10) as i32;
    sqlx::query(
        "INSERT INTO linggan_comment_problem_definition(definition_ref,problem_ref,domain_ref,label,actor,goal,barrier,context,
           source_request_ref,source_signal_ordinal,origin_invocation_ref,created_at)
         SELECT gen_random_uuid(),gen_random_uuid(),d.domain_ref,'合成目录'||n||copy.suffix,NULL,'目标'||n,'障碍'||n,NULL,
           d.source_request_ref,d.source_signal_ordinal,d.origin_invocation_ref,d.created_at+make_interval(secs=>copy.shift+n)
         FROM linggan_comment_problem_definition d,generate_series(1,$1) n,(VALUES('',0),('副本',100000)) copy(suffix,shift)
         WHERE d.domain_ref=$2",
    )
    .bind(fillers)
    .bind(domain)
    .execute(db.pool())
    .await
    .unwrap();
    let oversized = env.problems().await.len();
    assert_eq!(oversized, 1 + 2 * fillers as usize);
    assert!(oversized > CATALOG_FULL_MAX);
    env.settle(skipped_batch).await;
    let skipped: Vec<(String, Option<String>, Option<Uuid>)> = sqlx::query_as(
        "SELECT c.state,c.failure_code,c.invocation_ref FROM linggan_ai_batch_item i
         JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1",
    )
    .bind(skipped_batch)
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(
        skipped,
        [(
            "skipped".to_owned(),
            Some("comment_catalog_too_large".to_owned()),
            None
        )]
    );
    assert_eq!(env.results().await.len(), 1, "the skipped unit wrote no result");

    // The never-attempted targets return to their selection and wait for the catalog.
    automation::tick(db).await.unwrap();
    let waiting = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        waiting["selections"][0]["submissionCounts"],
        json!({"admission_blocked": 2}),
        "{waiting}"
    );
    assert_eq!(
        waiting["selections"][0]["submissionReasons"],
        json!(["comment_catalog_too_large"])
    );
    sqlx::query("UPDATE linggan_comment_research_selection_target SET next_check_at=scope_001_now() WHERE submission_state='admission_blocked'")
        .execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let research_batches = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM linggan_ai_batch WHERE task_key='comment_understanding'",
        )
        .fetch_one(db.pool())
        .await
        .unwrap()
    };
    assert_eq!(
        research_batches().await,
        2,
        "no unit is spent while the catalog is too large"
    );
    let kept: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_comment_research_request WHERE batch_ref=$1",
    )
    .bind(skipped_batch)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(kept, 2, "the skipped attempt stays on record");

    // Bring the catalog back under the limit by merging each duplicate into its original.
    // This fixture stands in for consolidation, which does not run past the limit either.
    let merged = sqlx::query(
        "INSERT INTO linggan_comment_problem_redirect(redirect_ref,from_problem_ref,to_problem_ref,decision_invocation_ref)
         SELECT gen_random_uuid(),copy.problem_ref,original.problem_ref,copy.origin_invocation_ref
         FROM linggan_comment_problem_definition copy
         JOIN linggan_comment_problem_definition original
           ON original.domain_ref=copy.domain_ref AND copy.label=original.label||'副本'
         WHERE copy.domain_ref=$1",
    )
    .bind(domain)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(merged.rows_affected(), fillers as u64);
    assert_eq!(env.problems().await.len(), 1 + fillers as usize);
    assert!(1 + fillers as usize <= CATALOG_FULL_MAX);

    // With the catalog back under the limit the waiting comments are submitted and researched.
    sqlx::query("UPDATE linggan_comment_research_selection_target SET next_check_at=scope_001_now() WHERE submission_state='admission_blocked'")
        .execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let resumed = automation::read(db, domain, None).await.unwrap();
    assert_eq!(
        resumed["selections"][0]["submissionCounts"],
        json!({"submitted": 2}),
        "{resumed}"
    );
    let retry: Uuid =
        serde_json::from_value(resumed["selections"][0]["batchRefs"][0].clone()).unwrap();
    assert_ne!(retry, skipped_batch);
    env.settle(retry).await;
    let results = env.results().await;
    assert_eq!(
        results
            .iter()
            .map(|(id, result, failure)| (id.as_str(), result.is_some(), failure.is_none()))
            .collect::<Vec<_>>(),
        [("c0", true, true), ("c1", true, true), ("c2", true, true)]
    );
    let shown = env.unit_requests().last().unwrap()["catalog"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(shown, 1 + fillers as usize, "merged duplicates are not shown");
}

/// Re-admission is narrow: only a scheduled target whose own submitted unit was skipped with
/// `comment_catalog_too_large` before any model call returns, and only while the schedule is
/// enabled with automatic submission. Item outcomes are written directly; no unit is executed.
#[tokio::test]
#[ignore = "owned isolated PostgreSQL and loopback provider only"]
async fn only_a_scheduled_unattempted_catalog_skip_is_readmitted() {
    use super::automation;
    let env = environment("cu_readmission_scope", "normal").await;
    let db = &env.db;
    let domain = support::D;
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let mut works = Vec::new();
    for name in ["scope-code", "scope-call", "scope-manual", "scope-switch"] {
        works.push(published_work_with_l1(&env, name, l1).await);
    }
    let mut setting = automation::Change {
        domain_ref: domain,
        command_ref: Uuid::new_v4(),
        expected_revision: 0,
        enabled: true,
        auto_submit: Some(true),
        cadence: None,
        interval_minutes: None,
        minute_of_day: 540,
        time_zone: "Asia/Shanghai".into(),
        selection_limit: 10,
    };
    automation::change(db, &setting).await.unwrap();
    let mut sources = Vec::new();
    for (name, id) in [
        ("scope-code", "code"),
        ("scope-call", "call"),
        ("scope-manual", "manual"),
        ("scope-switch", "switch"),
    ] {
        sources.push(env.comment(name, id, "我家孩子要催促才动笔", "reader-a").await);
    }
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now() WHERE domain_ref=$1")
        .bind(domain).execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let target = async |id: &str| -> (String, Option<String>, Option<Uuid>) {
        sqlx::query_as(
            "SELECT submission_state,submission_reason,submitted_batch_ref
             FROM linggan_comment_research_selection_target WHERE comment_external_id=$1",
        )
        .bind(id)
        .fetch_one(db.pool())
        .await
        .unwrap()
    };
    let scheduled = target("code").await.2.expect("submitted together");
    for id in ["call", "manual", "switch"] {
        assert_eq!(target(id).await.2, Some(scheduled));
    }
    let finish = async |batch: Uuid, work: Uuid, state: &str, code: &str, call: Option<Uuid>| {
        let changed = sqlx::query(
            "UPDATE linggan_ai_batch_item_control c SET state=$3,failure_code=$4,invocation_ref=$5,
               usable=false,finished_at=scope_001_now()
             FROM linggan_comment_research_unit u JOIN linggan_ai_batch_item i USING(item_ref)
             WHERE c.item_ref=u.item_ref AND i.batch_ref=$1 AND u.work_ref=$2",
        )
        .bind(batch)
        .bind(work)
        .bind(state)
        .bind(code)
        .bind(call)
        .execute(db.pool())
        .await
        .unwrap();
        assert_eq!(changed.rows_affected(), 1);
    };
    // A skip that is not a catalog skip stays terminal.
    finish(scheduled, works[0], "skipped", "ai_source_unavailable", None).await;
    // A unit that reached the provider is not "never attempted", whatever its code.
    let finished_call: Uuid = sqlx::query_scalar(
        "SELECT invocation_ref FROM linggan_model_invocation WHERE finished_at IS NOT NULL LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    finish(scheduled, works[1], "skipped", "comment_catalog_too_large", Some(finished_call))
        .await;
    // The scheduled unit was cancelled; a later manual batch for the same comment is the one
    // skipped for the catalog, and it is not the target's submission.
    finish(scheduled, works[2], "cancelled", "batch_cancelled", None).await;
    let (_, manual) = env.run(&[selection(works[2], sources[2])], false).await;
    assert_ne!(manual, scheduled);
    finish(manual, works[2], "skipped", "comment_catalog_too_large", None).await;
    // The control: a scheduled, unattempted catalog skip.
    finish(scheduled, works[3], "skipped", "comment_catalog_too_large", None).await;

    let untouched = |state: (String, Option<String>, Option<Uuid>)| {
        assert_eq!(state, ("submitted".to_owned(), None, Some(scheduled)));
    };
    // Paused automatic submission, then a disabled schedule, re-admit nothing.
    for (enabled, auto_submit) in [(true, false), (false, false)] {
        setting.command_ref = Uuid::new_v4();
        setting.expected_revision += 1;
        setting.enabled = enabled;
        setting.auto_submit = Some(auto_submit);
        automation::change(db, &setting).await.unwrap();
        automation::tick(db).await.unwrap();
        for id in ["code", "call", "manual", "switch"] {
            untouched(target(id).await);
        }
    }
    setting.command_ref = Uuid::new_v4();
    setting.expected_revision += 1;
    setting.enabled = true;
    setting.auto_submit = Some(true);
    automation::change(db, &setting).await.unwrap();
    automation::tick(db).await.unwrap();
    for id in ["code", "call", "manual"] {
        untouched(target(id).await);
    }
    // Only the control returned and, with the catalog under the limit, was submitted again.
    let (state, reason, batch) = target("switch").await;
    assert_eq!((state.as_str(), reason), ("submitted", None));
    assert!(batch.is_some_and(|batch| batch != scheduled && batch != manual));
}

mod incremental;
mod vector;
