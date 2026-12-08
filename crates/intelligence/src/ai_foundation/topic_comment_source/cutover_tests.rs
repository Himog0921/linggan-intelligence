//! Run the author and comment producers together through a saved-source cutover.
use super::*;
use crate::ai_foundation::content_understanding::topic_tests::{
    configure_tasks_for_test, seed_core,
};

async fn pending(db: &Database) -> Vec<(Uuid, Uuid)> {
    sqlx::query_as(
        "SELECT s.item_ref,b.task_config_ref FROM linggan_topic_research_stage s
        JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref)
        JOIN linggan_ai_batch_item_control ctl USING(item_ref) WHERE ctl.state='pending'",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "isolated PostgreSQL; real saved author and comment, no model calls"]
async fn author_and_comment_automatic_cutover_reentry() {
    let (db, model) = support::setup("assignment_cutover_reentry").await;
    configure_tasks_for_test(&db, model).await;
    sqlx::query("INSERT INTO linggan_model_egress_event(event_ref,endpoint_ref,task_key,material_class,allowed,actor_kind,reason)
       SELECT gen_random_uuid(),cap.endpoint_ref,'topic_research','comment_material',true,'human','synthetic fixture'
       FROM linggan_model_config c JOIN linggan_model_capability cap USING(capability_ref) WHERE c.config_ref=$1")
       .bind(model).execute(db.pool()).await.unwrap();
    let current: Uuid = sqlx::query_scalar(
        "SELECT current_config_ref FROM linggan_ai_task_setting WHERE task_key='topic_research'",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let old:Uuid=sqlx::query_scalar("INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,
        execution_contract,material_columns,budget_mode,origin,prompt_version_ref)
        SELECT gen_random_uuid(),c.task_key,c.model_config_ref,c.execution_contract,c.material_columns,c.budget_mode,
          'seed',p.version_ref FROM linggan_ai_task_config c JOIN linggan_ai_prompt_version p ON p.task_key=c.task_key
          AND p.version_no=1 WHERE c.task_config_ref=$1 RETURNING task_config_ref").bind(current).fetch_one(db.pool()).await.unwrap();
    async fn select_config(db: &Database, id: Uuid) {
        sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key='topic_research'")
            .bind(id).execute(db.pool()).await.unwrap();
    }
    select_config(&db, old).await;
    let work = support::work(&db, "dossier-note", "用于测试作者核心和评论观点的独立队列").await;
    seed_core(&db, work, model, false).await;
    let raw = "孩子每天开始作业前需要提醒。我喜欢蓝色笔盒。";
    let comment = support::comments::comment_with_author(
        &db,
        "dossier-note",
        "comment-one",
        raw,
        Some("reader"),
        "2026-10-14T00:00:00Z",
    )
    .await;
    seed_semantic(&db, model, work, comment, raw, false).await;
    // Include an old zero-attempt control accompanied by immutable dispatch evidence.
    let blocked_work = support::work(&db, "historical-receipt", "已有派发证据的旧任务").await;
    seed_core(&db, blocked_work, model, false).await;
    automation::change(
        &db,
        &automation::Change {
            command_ref: Uuid::new_v4(),
            domain_ref: support::D,
            expected_revision: 0,
            enabled: true,
        },
    )
    .await
    .unwrap();
    assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 3);
    assert!(pending(&db).await.iter().all(|(_, c)| *c == old));
    let blocked:Uuid=sqlx::query_scalar("SELECT item_ref FROM linggan_topic_research_stage JOIN linggan_topic_research_window USING(window_ref) WHERE work_ref=$1")
       .bind(blocked_work).fetch_one(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_topic_research_dispatch(item_ref,invocation_ref,context) VALUES($1,$2,'{}')")
       .bind(blocked).bind(invocation(&db,model).await).execute(db.pool()).await.unwrap();
    sqlx::query("UPDATE linggan_ai_batch_item_control SET state='skipped',usable=false,failure_code='task_retired',
       finished_at=scope_001_now()-interval '2 minutes' WHERE item_ref IN(SELECT item_ref FROM linggan_topic_research_stage)")
       .execute(db.pool()).await.unwrap();
    assert_eq!(
        automation::tick(&db, &mut None).await.unwrap(),
        0,
        "no compatible current setting"
    );
    select_config(&db, current).await;
    assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 2);
    let next = pending(&db).await;
    assert_eq!(next.len(), 2);
    let configs: Vec<(bool, Uuid)> = sqlx::query_as(
        "SELECT i.input_ref->>'kind'='topic_assignment_unit',b.task_config_ref
         FROM linggan_ai_batch_item i JOIN linggan_ai_batch b USING(batch_ref)
         WHERE i.item_ref=ANY($1) ORDER BY 1",
    )
    .bind(next.iter().map(|(item, _)| *item).collect::<Vec<_>>())
    .fetch_all(db.pool())
    .await
    .unwrap();
    assert_eq!(configs[1], (true, current));
    assert!(!configs[0].0);
    let matches_legacy: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_topic_research_v2_config v
         JOIN linggan_ai_task_config cfg USING(task_config_ref)
         JOIN linggan_ai_task_config active ON active.task_config_ref=$2
         WHERE v.task_config_ref=$1
           AND cfg.model_config_ref=active.model_config_ref
           AND cfg.budget_mode=active.budget_mode)",
    )
    .bind(configs[0].1)
    .bind(current)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(matches_legacy);
    assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 0);
    let executor =
        crate::ai_foundation::executor::ExecutorSession::acquire(&db, "synthetic-cutover", 4)
            .await
            .unwrap();
    let mut returned = Vec::new();
    for (item, _) in &next {
        let inv = fail_item(&db, *item, model, &executor, "ai_dispatch_unknown").await;
        sqlx::query("INSERT INTO linggan_topic_research_dispatch(item_ref,invocation_ref,context) VALUES($1,$2,'{}')")
            .bind(item).bind(inv).execute(db.pool()).await.unwrap();
        returned.push((*item, inv));
    }
    assert_eq!(
        automation::tick(&db, &mut None).await.unwrap(),
        0,
        "unresolved sends"
    );
    for (item, inv) in &returned {
        sqlx::query("INSERT INTO linggan_ai_returned_response(item_ref,invocation_ref,publication,response,lease_token)
            VALUES($1,$2,'{}',$3,gen_random_uuid())").bind(item).bind(inv).bind(&b"synthetic"[..]).execute(db.pool()).await.unwrap();
    }
    assert_eq!(
        automation::tick(&db, &mut None).await.unwrap(),
        0,
        "returned but awaiting settlement"
    );
    for (_, inv) in &returned {
        sqlx::query("UPDATE linggan_ai_returned_response SET local_state='failed',local_failure_code='topic_catalog_changed',
            reconciled_at=scope_001_now() WHERE invocation_ref=$1").bind(inv).execute(db.pool()).await.unwrap();
    }
    assert_eq!(
        automation::tick(&db, &mut None).await.unwrap(),
        0,
        "missing corresponding stage result"
    );
    for (item, inv) in &returned {
        sqlx::query("INSERT INTO linggan_topic_research_stage_result(item_ref,invocation_ref,failure_code) VALUES($1,$2,'topic_catalog_changed')")
            .bind(item).bind(inv).execute(db.pool()).await.unwrap();
    }
    assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 2);
    for _ in 0..3 {
        assert_eq!(automation::tick(&db, &mut None).await.unwrap(), 0);
    }
    let original_unknown:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_ai_batch_item_control c JOIN linggan_model_invocation i USING(invocation_ref) WHERE c.failure_code='ai_dispatch_unknown' AND i.failure_code=c.failure_code")
        .fetch_one(db.pool()).await.unwrap();
    assert_eq!(original_unknown, 2);
    assert_eq!(pending(&db).await.len(), 2);
}
