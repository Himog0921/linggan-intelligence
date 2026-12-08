use super::{Database, Env, Uuid, environment, published_work_with_l1, support};
use crate::ai_foundation::{
    TaskKey,
    comment_understanding::automation::{self, Cadence, Change},
    control_store::{Actor, ChangeControl, ControlScope, change_control},
};

async fn scheduled_transport_fixture() -> (Env, Uuid) {
    let env = environment("cu_scheduled_transport", "comment_transport_reentry").await;
    let l1: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    for work in ["network", "interrupted", "partial", "unresolved"] {
        published_work_with_l1(&env, work, l1).await;
    }
    automation::change(
        &env.db,
        &Change {
            domain_ref: support::D,
            command_ref: Uuid::new_v4(),
            expected_revision: 0,
            enabled: true,
            auto_submit: Some(true),
            cadence: None,
            interval_minutes: None,
            minute_of_day: 540,
            time_zone: "Asia/Shanghai".to_owned(),
            selection_limit: 10,
        },
    )
    .await
    .unwrap();
    for (work, id, text) in [
        (
            "network",
            "network",
            "孩子需要提醒才能写。REENTRY_NETWORK_FAILURE",
        ),
        (
            "interrupted",
            "interrupted",
            "孩子需要提醒才能写。REENTRY_STREAM_FAILURE",
        ),
        ("partial", "accepted", "孩子需要提醒才能写。"),
        ("partial", "omitted", "孩子需要提醒才能写。MISSING"),
        (
            "unresolved",
            "unresolved",
            "孩子需要提醒才能写。REENTRY_NETWORK_FAILURE",
        ),
    ] {
        env.comment(work, id, text, id).await;
    }
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now()")
        .execute(env.db.pool())
        .await
        .unwrap();
    automation::tick(&env.db).await.unwrap();
    let original: Uuid = sqlx::query_scalar(
        "SELECT DISTINCT submitted_batch_ref FROM linggan_comment_research_selection_target",
    )
    .fetch_one(env.db.pool())
    .await
    .unwrap();
    env.settle(original).await;
    mark_unknown(&env.db, original).await;
    (env, original)
}

async fn mark_unknown(db: &Database, original: Uuid) {
    // Seed an unresolved recorded send in the isolated schema. Retain the same raw
    // provider failure code so the test proves that the unknown dispatch blocks re-entry.
    let mut tx = db.pool().begin().await.unwrap();
    let invocation: Uuid = sqlx::query_scalar(
        "SELECT receipt.invocation_ref
         FROM linggan_comment_research_request request
         JOIN linggan_material_comment material ON material.material_ref=request.source_ref
         JOIN linggan_comment_research_result receipt USING(request_ref)
         WHERE request.batch_ref=$1 AND material.comment_external_id='unresolved'",
    )
    .bind(original)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE linggan_model_invocation SET dispatch_state='unknown',failure_code='ai_dispatch_unknown'
         WHERE invocation_ref=$1",
    )
    .bind(invocation)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("UPDATE linggan_ai_batch_item_control SET failure_code='ai_dispatch_unknown' WHERE invocation_ref=$1")
        .bind(invocation)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL and synthetic loopback provider only"]
async fn scheduled_transport_failures_reenter_once_at_the_next_eligible_selection() {
    let (env, original) = scheduled_transport_fixture().await;
    let receipts: Vec<(String, String, String, i32, Option<String>, bool)> = sqlx::query_as(
        "SELECT t.comment_external_id,i.dispatch_state,c.state,c.attempt_count,
                i.result->>'failureCode',x.result IS NOT NULL
         FROM linggan_comment_research_selection_target t
         JOIN linggan_comment_research_request r ON r.batch_ref=t.submitted_batch_ref
              AND r.domain_ref=t.domain_ref AND r.work_ref=t.work_ref AND r.source_ref=t.source_ref
         JOIN linggan_comment_research_unit_target ut USING(request_ref)
         JOIN linggan_comment_research_unit u USING(unit_ref)
         JOIN linggan_ai_batch_item_control c ON c.item_ref=u.item_ref
         JOIN linggan_model_invocation i ON i.invocation_ref=c.invocation_ref
         JOIN linggan_comment_research_result x USING(request_ref)
         WHERE t.submitted_batch_ref=$1
         ORDER BY t.comment_external_id",
    )
    .bind(original)
    .fetch_all(env.db.pool())
    .await
    .unwrap();
    assert_eq!(
        receipts
            .iter()
            .map(|(id, dispatch, state, attempts, reason, result)| {
                (
                    id.as_str(),
                    dispatch.as_str(),
                    state.as_str(),
                    *attempts,
                    reason.as_deref(),
                    *result,
                )
            })
            .collect::<Vec<_>>(),
        [
            ("accepted", "started", "succeeded", 1, None, true),
            (
                "interrupted",
                "started",
                "failed",
                1,
                Some("provider_stream_interrupted"),
                false,
            ),
            (
                "network",
                "started",
                "failed",
                1,
                Some("provider_network_error"),
                false,
            ),
            ("omitted", "started", "succeeded", 1, None, false),
            (
                "unresolved",
                "unknown",
                "failed",
                1,
                Some("provider_network_error"),
                false
            ),
        ],
    );
    assert_eq!(
        env.unit_requests()
            .iter()
            .filter(|request| request["contract"] == "comment-understanding.v1")
            .count(),
        4
    );

    // The saved Core is enough for this proof. Stop unrelated L1 claims before
    // moving the test clock through later selection days.
    let scope = ControlScope::Task(TaskKey::ContentUnderstanding);
    let revision = sqlx::query_scalar("SELECT revision FROM linggan_ai_control WHERE scope_key=$1")
        .bind(scope.key())
        .fetch_one(env.db.pool())
        .await
        .unwrap();
    change_control(
        &env.db,
        &ChangeControl {
            command_ref: Uuid::new_v4(),
            scope,
            expected_revision: revision,
            enabled: false,
            reason: "Synthetic test clock advances after the saved Core".to_owned(),
        },
        Actor::Human,
    )
    .await
    .unwrap();

    sqlx::raw_sql(
        "CREATE TABLE comment_retry_clock AS
           SELECT (date_trunc('day',scope_001_now() AT TIME ZONE 'Asia/Shanghai') + interval '1 day 9 hours')
             AT TIME ZONE 'Asia/Shanghai' AS now_at;
         CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE
           AS $$ SELECT now_at FROM comment_retry_clock $$;",
    )
    .execute(env.db.pool())
    .await
    .unwrap();

    let mut setting = Change {
        domain_ref: support::D,
        command_ref: Uuid::new_v4(),
        expected_revision: 1,
        enabled: true,
        auto_submit: Some(true),
        cadence: Some(Cadence::Incremental),
        interval_minutes: Some(10),
        minute_of_day: 540,
        time_zone: "Asia/Shanghai".to_owned(),
        selection_limit: 1,
    };
    automation::change(&env.db, &setting).await.unwrap();
    run_next_slot(&env.db).await;
    let first = retry_batches(&env.db).await;
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].0, "network");
    assert_ne!(first[0].1, original);
    env.settle(first[0].1).await;

    // The remaining failed comment is eligible, but the first retry consumed today's limit.
    sqlx::query("UPDATE comment_retry_clock SET now_at=now_at+interval '20 minutes'")
        .execute(env.db.pool())
        .await
        .unwrap();
    run_next_slot(&env.db).await;
    assert_eq!(retry_batches(&env.db).await, first);

    // The next daily list can use its own quota. The already re-entered network failure
    // cannot come back a second time even though its retry also failed.
    sqlx::query("UPDATE comment_retry_clock SET now_at=now_at+interval '1 day'")
        .execute(env.db.pool())
        .await
        .unwrap();
    setting.command_ref = Uuid::new_v4();
    setting.expected_revision = 2;
    setting.cadence = Some(Cadence::Daily);
    automation::change(&env.db, &setting).await.unwrap();
    run_next_slot(&env.db).await;
    let retries = retry_batches(&env.db).await;
    assert_eq!(retries.len(), 2);
    assert_eq!(retries[0].0, "interrupted");
    assert_ne!(retries[0].1, original);
    assert_eq!(retries[1], first[0]);
    env.settle(retries[0].1).await;

    sqlx::query("UPDATE comment_retry_clock SET now_at=now_at+interval '1 day'")
        .execute(env.db.pool())
        .await
        .unwrap();
    run_next_slot(&env.db).await;
    assert_eq!(retry_batches(&env.db).await, retries);
    let historical: Vec<(String, Uuid)> = sqlx::query_as(
        "SELECT comment_external_id,submitted_batch_ref FROM linggan_comment_research_selection_target
         WHERE NOT is_retry AND submission_state='submitted' ORDER BY comment_external_id",
    )
    .fetch_all(env.db.pool())
    .await
    .unwrap();
    assert_eq!(
        historical,
        [
            "accepted",
            "interrupted",
            "network",
            "omitted",
            "unresolved"
        ]
        .map(|id| (id.to_owned(), original))
    );
    let retry_attempts: Vec<(i32, String)> = sqlx::query_as(
        "SELECT attempt_count,control.state FROM linggan_ai_batch_item item
         JOIN linggan_ai_batch_item_control control USING(item_ref)
         WHERE item.batch_ref=ANY($1)",
    )
    .bind(retries.iter().map(|(_, batch)| *batch).collect::<Vec<_>>())
    .fetch_all(env.db.pool())
    .await
    .unwrap();
    assert_eq!(retry_attempts, vec![(1, "failed".to_owned()); 2]);
    assert_eq!(
        env.unit_requests()
            .iter()
            .filter(|request| request["contract"] == "comment-understanding.v1")
            .count(),
        6
    );
    env.endpoint.finish().await;
}

async fn run_next_slot(db: &Database) {
    sqlx::query("UPDATE linggan_comment_research_automation SET next_run_at=scope_001_now()")
        .execute(db.pool())
        .await
        .unwrap();
    automation::tick(db).await.unwrap();
}

async fn retry_batches(db: &Database) -> Vec<(String, Uuid)> {
    sqlx::query_as(
        "SELECT comment_external_id,submitted_batch_ref FROM linggan_comment_research_selection_target
         WHERE is_retry ORDER BY comment_external_id",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}
