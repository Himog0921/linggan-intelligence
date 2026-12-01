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
/// computes every missing vector once.
async fn assert_backfill_counts_then_applies_through_the_gate(env: &Env) {
    let db = &env.db;
    let dry = vector::backfill(db, None, None).await.unwrap();
    assert_eq!(dry.len(), 1);
    let counted = (
        dry[0].live_definitions,
        dry[0].missing_before,
        dry[0].computed,
    );
    assert_eq!(counted, (3, 3, 0));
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
    assert_eq!((applied[0].computed, applied[0].missing_after), (3, 0));
    let again = vector::backfill(db, Some(&env.adapter), None)
        .await
        .unwrap();
    assert_eq!((again[0].missing_before, again[0].computed), (0, 0));
    assert_eq!(count(db, stored).await, 3);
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
    assert_eq!(request["contract"], "comment-problem-consolidation.v1");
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
    assert_eq!(output["candidatesInScope"], 3, "{output}");
    // The "提醒"/"催促" pair is listed and merged; the narrower pair is not.
    let after = env.problems().await;
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(
        after
            .iter()
            .any(|(_, state, _, _, authors, _)| state == "formal" && *authors == 2)
    );
    assert_no_comment_vector(db).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL, loopback provider and local stub runtime only"]
async fn an_oversized_catalog_is_recalled_for_the_unit_instead_of_skipped() {
    let mut env = environment("cu_g4_recall", "normal").await;
    let db = env.db.clone();
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let work = published_work_with_l1(&env, "recall-work", l1).await;
    let other = published_work_with_l1(&env, "recall-other", l1).await;
    let seed = env
        .comment("recall-work", "c0", "我的孩子得提醒才开始", "reader-a")
        .await;
    let (_, first) = env.run(&[selection(work, seed)], false).await;
    env.settle(first).await;
    grow_catalog_past_the_full_limit(&db).await;
    let total = env.problems().await.len();
    assert!(total > CATALOG_FULL_MAX);
    enable_embedding(&db, BudgetPolicy::Unlimited).await;

    // An open gate whose runtime cannot start skips the unit before any model call.
    env.adapter = stub_adapter(Some("fail"));
    let prodding = env
        .comment("recall-other", "c1", "我家孩子要催促才动笔", "reader-b")
        .await;
    let (_, failed) = env.run(&[selection(other, prodding)], false).await;
    env.settle(failed).await;
    assert_eq!(
        item_state(&db, failed).await,
        (
            "skipped".to_owned(),
            Some("comment_embedding_unavailable".to_owned()),
            None
        )
    );

    // With the runtime available the unit is dispatched with a recalled catalog.
    env.adapter = stub_adapter(None);
    let reminder = env
        .comment("recall-work", "c2", "我家孩子也要提醒", "reader-c")
        .await;
    let (_, recalled) = env.run(&[selection(work, reminder)], false).await;
    env.settle(recalled).await;
    let (mode, model, shown): (String, Option<String>, Vec<Uuid>) = sqlx::query_as(
        "SELECT d.catalog_mode,d.recall_model_revision,d.catalog_problem_refs
         FROM linggan_comment_research_unit_dispatch d JOIN linggan_comment_research_unit u USING(unit_ref)
         JOIN linggan_ai_batch_item i ON i.item_ref=u.item_ref WHERE i.batch_ref=$1",
    )
    .bind(recalled)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(mode, "recall");
    assert_eq!(model.as_deref(), Some(crate::pi_adapter::WEMM_REVISION));
    assert!(!shown.is_empty() && shown.len() <= CATALOG_RECALL_CAP);
    assert!(shown.len() < total);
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
    assert!(
        result_of(&results, "c2")["signals"][0]["problemRef"] == json!(supported),
        "{results:?}"
    );
    let output = item_output(&db, recalled).await;
    assert_eq!(output["catalog"]["catalogMode"], "recall", "{output}");
    assert_eq!(output["catalog"]["catalogTotal"], total, "{output}");
    // Every live definition got a vector; the comment's own vector was charged, not stored.
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM linggan_comment_problem_definition_vector"
        )
        .await as usize,
        total
    );
    assert_eq!(
        count(
            &db,
            "SELECT count(*) FROM linggan_comment_embedding_call WHERE purpose='recall_query'"
        )
        .await,
        1
    );
    assert_no_comment_vector(&db).await;
}
