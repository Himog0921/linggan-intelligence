//! G4 against an owned PostgreSQL: definition vectors, vector-paired consolidation (T3) and the
//! recalled catalog of an oversized domain (T1). The local runtime is the deterministic stub
//! `tests/support/wemm_stub.py` behind the real adapter boundary; no model is loaded, no
//! provider is called beyond the loopback fixture, and every text is synthetic.
use super::*;
use crate::ai_foundation::comment_understanding::{
    catalog::CATALOG_FULL_MAX,
    consolidation_queue,
    vector::{self, CATALOG_RECALL_CAP, VectorError},
};
use std::collections::BTreeSet;

fn stub_adapter(model: Option<&str>) -> PiAdapter {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let adapter = PiAdapter::configured_with_test_runtimes(
        std::env::var_os("AI_FOUNDATION_PROOF_NODE")
            .expect("runner supplies explicit Node")
            .into(),
        manifest.join("../../apps/pi-adapter/src/adapter.mjs"),
        std::env::var_os("G4_WEMM_STUB_PYTHON")
            .map(PathBuf::from)
            .unwrap_or_else(|| "/usr/bin/python3".into()),
        manifest.join("tests/support/wemm_stub.py"),
    );
    match model {
        Some(model) => adapter.with_test_wemm_model(model.into()),
        None => adapter,
    }
}

/// Configures `comment_embedding` the way an operator would: no model, a budget, all switches.
async fn enable_embedding(db: &Database, budget: BudgetPolicy) {
    let revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='comment_embedding'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    save_task_config(
        db,
        &SaveTaskConfig {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::CommentEmbedding,
            expected_revision: revision,
            model: None,
            skill_version_ref: None,
            material_columns: Default::default(),
            budget,
        },
    )
    .await
    .unwrap();
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(TaskKey::CommentEmbedding),
    ] {
        setup::enable(db, scope).await;
    }
}

async fn count(db: &Database, sql: &'static str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(db.pool()).await.unwrap()
}

/// Rows that could hold comment text or a comment vector: only definitions have vectors, and
/// the call ledger keeps counts.
async fn assert_no_comment_vector(db: &Database) {
    assert_eq!(
        count(db, "SELECT count(*) FROM linggan_comment_problem_definition_vector v WHERE NOT EXISTS(SELECT 1 FROM linggan_comment_problem_definition d WHERE d.definition_ref=v.definition_ref)").await,
        0
    );
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name::text FROM information_schema.columns
         WHERE table_schema=current_schema() AND table_name IN('linggan_comment_embedding_call','linggan_comment_problem_definition_vector')
         ORDER BY 1",
    )
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert!(
        columns.iter().all(|c| !c.contains("text")
            || c == "text_version"
            || c == "text_sha256"
            || c == "text_count"),
        "{columns:?}"
    );
}

/// Past the full limit: two hundred and ten unrelated synthetic definitions, copied from the
/// domain's one real definition.
async fn grow_catalog_past_the_full_limit(db: &Database) {
    let fillers = (CATALOG_FULL_MAX + 10) as i32;
    sqlx::query(
        "INSERT INTO linggan_comment_problem_definition(definition_ref,problem_ref,domain_ref,label,actor,goal,barrier,context,
           source_request_ref,source_signal_ordinal,origin_invocation_ref,created_at)
         SELECT gen_random_uuid(),gen_random_uuid(),d.domain_ref,'合成目录'||n,NULL,'合成目标'||n,'合成障碍'||n,NULL,
           d.source_request_ref,d.source_signal_ordinal,d.origin_invocation_ref,d.created_at+make_interval(secs=>n)
         FROM linggan_comment_problem_definition d,generate_series(1,$1) n WHERE d.domain_ref=$2",
    )
    .bind(fillers)
    .bind(support::D)
    .execute(db.pool())
    .await
    .unwrap();
}

async fn item_state(db: &Database, batch: Uuid) -> (String, Option<String>, Option<Uuid>) {
    sqlx::query_as(
        "SELECT c.state,c.failure_code,c.invocation_ref FROM linggan_ai_batch_item i
         JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1",
    )
    .bind(batch)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn item_output(db: &Database, batch: Uuid) -> Value {
    sqlx::query_scalar(
        "SELECT c.output FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1",
    )
    .bind(batch)
    .fetch_one(db.pool())
    .await
    .unwrap()
}

async fn pause(db: &Database, scope: &ControlScope) {
    use crate::ai_foundation::control_store::{Actor, ChangeControl, change_control};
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
            reason: "Hold the synthetic step until the fixture has checked its state".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
}

/// Dry run counts only and writes nothing; apply is refused while the gate is closed, then
/// computes every missing vector once. A fourth definition the runtime refuses ("REJECTME")
/// fails its whole batch: the batch is split, the other three are kept and the refused one is
/// recorded, so it is no longer missing and does not back the runtime off.
/// A synthetic definition copied from the domain's first one, with its own label.
async fn definition_like_the_first(db: &Database, label: &str) {
    sqlx::query(
        "INSERT INTO linggan_comment_problem_definition(definition_ref,problem_ref,domain_ref,label,actor,goal,barrier,context,
           source_request_ref,source_signal_ordinal,origin_invocation_ref,created_at)
         SELECT gen_random_uuid(),gen_random_uuid(),domain_ref,$1,NULL,'合成目标','合成障碍',NULL,
           source_request_ref,source_signal_ordinal,origin_invocation_ref,created_at+interval '1 second'
         FROM linggan_comment_problem_definition ORDER BY created_at LIMIT 1",
    )
    .bind(label)
    .execute(db.pool())
    .await
    .unwrap();
}

async fn assert_backfill_counts_then_applies_through_the_gate(env: &Env) {
    let db = &env.db;
    definition_like_the_first(db, "REJECTME 合成需求").await;
    let dry = vector::backfill(db, None, None).await.unwrap();
    assert_eq!(dry.len(), 1);
    let counted = (
        dry[0].live_definitions,
        dry[0].missing_before,
        dry[0].computed,
    );
    assert_eq!(counted, (4, 4, 0));
    let stored = "SELECT count(*) FROM linggan_comment_problem_definition_vector";
    assert_eq!(count(db, stored).await, 0);
    assert!(matches!(
        vector::backfill(db, Some(&env.adapter), None).await,
        Err(VectorError::Denied(_))
    ));
    enable_embedding(db, BudgetPolicy::Unlimited).await;
    let applied = vector::backfill(db, Some(&env.adapter), None)
        .await
        .unwrap();
    let applied = &applied[0];
    assert_eq!(
        (applied.computed, applied.rejected, applied.missing_after),
        (3, 1, 0)
    );
    let results = "SELECT string_agg(result,',' ORDER BY result) FROM (SELECT DISTINCT result FROM linggan_comment_embedding_outcome) r";
    let kinds: String = sqlx::query_scalar(results)
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(kinds, "ok,rejected");
    let backing_off: bool =
        sqlx::query_scalar("SELECT linggan_comment_embedding_backoff_until() IS NOT NULL")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(
        !backing_off,
        "a refused input does not back the runtime off"
    );
    let again = vector::backfill(db, Some(&env.adapter), None)
        .await
        .unwrap();
    assert_eq!((again[0].missing_before, again[0].computed), (0, 0));
    assert_eq!(count(db, stored).await, 3);
    // The operator retry appends a retry record; the definition is tried again and, still
    // refused, gets a second rejection. Nothing is deleted.
    let revision = crate::pi_adapter::WEMM_REVISION;
    let listed = vector::retry_rejected(db, None, revision, "合成重试", false).await;
    assert_eq!(listed.unwrap(), 1);
    assert_eq!(
        vector::missing_count(db, support::D, revision)
            .await
            .unwrap(),
        0
    );
    let retried = vector::retry_rejected(db, None, revision, "合成重试", true).await;
    assert_eq!(retried.unwrap(), 1);
    assert_eq!(
        vector::missing_count(db, support::D, revision)
            .await
            .unwrap(),
        1
    );
    let refused = vector::backfill(db, Some(&env.adapter), None)
        .await
        .unwrap();
    assert_eq!((refused[0].rejected, refused[0].missing_after), (1, 0));
    let rejections = "SELECT count(*) FROM linggan_comment_problem_definition_vector_rejection";
    assert_eq!(count(db, rejections).await, 2);
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn the_embedding_gate_stays_closed_until_configured_and_charges_a_capped_budget() {
    let env = environment("cu_g4_gate", "normal").await;
    let db = &env.db;
    let adapter = stub_adapter(None);
    // Migration state: connected, unconfigured, every switch of this task off.
    let (lifecycle, mode): (String, String) = sqlx::query_as(
        "SELECT t.lifecycle,c.budget_mode FROM linggan_ai_task t JOIN linggan_ai_task_setting s USING(task_key)
         JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref WHERE t.task_key='comment_embedding'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        (lifecycle.as_str(), mode.as_str()),
        ("active", "unconfigured")
    );
    let texts = vec!["合成文本一".to_owned()];
    match vector::embed(
        db,
        &adapter,
        support::D,
        vector::Purpose::RecallQuery,
        &texts,
    )
    .await
    {
        Err(VectorError::Denied(reasons)) => {
            assert!(
                reasons.contains(&"daily_budget_unconfigured".to_owned()),
                "{reasons:?}"
            );
            assert!(
                reasons.contains(&"task_comment_embedding_off".to_owned()),
                "{reasons:?}"
            );
        }
        other => panic!("closed gate admitted: {other:?}"),
    }
    assert_eq!(
        count(db, "SELECT count(*) FROM linggan_comment_embedding_call").await,
        0
    );

    // A capped budget is counted in encoded characters per budget day.
    enable_embedding(db, BudgetPolicy::Capped(8)).await;
    let vectors = vector::embed(
        db,
        &adapter,
        support::D,
        vector::Purpose::RecallQuery,
        &texts,
    )
    .await
    .unwrap();
    assert_eq!(vectors.len(), 1);
    assert_eq!(vectors[0].len(), 512);
    match vector::embed(
        db,
        &adapter,
        support::D,
        vector::Purpose::RecallQuery,
        &texts,
    )
    .await
    {
        Err(VectorError::Denied(reasons)) => assert_eq!(reasons, ["daily_budget_exhausted"]),
        other => panic!("exhausted budget admitted: {other:?}"),
    }
    let charged: (i64, i64, i64) = sqlx::query_as(
        "SELECT count(*),sum(text_count)::bigint,sum(char_count)::bigint FROM linggan_comment_embedding_call",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(charged, (1, 1, 5));
    let outcomes =
        "SELECT count(*) FILTER(WHERE result='ok') FROM linggan_comment_embedding_outcome";
    assert_eq!(
        count(db, outcomes).await,
        1,
        "the admitted call recorded its success"
    );
    assert_no_comment_vector(db).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn vector_pairing_merges_the_runs_duplicate_and_the_backfill_counts_first() {
    let mut env = environment("cu_g4_pairing", "consolidation").await;
    env.adapter = stub_adapter(None);
    let db = &env.db;
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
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
    // Consolidation waits until the definitions exist, so the backfill can be checked first.
    let scope = ControlScope::Task(TaskKey::CommentProblemConsolidation);
    pause(db, &scope).await;
    let (_, research) = env
        .run(
            &[
                selection(first, reminder),
                selection(first, slow),
                selection(second, prodding),
            ],
            false,
        )
        .await;
    env.settle(research).await;
    assert_eq!(env.problems().await.len(), 3);

    assert_backfill_counts_then_applies_through_the_gate(&env).await;

    setup::enable(db, scope).await;
    consolidation_queue::tick(db).await.unwrap();
    let batch: Uuid = sqlx::query_scalar(
        "SELECT batch_ref FROM linggan_comment_problem_consolidation_batch WHERE research_batch_ref=$1",
    )
    .bind(research)
    .fetch_one(db.pool())
    .await
    .unwrap();
    env.settle(batch).await;
    let request = env.unit_requests().last().unwrap().clone();
    assert_eq!(request["contract"], super::super::CONSOLIDATION_WIRE);
    let listed = request["pairs"]
        .as_array()
        .expect("vector mode lists its pairs");
    assert!(!listed.is_empty() && listed.len() <= 3, "{request}");
    assert!(!request.to_string().contains("reader-"));
    let (mode, model, pairs): (String, Option<String>, i64) = sqlx::query_as(
        "SELECT pairing_mode,pairing_model_revision,(SELECT count(*) FROM jsonb_object_keys(pairs))
         FROM linggan_comment_problem_consolidation_dispatch",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(mode, "vector");
    assert_eq!(model.as_deref(), Some(crate::pi_adapter::WEMM_REVISION));
    assert_eq!(pairs as usize, listed.len());
    let output = item_output(db, batch).await;
    assert_eq!(output["pairingMode"], "vector", "{output}");
    assert_eq!(output["candidatesInScope"], 4, "{output}");
    assert_eq!(output["unvectoredCandidates"], 1, "{output}");
    assert_eq!(output["redirects"], 0);
    assert_eq!(env.problems().await.len(), 4);
    let (invocation_ref, pair_key): (Uuid, String) = sqlx::query_as(
        "SELECT invocation_ref, pair->>'pairKey'
         FROM linggan_model_invocation n CROSS JOIN LATERAL jsonb_array_elements(n.result->'pairReceipts') pair
         WHERE n.batch_ref=$1 AND pair->>'verdict'='same'",
    ).bind(batch).fetch_one(db.pool()).await.unwrap();
    crate::ai_foundation::comment_understanding::approve_consolidation(
        db,
        &crate::ai_foundation::comment_understanding::ApproveConsolidation {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            invocation_ref,
            pair_key,
        },
    )
    .await
    .unwrap();
    assert_eq!(env.problems().await.len(), 3);
    assert_no_comment_vector(db).await;
}

/// Keeps isolated tests independent of the record bundled for release.
struct QualificationOverride;
impl QualificationOverride {
    fn install(value: String) -> Self {
        super::super::recall::TEST_QUALIFICATION.with(|record| {
            *record.borrow_mut() = Some(value);
        });
        Self
    }

    fn real() -> Self {
        Self::install(super::super::recall::test_record(
            "REAL: isolated proof stand-in",
            &[1; super::super::recall::REAL_EVALUATION_MIN_COMMENTS],
        ))
    }
}
impl Drop for QualificationOverride {
    fn drop(&mut self) {
        super::super::recall::TEST_QUALIFICATION.with(|record| *record.borrow_mut() = None);
    }
}

/// Like `Env::settle`, but a unit may wait with one of `allowed` reasons while the executor's
/// maintenance step fills vectors. Returns the wait reasons seen.
async fn settle_allowing(env: &Env, batch: Uuid, allowed: &[&str]) -> BTreeSet<String> {
    let drain = crate::model_worker_drain::ModelWorkerDrain::new();
    let running = tokio::spawn(crate::ai_foundation::executor::service::run(
        env.db.clone(),
        "synthetic-comment-understanding-service",
        4,
        Arc::new(crate::model_secrets::SyntheticModelSecrets),
        env.adapter.clone(),
        drain.clone(),
    ));
    let mut seen = BTreeSet::new();
    tokio::time::timeout(Duration::from_secs(120), async {
        loop {
            let states: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT c.state,c.wait_reason FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE i.batch_ref=$1",
            )
            .bind(batch)
            .fetch_all(env.db.pool())
            .await
            .unwrap();
            for (_, wait) in &states {
                if let Some(wait) = wait {
                    assert!(allowed.contains(&wait.as_str()), "unexpected wait: {states:?}");
                    seen.insert(wait.clone());
                }
            }
            if states.iter().all(|(state, _)| state != "pending" && state != "running") {
                break;
            }
            assert!(!running.is_finished(), "executor stopped: {states:?}");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("the batch did not settle");
    drain.request();
    let _ = running.await;
    seen
}

/// One researched comment on `recall-work`, then the catalog grown past the full limit with
/// definitions that have no vectors yet. Returns (work, other work, live catalog size).
async fn oversized_catalog(env: &Env) -> (Uuid, Uuid, usize) {
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let work = published_work_with_l1(env, "recall-work", l1).await;
    let other = published_work_with_l1(env, "recall-other", l1).await;
    let seed = env
        .comment("recall-work", "c0", "我的孩子得提醒才开始", "reader-a")
        .await;
    let (_, first) = env.run(&[selection(work, seed)], false).await;
    env.settle(first).await;
    grow_catalog_past_the_full_limit(&env.db).await;
    let total = env.problems().await.len();
    assert!(total > CATALOG_FULL_MAX);
    (work, other, total)
}

async fn recall_available(db: &Database) -> bool {
    let mut tx = db.pool().begin().await.unwrap();
    vector::recall_available_in(&mut tx).await.unwrap()
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn recall_needs_a_real_qualification_and_waits_for_maintained_vectors() {
    let mut env = environment("cu_g4_recall", "normal").await;
    env.adapter = stub_adapter(None);
    let db = env.db.clone();
    let (work, other, total) = oversized_catalog(&env).await;
    enable_embedding(&db, BudgetPolicy::Unlimited).await;

    // The embedding gate is open, but a synthetic record cannot admit recall.
    let synthetic = QualificationOverride::install(
        include_str!("../recall_reference/synthetic_qualification.json").into(),
    );
    assert!(!recall_available(&db).await);
    let early = env
        .comment("recall-other", "c1", "我家孩子要催促才动笔", "reader-b")
        .await;
    let (_, unqualified) = env.run(&[selection(other, early)], false).await;
    env.settle(unqualified).await;
    let skipped = (
        "skipped".to_owned(),
        Some("comment_catalog_too_large".to_owned()),
        None,
    );
    assert_eq!(item_state(&db, unqualified).await, skipped);
    drop(synthetic);

    // With a real qualification the unit waits, uncharged, until the executor's maintenance
    // step has filled every definition vector, then sees a recalled catalog.
    let _real = QualificationOverride::real();
    assert!(recall_available(&db).await);
    let reminder = env
        .comment("recall-work", "c2", "我家孩子也要提醒", "reader-c")
        .await;
    let (_, recalled) = env.run(&[selection(work, reminder)], false).await;
    let seen = settle_allowing(&env, recalled, &["comment_vectors_pending"]).await;
    let stored = "SELECT count(*) FROM linggan_comment_problem_definition_vector";
    assert_eq!(count(&db, stored).await as usize, total);
    let (mode, model, shown): (String, Option<String>, Vec<Uuid>) = sqlx::query_as(
        "SELECT d.catalog_mode,d.recall_model_revision,d.catalog_problem_refs
         FROM linggan_comment_research_unit_dispatch d JOIN linggan_comment_research_unit u USING(unit_ref)
         JOIN linggan_ai_batch_item i ON i.item_ref=u.item_ref WHERE i.batch_ref=$1",
    )
    .bind(recalled)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        (mode.as_str(), model.as_deref()),
        ("recall", Some(crate::pi_adapter::WEMM_REVISION))
    );
    assert!(!shown.is_empty() && shown.len() <= CATALOG_RECALL_CAP && shown.len() < total);
    // The Problem this work already supports is always shown, and the model matched it.
    let supported: Uuid = sqlx::query_scalar(
        "SELECT DISTINCT problem_ref FROM linggan_comment_problem_support WHERE work_ref=$1",
    )
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(shown.contains(&supported));
    let request = env.unit_requests().last().unwrap().clone();
    assert_eq!(request["catalog"].as_array().unwrap().len(), shown.len());
    let results = env.results().await;
    assert_eq!(
        result_of(&results, "c2")["signals"][0]["problemRef"],
        json!(supported)
    );
    let output = item_output(&db, recalled).await;
    assert_eq!(output["catalog"]["catalogMode"], "recall", "{output}");
    assert_eq!(output["catalog"]["catalogTotal"], total, "{output}");
    // The unit encoded only its own comment, once, and kept no comment vector.
    let queries =
        "SELECT count(*) FROM linggan_comment_embedding_call WHERE purpose='recall_query'";
    assert_eq!(count(&db, queries).await, 1);
    assert!(seen.contains("comment_vectors_pending"), "{seen:?}");
    assert_no_comment_vector(&db).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn a_failing_runtime_skips_once_then_backs_off_without_charging() {
    let mut env = environment("cu_g4_backoff", "normal").await;
    env.adapter = stub_adapter(None);
    let db = env.db.clone();
    let (_, other, _) = oversized_catalog(&env).await;
    enable_embedding(&db, BudgetPolicy::Unlimited).await;
    vector::backfill(&db, Some(&env.adapter), None)
        .await
        .unwrap();
    let _real = QualificationOverride::real();
    assert!(recall_available(&db).await);

    // The runtime fails on the unit's own comment: skipped before any model call, recorded.
    env.adapter = stub_adapter(Some("fail"));
    let calls = "SELECT count(*) FROM linggan_comment_embedding_call";
    let before = count(&db, calls).await;
    let first = env
        .comment("recall-other", "c1", "我家孩子要催促才动笔", "reader-b")
        .await;
    let (_, failed) = env.run(&[selection(other, first)], false).await;
    env.settle(failed).await;
    let unavailable = (
        "skipped".to_owned(),
        Some("comment_embedding_unavailable".to_owned()),
        None,
    );
    assert_eq!(item_state(&db, failed).await, unavailable);
    assert_eq!(count(&db, calls).await, before + 1);
    let failures =
        "SELECT count(*) FROM linggan_comment_embedding_outcome WHERE result='runtime_failure'";
    assert_eq!(count(&db, failures).await, 1);
    let backoff: bool = sqlx::query_scalar(
        "SELECT linggan_comment_embedding_backoff_until() BETWEEN scope_001_now()+interval '14 minutes' AND scope_001_now()+interval '16 minutes'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(backoff);
    // While backing off, automation holds and a unit is skipped without encoding or charging.
    assert!(!recall_available(&db).await);
    let second = env
        .comment("recall-other", "c3", "我家孩子也要催促", "reader-d")
        .await;
    let (_, held) = env.run(&[selection(other, second)], false).await;
    env.settle(held).await;
    assert_eq!(item_state(&db, held).await, unavailable);
    assert_eq!(
        count(&db, calls).await,
        before + 1,
        "no charge while backing off"
    );
}

/// A scheduled unit skipped because the local runtime was unavailable returns to its selection,
/// but is checked again only after at least 15 minutes, not on the next scan.
#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn a_runtime_skip_is_readmitted_only_after_its_backoff() {
    use super::super::automation;
    let env = environment("cu_g4_readmission_backoff", "normal").await;
    let db = &env.db;
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let work = published_work_with_l1(&env, "runtime-work", l1).await;
    let setting = automation::Change {
        domain_ref: support::D,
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
    env.comment(
        "runtime-work",
        "runtime",
        "我家孩子要催促才动笔",
        "reader-a",
    )
    .await;
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now() WHERE domain_ref=$1")
        .bind(support::D).execute(db.pool()).await.unwrap();
    automation::tick(db).await.unwrap();
    let batch: Uuid = sqlx::query_scalar(
        "SELECT submitted_batch_ref FROM linggan_comment_research_selection_target WHERE comment_external_id='runtime'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let skipped = sqlx::query(
        "UPDATE linggan_ai_batch_item_control c SET state='skipped',failure_code='comment_embedding_unavailable',
           usable=false,finished_at=scope_001_now()
         FROM linggan_comment_research_unit u JOIN linggan_ai_batch_item i USING(item_ref)
         WHERE c.item_ref=u.item_ref AND i.batch_ref=$1 AND u.work_ref=$2",
    )
    .bind(batch)
    .bind(work)
    .execute(db.pool())
    .await
    .unwrap();
    assert_eq!(skipped.rows_affected(), 1);
    automation::tick(db).await.unwrap();
    let (state, reason, waits): (String, Option<String>, bool) = sqlx::query_as(
        "SELECT submission_state,submission_reason,next_check_at>=scope_001_now()+interval '14 minutes'
         FROM linggan_comment_research_selection_target WHERE comment_external_id='runtime'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        (state.as_str(), reason.as_deref(), waits),
        (
            "admission_blocked",
            Some("comment_embedding_unavailable"),
            true
        )
    );
    let batches = "SELECT count(*) FROM linggan_ai_batch WHERE task_key='comment_understanding'";
    assert_eq!(
        count(db, batches).await,
        1,
        "no resubmission before the backoff ends"
    );
}

#[tokio::test]
async fn optional_g4_borrows_only_the_idle_warm_formal_runtime() {
    let formal = PiAdapter::configured_with_test_embedding(
        "/usr/bin/python3".into(),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/support/wemm_stub.py"),
    );
    let (idle, permission) = tokio::sync::watch::channel(true);
    let g4 = formal.shared_g4(permission);
    let input = ["合成文本：给孩子清晰的下一步".to_owned()];

    assert!(matches!(
        g4.embed_wemm_documents(&input).await,
        Err(crate::model_settings::ModelError::AdapterUnavailable)
    ));
    let formal_result = formal.embed_wemm_documents(&input).await.unwrap();
    assert_eq!(
        g4.embed_wemm_documents(&input).await.unwrap(),
        formal_result
    );

    idle.send_replace(false);
    assert!(matches!(
        g4.embed_wemm_documents(&input).await,
        Err(crate::model_settings::ModelError::AdapterUnavailable)
    ));
    assert_eq!(
        formal.embed_wemm_documents(&input).await.unwrap(),
        formal_result
    );
}

/// A request cancelled while in flight takes its runtime process with it, so the next request
/// reads its own answer, never the cancelled one's.
#[tokio::test]
#[ignore = "local stub runtime only"]
async fn a_cancelled_request_never_lets_the_next_one_read_its_answer() {
    let adapter = stub_adapter(None);
    let normal = vec!["合成文本：孩子写作业要催".to_owned()];
    adapter.embed_wemm_documents(&normal).await.unwrap();
    let slow = vec!["SLOWME 合成文本".to_owned()];
    let cancelled = tokio::time::timeout(
        Duration::from_millis(500),
        adapter.embed_wemm_documents(&slow),
    )
    .await;
    assert!(
        cancelled.is_err(),
        "the slow request was cancelled in flight"
    );
    let after = adapter.embed_wemm_documents(&normal).await.unwrap();
    let fresh = stub_adapter(None)
        .embed_wemm_documents(&normal)
        .await
        .unwrap();
    assert_eq!(after, fresh);
}

/// A runtime failing for its own reasons (`runtime_failed`, e.g. memory pressure) backs the
/// runtime off and is never recorded against a definition.
#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn a_runtime_failure_is_never_recorded_as_a_rejected_definition() {
    let mut env = environment("cu_g4_runtime_failed", "normal").await;
    env.adapter = stub_adapter(None);
    let db = env.db.clone();
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let work = published_work_with_l1(&env, "failing-work", l1).await;
    let seed = env
        .comment("failing-work", "c0", "我的孩子得提醒才开始", "reader-a")
        .await;
    let (_, first) = env.run(&[selection(work, seed)], false).await;
    env.settle(first).await;
    definition_like_the_first(&db, "RUNTIMEFAIL 合成需求").await;
    enable_embedding(&db, BudgetPolicy::Unlimited).await;
    assert!(matches!(
        vector::backfill(&db, Some(&env.adapter), None).await,
        Err(VectorError::Runtime(_))
    ));
    let rejections = "SELECT count(*) FROM linggan_comment_problem_definition_vector_rejection";
    assert_eq!(count(&db, rejections).await, 0);
    let failures =
        "SELECT count(*) FROM linggan_comment_embedding_outcome WHERE result='runtime_failure'";
    assert_eq!(count(&db, failures).await, 1);
    let revision = crate::pi_adapter::WEMM_REVISION;
    assert_eq!(
        vector::missing_count(&db, support::D, revision)
            .await
            .unwrap(),
        2
    );
    let backing_off: bool =
        sqlx::query_scalar("SELECT linggan_comment_embedding_backoff_until()>scope_001_now()")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(backing_off);
    // While backing off the maintenance step encodes nothing and charges nothing.
    let calls = "SELECT count(*) FROM linggan_comment_embedding_call";
    let charged = count(&db, calls).await;
    assert!(vector::maintain(&db, &env.adapter).await.unwrap().is_none());
    assert_eq!(count(&db, calls).await, charged);
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and local loopback adapter"]
async fn consolidation_pilot_enqueues_only_the_selected_terminal_batch() {
    use consolidation_queue::{ConsolidationMode, StartConsolidation, start_in_mode, tick_in_mode};

    let env = environment("cu_consolidation_pilot", "consolidation").await;
    let revision: i64 = sqlx::query_scalar(
        "SELECT revision FROM linggan_ai_task_setting WHERE task_key='comment_problem_consolidation'",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let l1_config: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    let task_scope = ControlScope::Task(TaskKey::CommentProblemConsolidation);
    crate::ai_foundation::control_store::change_control(
        &env.db,
        &crate::ai_foundation::control_store::ChangeControl {
            command_ref: Uuid::new_v4(),
            scope: task_scope.clone(),
            expected_revision: 1,
            enabled: false,
            reason: "Keep candidate consolidation paused while creating synthetic origins".into(),
        },
        crate::ai_foundation::control_store::Actor::Human,
    )
    .await
    .unwrap();

    let first = published_work_with_l1(&env, "pilot-first-work", l1_config).await;
    let second = published_work_with_l1(&env, "pilot-second-work", l1_config).await;
    let reminder = env
        .comment("pilot-first-work", "c1", "我的孩子得提醒才开始", "reader-a")
        .await;
    let prodding = env
        .comment(
            "pilot-second-work",
            "c2",
            "我家孩子要催促才动笔",
            "reader-b",
        )
        .await;
    let (_, older) = env.run(&[selection(first, reminder)], false).await;
    env.settle(older).await;
    let (_, selected) = env.run(&[selection(second, prodding)], false).await;
    env.settle(selected).await;
    setup::enable(&env.db, task_scope.clone()).await;
    enable_embedding(&env.db, BudgetPolicy::Unlimited).await;

    let mode = ConsolidationMode::Pilot(selected);
    tick_in_mode(&env.db, mode).await.unwrap();
    let request = StartConsolidation {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        expected_task_revision: revision,
        research_batch_ref: Some(older),
        judgment_only: true,
        evaluation_pairs: Vec::new(),
    };
    assert!(matches!(
        start_in_mode(&env.db, &request, mode).await,
        Err(crate::ai_foundation::store::FoundationError::AdmissionDenied(reasons))
            if reasons == ["comment_consolidation_pilot_scope"]
    ));
    let request = StartConsolidation {
        research_batch_ref: Some(selected),
        ..request
    };
    let old_request = StartConsolidation {
        judgment_only: false,
        evaluation_pairs: Vec::new(),
        ..request
    };
    assert!(matches!(
        start_in_mode(&env.db, &old_request, mode).await,
        Err(crate::ai_foundation::store::FoundationError::AdmissionDenied(reasons))
            if reasons == ["comment_consolidation_pilot_scope"]
    ));
    let receipt = start_in_mode(&env.db, &request, mode).await.unwrap();
    assert_eq!(
        start_in_mode(&env.db, &request, mode).await.unwrap(),
        receipt
    );
    let duplicate = StartConsolidation {
        command_ref: Uuid::new_v4(),
        evaluation_pairs: Vec::new(),
        ..request
    };
    assert!(matches!(
        start_in_mode(&env.db, &duplicate, mode).await,
        Err(crate::ai_foundation::store::FoundationError::AdmissionDenied(reasons))
            if reasons == ["comment_consolidation_pilot_already_linked"]
    ));
    tick_in_mode(&env.db, mode).await.unwrap();

    let queued: Vec<(Option<Uuid>, String, String, bool)> = sqlx::query_as(
        "SELECT scope.research_batch_ref,batch.kind,item.input_ref->>'pilotBatchRef',
          (item.input_ref->>'judgmentOnly')::bool
         FROM linggan_comment_problem_consolidation_batch scope
         JOIN linggan_ai_batch batch USING(batch_ref) JOIN linggan_ai_batch_item item USING(batch_ref)",
    )
    .fetch_all(env.db.pool())
    .await
    .unwrap();
    assert_eq!(
        queued,
        vec![(None, "interactive".into(), selected.to_string(), true)]
    );
    assert_eq!(
        count(
            &env.db,
            "SELECT count(*) FROM linggan_comment_problem_consolidation_dispatch"
        )
        .await,
        0
    );

    let adapter = stub_adapter(None);
    let filled = vector::backfill(&env.db, Some(&adapter), Some(support::D))
        .await
        .unwrap();
    assert_eq!(filled[0].computed, 2);
    let owner = ExecutorSession::acquire(&env.db, "synthetic-consolidation-pilot", 4)
        .await
        .unwrap();
    let item = crate::ai_foundation::executor::queue::claim_next(&env.db, owner.fence())
        .await
        .unwrap()
        .expect("the selected pilot is queued");
    assert_eq!(json!(item.batch_ref), receipt["batchRef"]);
    crate::ai_foundation::control_store::change_control(
        &env.db,
        &crate::ai_foundation::control_store::ChangeControl {
            command_ref: Uuid::new_v4(),
            scope: task_scope.clone(),
            expected_revision: 3,
            enabled: false,
            reason: "Test a permission change after the item is claimed".into(),
        },
        crate::ai_foundation::control_store::Actor::Human,
    )
    .await
    .unwrap();
    crate::ai_foundation::executor::service::execute_comment_problem_consolidation(
        &env.db,
        &item,
        &crate::model_secrets::SyntheticModelSecrets,
        &adapter,
        mode,
    )
    .await
    .unwrap();
    let delayed: (String, String, i32) = sqlx::query_as(
        "SELECT state,wait_reason,attempt_count FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    )
    .bind(item.item_ref)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(
        delayed,
        (
            "pending".into(),
            "task_comment_problem_consolidation_off".into(),
            0
        )
    );
    assert_eq!(
        count(
            &env.db,
            "SELECT count(*) FROM linggan_comment_problem_consolidation_dispatch"
        )
        .await,
        0
    );

    setup::enable(&env.db, task_scope).await;
    sqlx::query("UPDATE linggan_ai_batch_item_control SET next_attempt_at=clock_timestamp() WHERE item_ref=$1")
        .bind(item.item_ref)
        .execute(env.db.pool())
        .await
        .unwrap();
    let item = crate::ai_foundation::executor::queue::claim_next(&env.db, owner.fence())
        .await
        .unwrap()
        .expect("the admitted pilot can be retried");
    crate::ai_foundation::executor::service::execute_comment_problem_consolidation(
        &env.db,
        &item,
        &crate::model_secrets::SyntheticModelSecrets,
        &adapter,
        mode,
    )
    .await
    .unwrap();

    let outcome: Value = sqlx::query_scalar(
        "SELECT output FROM linggan_ai_batch_item_control WHERE item_ref=$1 AND state='succeeded'",
    )
    .bind(item.item_ref)
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    assert_eq!(outcome["pairingMode"], "vector");
    assert_eq!(outcome["candidatesInScope"], 1);
    assert_eq!(outcome["askedPairs"], 1);
    assert_eq!(outcome["redirects"], 0);
    assert_eq!(outcome["decidedPairs"], 1);
    assert_eq!(
        count(
            &env.db,
            "SELECT count(*) FROM linggan_comment_problem_redirect"
        )
        .await,
        0
    );
    let runs = read_runs(&env.db, support::D).await.unwrap();
    let pilot = &runs["consolidations"][0];
    assert_eq!(pilot["researchBatchRef"], json!(selected));
    assert_eq!(pilot["judgmentOnly"], true);
    assert_eq!(pilot["pairReceipts"][0]["verdict"], "same");
    assert_eq!(pilot["pairReceipts"][0]["status"], "decided");
    assert!(pilot["pairReceipts"][0]["reason"].is_null());
    let requests = env.unit_requests();
    let wire_request = requests
        .last()
        .expect("the synthetic pilot reached the fixture");
    assert_eq!(wire_request["pairs"].as_array().unwrap().len(), 1);
    assert!(wire_request.get("instruction").is_none());
    assert_eq!(
        wire_request["contract"],
        crate::ai_foundation::comment_understanding::CONSOLIDATION_WIRE
    );
    {
        let requests = env.endpoint.requests.lock().unwrap();
        let wire_request = requests.last().unwrap();
        assert!(
            wire::text(wire_request, "system")
                .contains(crate::ai_foundation::comment_understanding::JUDGMENT_INSTRUCTION)
        );
        assert_eq!(wire_request["response_format"]["type"], "json_object");
    }
    assert_eq!(
        count(
            &env.db,
            "SELECT count(*) FROM linggan_comment_problem_consolidation_batch"
        )
        .await,
        1
    );

    let refs: [Uuid; 2] =
        serde_json::from_value(pilot["pairReceipts"][0]["problemRefs"].clone()).unwrap();
    let review = crate::ai_foundation::comment_understanding::ApproveConsolidation {
        command_ref: Uuid::new_v4(),
        domain_ref: support::D,
        invocation_ref: serde_json::from_value(pilot["invocationRef"].clone()).unwrap(),
        pair_key: pilot["pairReceipts"][0]["pairKey"]
            .as_str()
            .unwrap()
            .to_owned(),
    };
    assert!(
        crate::ai_foundation::comment_understanding::approve_consolidation(&env.db, &review)
            .await
            .is_err()
    );
    let fixed = StartConsolidation {
        command_ref: Uuid::new_v4(),
        evaluation_pairs: vec![refs],
        ..request
    };
    let receipt = start_in_mode(&env.db, &fixed, mode).await.unwrap();
    let item = crate::ai_foundation::executor::queue::claim_next(&env.db, owner.fence())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(json!(item.batch_ref), receipt["batchRef"]);
    crate::ai_foundation::executor::service::execute_comment_problem_consolidation(
        &env.db,
        &item,
        &crate::model_secrets::SyntheticModelSecrets,
        &adapter,
        mode,
    )
    .await
    .unwrap();
    let output = item_output(&env.db, item.batch_ref).await;
    assert_eq!(output["pairingMode"], "fixed");
    assert_eq!(output["askedPairs"], 1);
    assert_eq!(output["redirects"], 0);
    assert_eq!(
        count(
            &env.db,
            "SELECT count(*) FROM linggan_comment_problem_redirect"
        )
        .await,
        0
    );
}

#[tokio::test]
#[ignore = "requires disposable PostgreSQL and local loopback adapter"]
async fn consolidation_bad_replies_keep_bounded_diagnostics_and_fail_the_batch() {
    for (variant, expected, filtered) in [
        ("consolidation_filtered", "no_usable_pair_judgments", true),
        (
            "consolidation_bad_envelope",
            "invalid_response_pairs",
            false,
        ),
    ] {
        let env = environment(variant, variant).await;
        let config: Uuid = sqlx::query_scalar(
            "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
        )
        .fetch_one(env.db.pool())
        .await
        .unwrap();
        let work = published_work_with_l1(&env, "bad-reply-work", config).await;
        let old_comment = env
            .comment(
                "bad-reply-work",
                "first",
                "我的孩子得提醒才开始",
                "reader-a",
            )
            .await;
        let new_comment = env
            .comment(
                "bad-reply-work",
                "second",
                "我家孩子要催促才动笔",
                "reader-b",
            )
            .await;
        let (_, source) = env
            .run(
                &[selection(work, old_comment), selection(work, new_comment)],
                false,
            )
            .await;
        env.settle(source).await;
        consolidation_queue::tick_in_mode(&env.db, consolidation_queue::ConsolidationMode::Normal)
            .await
            .unwrap();
        let batch: Uuid = sqlx::query_scalar(
            "SELECT batch_ref FROM linggan_comment_problem_consolidation_batch WHERE research_batch_ref=$1",
        )
        .bind(source)
        .fetch_one(env.db.pool())
        .await
        .unwrap();
        env.settle(batch).await;
        let runs = read_runs(&env.db, support::D).await.unwrap();
        let outcome = runs["consolidations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["batchRef"] == json!(batch))
            .unwrap();
        assert_eq!(outcome["state"], "failed");
        assert_eq!(outcome["failureCode"], "ai_output_invalid");
        assert_eq!(outcome["reviewFailure"], expected);
        assert_eq!(outcome["askedPairs"], 1);
        if filtered {
            assert_eq!(outcome["pairReceipts"][0]["status"], "filtered");
            assert_eq!(outcome["pairReceipts"][0]["code"], "invalid_pair_barrier");
        } else {
            assert!(outcome["pairReceipts"].is_null());
        }
        assert_eq!(
            count(
                &env.db,
                "SELECT count(*) FROM linggan_comment_problem_redirect"
            )
            .await,
            0
        );
    }
}
