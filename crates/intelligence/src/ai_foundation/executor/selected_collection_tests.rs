use super::*;
use crate::ai_foundation::{
    batch_store::{self, BatchInput, BatchKind, CreateBatch},
    content_understanding::topic_tests::configure_tasks_for_test,
    executor::ExecutorSession,
    store::Command,
};
#[allow(dead_code)]
#[path = "../../topic_map_research/tests/saved_source_fixture.rs"]
mod support;

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn selected_collection_claim_skips_backlog_and_survives_worker_restart() {
    let (db, model) = support::setup("selected_collection_ai_claim").await;
    let model_config = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,thinking_level) SELECT $1,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,'high' FROM linggan_model_config WHERE config_ref=$2")
        .bind(model_config).bind(model).execute(db.pool()).await.unwrap();
    configure_tasks_for_test(&db, model_config).await;
    let outside = support::work(&db, "old-queued-work", "SYNTHETIC unrelated source").await;
    let selected = support::work(&db, "selected-work", "SYNTHETIC selected source").await;
    let collection_run = Uuid::new_v4();
    let old_l1 = queue_l1(&db, outside, None, BatchKind::Automatic).await;
    let interactive_outside = queue_l1(&db, outside, None, BatchKind::Interactive).await;
    let interactive_inside =
        queue_l1(&db, selected, Some(collection_run), BatchKind::Interactive).await;
    let old = queue_topic(&db, outside, None, "[]").await;
    let old_selected = queue_topic(&db, selected, None, "[]").await;
    let mislabeled = queue_topic(&db, outside, Some(collection_run), "[]").await;
    let comment = queue_topic(&db, selected, Some(collection_run), "[{}]").await;
    let approved = queue_topic(&db, selected, Some(collection_run), "[]").await;
    let selected_l1 = queue_l1(&db, selected, Some(collection_run), BatchKind::Automatic).await;
    let mut owner = ExecutorSession::acquire(
        &db,
        "synthetic-before-restart",
        AI_LIMITS.default_concurrency,
    )
    .await
    .unwrap();
    let fence = owner.fence();
    let mut filter = selected_collection_scope::Filter {
        collection_run_ref: Some(collection_run),
        domain: Some(support::D),
        works: Some(vec![]),
    };
    assert!(
        claim_in(fence.begin(&db, true).await.unwrap(), fence, false, &filter)
            .await
            .unwrap()
            .is_none(),
        "without a fresh accepted work no item can claim"
    );
    filter.works = Some(vec![selected]);
    let item = claim_in(fence.begin(&db, true).await.unwrap(), fence, false, &filter)
        .await
        .unwrap()
        .expect("selected author Core remains claimable after higher-priority exclusions");
    assert_eq!(item.item_ref, approved);
    let mut tx = fence.begin(&db, true).await.unwrap();
    for denied in [
        old_l1, old, old_selected, mislabeled, comment, interactive_inside, interactive_outside,
    ] {
        assert!(
            !selected_item_allowed_in(&mut tx, denied, &filter)
                .await
                .unwrap()
        );
        let state: String =
            sqlx::query_scalar("SELECT state FROM linggan_ai_batch_item_control WHERE item_ref=$1")
                .bind(denied)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
        assert_eq!(state, "pending");
    }
    assert!(
        selected_item_allowed_in(&mut tx, approved, &filter)
            .await
            .unwrap()
    );
    assert!(
        selected_item_allowed_in(&mut tx, selected_l1, &filter)
            .await
            .unwrap()
    );
    assert!(
        !selected_item_allowed_in(
            &mut tx,
            approved,
            &selected_collection_scope::Filter::default()
        )
        .await
        .unwrap(),
        "unscoped restart cannot send a selected run's leftover jobs"
    );
    tx.commit().await.unwrap();
    item.defer(&db, "executor_draining").await.unwrap();
    owner.request_drain().await.unwrap();
    owner.complete_drain().await.unwrap();
    drop(owner);

    // Wait out the production deferral instead of changing job timestamps.
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let owner = ExecutorSession::acquire(
        &db,
        "synthetic-after-restart",
        AI_LIMITS.default_concurrency,
    )
    .await
    .unwrap();
    let next_fence = owner.fence();
    assert!(next_fence.generation() > fence.generation());
    let retried = claim_in(
        next_fence.begin(&db, true).await.unwrap(),
        next_fence,
        false,
        &filter,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(retried.item_ref, approved);
    assert!(retried.lease_generation > item.lease_generation);
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn topic_preparation_keeps_only_the_locked_claim_alive_before_dispatch() {
    let (db, model) = support::setup("topic_preparation_lease").await;
    let model_config = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,thinking_level) SELECT $1,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,'high' FROM linggan_model_config WHERE config_ref=$2")
        .bind(model_config).bind(model).execute(db.pool()).await.unwrap();
    configure_tasks_for_test(&db, model_config).await;
    let work = support::work(&db, "topic-lease-work", "SYNTHETIC slow preparation").await;
    let item_ref = queue_topic(&db, work, None, "[]").await;
    let owner =
        ExecutorSession::acquire(&db, "synthetic-topic-lease", AI_LIMITS.default_concurrency)
            .await
            .unwrap();
    let fence = owner.fence();
    let item = claim_next(&db, fence).await.unwrap().unwrap();
    assert_eq!(item.item_ref, item_ref);

    let mut tx = fence.begin(&db, true).await.unwrap();
    item.renew_in(&mut tx, 2.0).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = fence.begin(&db, true).await.unwrap();
    assert!(!item.lock_in(&mut tx).await.unwrap());
    sqlx::query("SELECT pg_sleep(2.1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let error = sqlx::query(
        "UPDATE linggan_ai_batch_item_control SET lease_expires_at=clock_timestamp()+interval '30 seconds' WHERE item_ref=$1",
    ).bind(item_ref).execute(&mut *tx).await.unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().message(),
        "ai_item_stale_owner"
    );
    tx.rollback().await.unwrap();
    assert_eq!(recover_expired(&db, fence).await.unwrap(), 1);

    let item = claim_next(&db, fence).await.unwrap().unwrap();
    assert_eq!(item.item_ref, item_ref);
    let mut tx = fence.begin(&db, true).await.unwrap();
    item.renew_in(&mut tx, 2.0).await.unwrap();
    tx.commit().await.unwrap();
    let mut tx = fence.begin(&db, true).await.unwrap();
    assert!(!item.lock_for_topic_preparation_in(&mut tx).await.unwrap());
    sqlx::query("SELECT pg_sleep(2.1)")
        .execute(&mut *tx)
        .await
        .unwrap();
    item.refresh_dispatch_lease_in(&mut tx).await.unwrap();
    let bounded: bool = sqlx::query_scalar(
        "SELECT lease_expires_at-clock_timestamp() BETWEEN interval '28 seconds' AND interval '30 seconds' AND attempt_count=0 AND invocation_ref IS NULL FROM linggan_ai_batch_item_control WHERE item_ref=$1",
    ).bind(item_ref).fetch_one(&mut *tx).await.unwrap();
    assert!(
        bounded,
        "dispatch returns to the short lease without creating an invocation"
    );
    tx.rollback().await.unwrap();
    assert_eq!(recover_expired(&db, fence).await.unwrap(), 1);
}

async fn queue_topic(
    db: &Database,
    work: Uuid,
    collection_run: Option<Uuid>,
    comments: &str,
) -> Uuid {
    let command_ref = Uuid::new_v4();
    let mut command = Command::begin(
        db,
        command_ref,
        "synthetic_selected_topic",
        &json!({"work":work}),
    )
    .await
    .unwrap();
    let config: Uuid = sqlx::query_scalar(
        "SELECT current_config_ref FROM linggan_ai_task_setting WHERE task_key='topic_research'",
    )
    .fetch_one(&mut *command.tx)
    .await
    .unwrap();
    let run = Uuid::new_v4();
    let window = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_topic_research_run(run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations) VALUES($1,$2,$3,$4,scope_001_now(),$5)")
        .bind(run).bind(command_ref).bind(support::D).bind(vec![work]).bind(json!([config])).execute(&mut *command.tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_research_window(window_ref,run_ref,work_ref,input_hash,input_refs) VALUES($1,$2,$3,repeat('0',64),$4)")
        .bind(window).bind(run).bind(work).bind(json!({"executionMode":"single_pass","inputContract":"topic-map.core-source.v1","commentStudy":serde_json::from_str::<serde_json::Value>(comments).unwrap()})).execute(&mut *command.tx).await.unwrap();
    let inputs = vec![BatchInput {
        item_key: window.to_string(),
        input: InputRef::TopicResearch {
            window_ref: window,
            stage_number: 0,
            collection_run_ref: collection_run,
        },
    }];
    let hash = batch_store::input_hash(TaskKey::TopicResearch, &inputs, false).unwrap();
    let batch = batch_store::insert_batch(
        &mut command.tx,
        command_ref,
        TaskKey::TopicResearch,
        config,
        BatchKind::Automatic,
        &inputs,
        &hash,
    )
    .await
    .unwrap();
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await
            .unwrap();
    sqlx::query("INSERT INTO linggan_topic_research_stage(item_ref,window_ref,stage_number) VALUES($1,$2,0)")
        .bind(item).bind(window).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({"itemRef":item})).await.unwrap();
    item
}

async fn queue_l1(
    db: &Database,
    work: Uuid,
    collection_run: Option<Uuid>,
    kind: BatchKind,
) -> Uuid {
    let command_ref = Uuid::new_v4();
    let mut command = Command::begin(
        db,
        command_ref,
        "synthetic_selected_l1",
        &json!({"work":work}),
    )
    .await
    .unwrap();
    let config: Uuid = sqlx::query_scalar(
        "SELECT current_config_ref FROM linggan_ai_task_setting WHERE task_key='content_understanding'",
    )
    .fetch_one(&mut *command.tx)
    .await
    .unwrap();
    let request = Uuid::new_v4();
    let inputs = vec![BatchInput {
        item_key: request.to_string(),
        input: InputRef::ContentUnderstanding {
            request_ref: request,
            collection_run_ref: collection_run,
        },
    }];
    let task = TaskKey::ContentUnderstanding;
    let hash = batch_store::input_hash(task, &inputs, false).unwrap();
    let batch = batch_store::insert_batch(
        &mut command.tx,
        command_ref,
        task,
        config,
        kind,
        &inputs,
        &hash,
    )
    .await
    .unwrap();
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await
            .unwrap();
    sqlx::query("INSERT INTO linggan_content_understanding_request(request_ref,command_ref,domain_ref,work_ref,material_snapshot_identity,method_version,knowledge_cutoff,input_hash,input_manifest,task_config_ref,batch_ref,item_ref) VALUES($1,$2,$3,$4,$5,$6,scope_001_now(),$5,'{}',$7,$8,$9)")
        .bind(request).bind(command_ref).bind(support::D).bind(work).bind(hash).bind(crate::content_understanding::METHOD)
        .bind(config).bind(batch).bind(item).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({"itemRef":item})).await.unwrap();
    item
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn small_interactive_claims_take_priority_and_stop_at_two_running() {
    let (db, model) = support::setup("small_interactive_claim_priority").await;
    let model_config = Uuid::new_v4();
    sqlx::query("INSERT INTO linggan_model_config(config_ref,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,thinking_level) SELECT $1,model_ref,capability_ref,input_token_limit,output_token_limit,timeout_seconds,max_attempts,'high' FROM linggan_model_config WHERE config_ref=$2")
        .bind(model_config).bind(model).execute(db.pool()).await.unwrap();
    configure_tasks_for_test(&db, model_config).await;
    let automatic = queue_l1_batch(&db, BatchKind::Automatic, 1).await;
    let large = queue_l1_batch(&db, BatchKind::Interactive, 9).await;
    let small = queue_l1_batch(&db, BatchKind::Interactive, 8).await;
    let single = queue_l1_batch(&db, BatchKind::Interactive, 1).await;
    let owner = ExecutorSession::acquire(&db, "synthetic-priority", 4).await.unwrap();
    let claim = || claim_next(&db, owner.fence());

    let (first, second) = tokio::join!(claim(), claim());
    let first = first.unwrap().unwrap();
    let second = second.unwrap().unwrap();
    assert_eq!((first.batch_ref, second.batch_ref), (small, small));
    assert_eq!(claim().await.unwrap().unwrap().batch_ref, single);
    let older = claim().await.unwrap().unwrap();
    assert_eq!(older.batch_ref, automatic);
    older.skip_unattempted(&db, "synthetic_done").await.unwrap();
    let fifo = claim().await.unwrap().unwrap();
    assert_eq!(fifo.batch_ref, large);
    first.skip_unattempted(&db, "synthetic_done").await.unwrap();
    let resumed = claim().await.unwrap().unwrap();
    assert_eq!((resumed.batch_ref, resumed.position), (small, 2));

    fifo.skip_unattempted(&db, "synthetic_done").await.unwrap();
    let mut last = claim().await.unwrap().unwrap();
    for pos in 1..9 {
        assert_eq!((last.batch_ref, last.position), (large, pos));
        last.skip_unattempted(&db, "synthetic_done").await.unwrap();
        if pos < 8 {
            last = claim().await.unwrap().unwrap();
        }
    }
    assert!(claim().await.unwrap().is_none(), "a free slot cannot take a third item from the priority batch");
}

async fn queue_l1_batch(db: &Database, kind: BatchKind, count: usize) -> Uuid {
    let (task_config_ref, expected_task_revision): (Uuid, i64) = sqlx::query_as(
        "SELECT current_config_ref,revision FROM linggan_ai_task_setting WHERE task_key='content_understanding'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    batch_store::create_batch(
        db,
        &CreateBatch {
            command_ref: Uuid::new_v4(),
            task_key: TaskKey::ContentUnderstanding,
            expected_task_revision,
            task_config_ref,
            kind,
            items: (0..count)
                .map(|position| BatchInput {
                    item_key: position.to_string(),
                    input: InputRef::ContentUnderstanding {
                        request_ref: Uuid::new_v4(),
                        collection_run_ref: None,
                    },
                })
                .collect(),
        },
    )
    .await
    .unwrap()
    .batch_ref
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn daily_budget_defers_before_preparation_and_after_a_competing_reservation() {
    use super::super::{budget, preparation};
    use crate::ai_foundation::control_store::{Actor, ChangeControl, ControlScope, change_control};

    let (db, model) = support::setup("daily_budget_defers").await;
    configure_tasks_for_test(&db, model).await;
    let work = support::work(&db, "budget-work", "SYNTHETIC work").await;
    let l1_item = queue_l1(&db, work, None, BatchKind::Automatic).await;
    let l1_request: Uuid = sqlx::query_scalar(
        "SELECT request_ref FROM linggan_content_understanding_request WHERE item_ref=$1",
    )
    .bind(l1_item)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let owner = ExecutorSession::acquire(&db, "daily-budget-proof", 4)
        .await
        .unwrap();
    let claim = || claim_next(&db, owner.fence());
    claim()
        .await
        .unwrap()
        .unwrap()
        .skip_unattempted(&db, "synthetic_done")
        .await
        .unwrap();

    let consolidation = TaskKey::CommentProblemConsolidation;
    let comment = TaskKey::CommentUnderstanding;
    for task in [consolidation, comment] {
        let scope = ControlScope::Task(task);
        let revision =
            sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
                .bind(scope.key())
                .fetch_one(db.pool())
                .await
                .unwrap();
        change_control(
            &db,
            &ChangeControl {
                command_ref: Uuid::new_v4(),
                scope,
                expected_revision: revision,
                enabled: true,
                reason: "SYNTHETIC daily budget fixture".into(),
            },
            Actor::Human,
        )
        .await
        .unwrap();
    }

    sqlx::raw_sql(
        "CREATE TABLE proof_budget_clock (at timestamptz NOT NULL);
         INSERT INTO proof_budget_clock VALUES ('2026-12-08T15:59:59Z');
         CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE
             AS $$ SELECT at FROM proof_budget_clock $$;",
    )
    .execute(db.pool())
    .await
    .unwrap();

    let older = queue_budget_item(
        &db,
        model,
        consolidation,
        InputRef::CommentProblemConsolidation {
            domain_ref: support::D,
            pilot_batch_ref: None,
            judgment_only: false,
            evaluation_pairs: vec![],
        },
    )
    .await;
    let unit = Uuid::new_v4();
    let newer = queue_budget_item(
        &db,
        model,
        comment,
        InputRef::CommentResearchUnit { unit_ref: unit },
    )
    .await;
    sqlx::query("INSERT INTO linggan_comment_research_unit(unit_ref,item_ref,domain_ref,work_ref,l1_request_ref) VALUES($1,$2,$3,$4,$5)")
        .bind(unit).bind(newer).bind(support::D).bind(work).bind(l1_request).execute(db.pool()).await.unwrap();

    let item = claim().await.unwrap().unwrap();
    assert_eq!(item.item_ref, older);
    assert!(
        claim().await.unwrap().is_none(),
        "a running consolidation owns this domain"
    );
    budget::preflight(&db, &item).await.unwrap();

    // A different reservation commits after preflight. It fills the remaining allowance;
    // the second, authoritative check still rejects without creating an invocation.
    sqlx::query(
        "INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,state,
             reserved_tokens,charged_tokens,task_key,task_config_ref,quota_bucket,classification_source,
             dispatch_admitted_at,result,created_at)
         SELECT gen_random_uuid(),entry.connection_version_ref,entry.model_ref,model.config_ref,'analyze',repeat('a',64),'running',
                4000,4000,cfg.task_key,cfg.task_config_ref,'task_day','producer_v1',scope_001_now(),'{}',scope_001_now()
         FROM linggan_ai_task_config cfg JOIN linggan_model_config model ON model.config_ref=cfg.model_config_ref
         JOIN linggan_model_entry entry USING(model_ref) WHERE cfg.task_config_ref=$1"
    ).bind(item.task_config_ref).execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let error = budget::admit_in(&mut tx, consolidation, item.task_config_ref, 66_536)
        .await
        .unwrap_err();
    tx.rollback().await.unwrap();
    let ExecutorError::DailyBudgetExhausted { retry_at } =
        budget::preflight(&db, &item).await.unwrap_err()
    else {
        panic!("the frozen reservation must fail preflight after the other reservation commits");
    };
    assert!(
        matches!(&error, ExecutorError::DailyBudgetExhausted { retry_at: at } if at == &retry_at),
        "both checks should pick the same Shanghai midnight"
    );
    // Keep the same claim alive across the Shanghai boundary: a preflight pass
    // from the previous day must not cause the final check to use yesterday's ledger.
    sqlx::query("UPDATE proof_budget_clock SET at='2026-12-08T16:00:00Z'")
        .execute(db.pool()).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let admitted = budget::admit_in(&mut tx, consolidation, item.task_config_ref, 66_536)
        .await.unwrap();
    let admitted_next_day: bool = sqlx::query_scalar(
        "SELECT linggan_ai_budget_day($1::text::timestamptz)=date '2026-12-09'",
    ).bind(admitted).fetch_one(&mut *tx).await.unwrap();
    assert!(admitted_next_day);
    tx.rollback().await.unwrap();
    sqlx::query("UPDATE proof_budget_clock SET at='2026-12-08T15:59:59Z'")
        .execute(db.pool()).await.unwrap();
    preparation::handle(&db, &item, error).await.unwrap();
    let waiting: bool = sqlx::query_scalar(
        "SELECT state='pending' AND next_attempt_at='2026-12-08T16:00:00Z' AND wait_reason='daily_budget_exhausted'
                AND attempt_count=0 AND invocation_ref IS NULL AND lease_token IS NULL
         FROM linggan_ai_batch_item_control WHERE item_ref=$1"
    ).bind(older).fetch_one(db.pool()).await.unwrap();
    assert!(waiting);
    let claimed = claim().await.unwrap().unwrap();
    assert_eq!(claimed.item_ref, newer);
    claimed.defer(&db, "synthetic_other_reason").await.unwrap();
    let ordinary: bool = sqlx::query_scalar(
        "SELECT wait_reason='synthetic_other_reason' AND next_attempt_at BETWEEN clock_timestamp()+interval '3 seconds'
             AND clock_timestamp()+interval '5 seconds' FROM linggan_ai_batch_item_control WHERE item_ref=$1"
    ).bind(newer).fetch_one(db.pool()).await.unwrap();
    assert!(
        ordinary,
        "other preparation deferrals still use five seconds"
    );

    sqlx::query("UPDATE proof_budget_clock SET at='2026-12-08T15:59:59.999Z'")
        .execute(db.pool())
        .await
        .unwrap();
    // The competing item can be eligible here depending on wall clock, so turn off
    // only its task in this synthetic fixture before checking the older deadline.
    let scope = ControlScope::Task(comment);
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
        .bind(scope.key())
        .fetch_one(db.pool())
        .await
        .unwrap();
    change_control(
        &db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope,
            expected_revision: revision,
            enabled: false,
            reason: "SYNTHETIC isolate the deferred item".into(),
        },
        Actor::Human,
    )
    .await
    .unwrap();
    assert!(claim().await.unwrap().is_none());
    sqlx::query("UPDATE proof_budget_clock SET at='2026-12-08T16:00:00Z'")
        .execute(db.pool())
        .await
        .unwrap();
    let resumed = claim().await.unwrap().unwrap();
    assert_eq!(resumed.item_ref, older);
    budget::preflight(&db, &resumed).await.unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let admitted = budget::admit_in(&mut tx, consolidation, resumed.task_config_ref, 66_536)
        .await
        .unwrap();
    let same_day: bool =
        sqlx::query_scalar("SELECT linggan_ai_budget_day($1::text::timestamptz)=date '2026-12-09'")
            .bind(admitted)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert!(same_day);
    tx.rollback().await.unwrap();
    let appeared: i64 =
        sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation WHERE batch_ref=$1")
            .bind(resumed.batch_ref)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(appeared, 0);
}

async fn queue_budget_item(db: &Database, model: Uuid, task: TaskKey, input: InputRef) -> Uuid {
    let config = Uuid::new_v4();
    let batch = Uuid::new_v4();
    let item = Uuid::new_v4();
    let command_ref = Uuid::new_v4();
    let mut command = Command::begin(db, command_ref, "synthetic_budget_fixture", &json!({}))
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,execution_contract,
             material_columns,budget_mode,daily_token_limit,origin,prompt_version_ref)
         SELECT $1,cfg.task_key,$2,cfg.execution_contract,cfg.material_columns,'capped',70000,'seed',cfg.prompt_version_ref
         FROM linggan_ai_task_config cfg JOIN linggan_ai_task_setting s ON s.current_config_ref=cfg.task_config_ref
         WHERE s.task_key=$3"
    ).bind(config).bind(model).bind(task.as_str()).execute(&mut *command.tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref,created_at)
         VALUES($1,$2,$3,'automatic',repeat('b',64),1,$4,scope_001_now()+
           CASE WHEN $2='comment_understanding' THEN interval '1 millisecond' ELSE interval '0' END)"
    ).bind(batch).bind(task.as_str()).bind(config).bind(command_ref).execute(&mut *command.tx).await.unwrap();
    sqlx::query("INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref) VALUES($1,$2,0,'fixture',$3)")
        .bind(item).bind(batch).bind(sqlx::types::Json(input)).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({ "batchRef":batch })).await.unwrap();
    item
}
