use crate::ai_foundation::control_store::{Actor, ChangeControl, ControlScope, change_control};
use super::*;
use crate::{
    ai_foundation::{
        batch_store::{self, BatchInput, BatchKind},
        executor::ExecutorSession,
        store::{Command, FoundationError},
    },
    insights::research::dispatch::Lane,
};

#[allow(dead_code)]
#[path = "../../topic_map_research/tests/saved_source_fixture.rs"]
mod support;

#[tokio::test]
#[ignore = "owned PostgreSQL only, no adapter or model calls"]
async fn legacy_research_queue_closes_every_old_input_and_leaves_insights_claimable() {
    let (db, _) = support::setup("legacy_research_queue_retirement").await;
    // Test the cutover even when all shared task switches are on. Dedicated
    // legacy tasks may already be retired by their migration.
    for scope in [
        ControlScope::Global,
        ControlScope::Executor,
        ControlScope::Task(TaskKey::TopicResearch),
        ControlScope::Task(TaskKey::ContentUnderstandingDeep),
        ControlScope::Task(TaskKey::CommentUnderstanding),
    ] {
        let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
            .bind(scope.key()).fetch_one(db.pool()).await.unwrap();
        change_control(&db, &ChangeControl {
            command_ref: Uuid::new_v4(), scope, expected_revision: revision, enabled: true,
            reason: "SYNTHETIC fixture only".into(),
        }, Actor::Human).await.unwrap();
    }
    let reference = Uuid::new_v4();
    let legacy = [
        InputRef::ContentUnderstanding { request_ref: reference, collection_run_ref: None },
        InputRef::ContentUnderstandingDeep { request_ref: reference },
        InputRef::CommentResearchUnit { unit_ref: reference },
        InputRef::CommentProblemConsolidation {
            domain_ref: reference,
            pilot_batch_ref: None,
            judgment_only: false,
            evaluation_pairs: vec![],
        },
        InputRef::TopicAssignmentUnit { unit_ref: reference, collection_run_ref: None },
        InputRef::TopicWorkResearchPoints { request_ref: reference, collection_run_ref: None },
    ];
    for (task, input) in LEGACY_RESEARCH_TASKS.into_iter().zip(legacy) {
        assert_legacy_submission_denied(&db, task, &input).await;
        seed_historical_pending(&db, task, input).await;
    }
    let old_topic = InputRef::TopicResearch {
        window_ref: reference, stage_number: 0, collection_run_ref: None,
    };
    assert_legacy_submission_denied(&db, TaskKey::TopicResearch, &old_topic).await;
    seed_historical_pending(&db, TaskKey::TopicResearch, old_topic).await;

    let owner = ExecutorSession::acquire(&db, "synthetic-legacy-retirement", 4)
        .await
        .unwrap();
    let fence = owner.fence();
    assert!(claim_next(&db, fence).await.unwrap().is_none());

    let mut insights_items = Vec::new();
    for lane in [Lane::WorkL2, Lane::CommentUnit, Lane::CommentDiscovery] {
        let item = seed_historical_pending(
            &db,
            lane.task(),
            InputRef::InsightsResearch { job_ref: Uuid::new_v4(), lane },
        ).await;
        insights_items.push(item);
    }

    retire_legacy_research(&db, fence).await.unwrap();
    let retired: (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE c.state='skipped' AND c.failure_code='legacy_research_retired'
           AND c.attempt_count=0 AND c.invocation_ref IS NULL),
         count(*) FILTER (WHERE bc.state='completed')
         FROM linggan_ai_batch_item i JOIN linggan_ai_batch_item_control c USING(item_ref)
         JOIN linggan_ai_batch_control bc USING(batch_ref)
         WHERE input_ref->>'kind' IS DISTINCT FROM 'insights_research'",
    ).fetch_one(db.pool()).await.unwrap();
    assert_eq!(retired, (7, 7));
    for _ in 0..3 {
        let claimed = claim_next(&db, fence).await.unwrap().unwrap();
        assert!(matches!(claimed.input, InputRef::InsightsResearch { .. }));
        assert!(insights_items.contains(&claimed.item_ref));
    }
    let calls: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(calls, 0);
}

async fn assert_legacy_submission_denied(db: &Database, task: TaskKey, input: &InputRef) {
    let mut tx = db.pool().begin().await.unwrap();
    let result = batch_store::insert_batch(
        &mut tx, Uuid::new_v4(), task, Uuid::nil(), BatchKind::Interactive,
        &[BatchInput { item_key: "legacy".into(), input: input.clone() }], &"a".repeat(64),
    ).await;
    assert!(matches!(
        result,
        Err(FoundationError::AdmissionDenied(reasons)) if reasons == ["legacy_research_retired"]
    ));
}

async fn seed_historical_pending(db: &Database, task: TaskKey, input: InputRef) -> Uuid {
    let command_ref = Uuid::new_v4();
    let batch = Uuid::new_v4();
    let item = Uuid::new_v4();
    let mut command = Command::begin(db, command_ref, "synthetic_frozen_queue", &input)
        .await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
         SELECT $1,task_key,current_config_ref,'interactive',repeat('a',64),1,$2
         FROM linggan_ai_task_setting WHERE task_key=$3",
    ).bind(batch).bind(command_ref).bind(task.as_str()).execute(&mut *command.tx).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
         VALUES($1,$2,0,'synthetic',$3)",
    ).bind(item).bind(batch).bind(json!(input)).execute(&mut *command.tx).await.unwrap();
    command.finish(json!({"synthetic": item})).await.unwrap();
    item
}
