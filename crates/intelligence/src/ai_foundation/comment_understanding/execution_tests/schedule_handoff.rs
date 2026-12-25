use super::{environment, selection, support};
use crate::insights::{
    advance,
    research::{
        schedule,
        write::{PolicyCommand, WriteOutcome, record_policy},
    },
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

async fn opt_in(db: &Database) {
    let actor:Uuid=sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),'comment-reuse-test@example.invalid','合成管理员','admin','active','fixture',scope_001_now())
         RETURNING member_ref",
    ).fetch_one(db.pool()).await.unwrap();
    assert!(matches!(
        record_policy(
            db,
            &PolicyCommand {
                event_key: "comment-reuse-test".into(),
                domain_ref: support::D,
                actor_ref: actor,
                previous_policy_ref: None,
                purpose: "operating".into(),
                read_enabled: true,
                dispatch_enabled: false,
                reason: "隔离旧结果验证".into(),
            }
        )
        .await
        .unwrap(),
        WriteOutcome::Accepted(_)
    ));
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(support::D).execute(db.pool()).await.unwrap();
}

async fn rows(db: &Database) -> Vec<(String, String, Value)> {
    sqlx::query_as(
        "SELECT target_key,state,detail->'legacy' FROM insights_research_need
         WHERE lane='B' AND state NOT IN ('superseded','cancelled') ORDER BY target_key",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector and local synthetic provider"]
async fn schedule_reuses_old_comment_outcomes_and_keeps_per_target_failures() {
    let env = environment("cu_p11_handoff", "normal").await;
    let db = &env.db;
    advance(db, None).await.unwrap();
    let l1_model: Uuid = sqlx::query_scalar(
        "SELECT config_ref FROM linggan_model_config ORDER BY created_at LIMIT 1",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    let external = "p11-handoff-note";
    let work = env.work_with_l1(external, l1_model).await;
    advance(db, None).await.unwrap();
    opt_in(db).await;
    let mut selected = Vec::new();
    for (key, text) in [
        ("01-signals", "我家孩子每天都要提醒才动笔"),
        ("02-no-signal", "点合成咨询入口联系助理"),
        ("03-failed", "MISSING 也要提醒"),
    ] {
        selected.push(selection(
            work,
            env.comment(external, key, text, "independent-reader").await,
        ));
    }
    let (_, batch) = env.run(&selected, false).await;
    schedule::tick(db, Some(support::D)).await.unwrap();
    let joined = rows(db).await;
    assert_eq!(joined.len(), 3);
    for (_, state, legacy) in &joined {
        assert_eq!(state, "joined");
        assert!(legacy["request_ref"].is_string());
        assert!(legacy["target_alias"].is_string());
        assert_eq!(legacy["outcome"], Value::Null);
    }
    env.settle(batch).await;
    let model_count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    schedule::tick(db, Some(support::D)).await.unwrap();
    let settled = rows(db).await;
    assert_eq!(settled[0].1, "reused");
    assert_eq!(settled[0].2["outcome"], "signals");
    assert!(settled[0].2["invocation_ref"].is_string());
    assert_eq!(settled[1].1, "reused");
    assert_eq!(settled[1].2["outcome"], "no_signal");
    assert_eq!(settled[1].2["reason_code"], "promotion");
    assert_eq!(settled[2].1, "failed");
    assert_eq!(settled[2].2["failure_code"], "target_missing");
    assert_eq!(settled[2].2["outcome"], Value::Null);

    support::comments::comment_with_author(
        db,
        external,
        "01-signals",
        "原来的困难不是提醒，是看不清题目。",
        Some("independent-reader"),
        "2026-10-15T00:00:00Z",
    )
    .await;
    schedule::tick(db, Some(support::D)).await.unwrap();
    let revised = rows(db).await;
    assert_eq!(revised[0].1, "handed_off");
    assert_eq!(revised[0].2["outcome"], json!(null));
    assert_eq!(revised[1], settled[1]);
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM linggan_model_invocation")
            .fetch_one(db.pool())
            .await
            .unwrap(),
        model_count
    );
}
