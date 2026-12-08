use super::{Database, Uuid, json, support};
use crate::ai_foundation::{
    comment_understanding::automation::{self, Cadence, Change},
    store::FoundationError,
};

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn incremental_selections_share_the_cutoff_and_quota_until_the_original_midnight() {
    let (db, _) = support::setup("cu_incremental_selections").await;
    let domain = support::D;
    support::work(&db, "incremental-work", "合成正文").await;
    sqlx::raw_sql(
        "CREATE TABLE incremental_proof_clock (now_at timestamptz NOT NULL);
         INSERT INTO incremental_proof_clock VALUES ('2027-03-14T08:00:00Z');
         CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE
             AS $$ SELECT now_at FROM incremental_proof_clock $$;",
    )
    .execute(db.pool())
    .await
    .unwrap();

    let mut config = Change {
        command_ref: Uuid::new_v4(),
        domain_ref: domain,
        expected_revision: 0,
        enabled: true,
        auto_submit: Some(false),
        cadence: Some(Cadence::Incremental),
        interval_minutes: Some(10),
        minute_of_day: 540,
        time_zone: "America/Los_Angeles".into(),
        selection_limit: 2,
    };
    assert!(matches!(
        automation::change(&db, &config).await,
        Err(FoundationError::Invalid)
    ));
    config.command_ref = Uuid::new_v4();
    config.auto_submit = Some(true);
    let receipt = automation::change(&db, &config).await.unwrap();
    assert_eq!(receipt["cadence"], "incremental");
    assert_eq!(receipt["intervalMinutes"], 10);
    assert_eq!(receipt["quotaTimeZoneEffectiveAt"], json!(null));
    let on_time = comment(&db, "on-time").await;
    set_clock(&db, "2027-03-14T08:04:00Z").await;
    let next_slot = comment(&db, "next-slot").await;
    set_clock(&db, "2027-03-14T08:05:00Z").await;
    let next_day = comment(&db, "next-day").await;

    set_clock(&db, "2027-03-14T08:09:59Z").await;
    automation::generate(&db).await.unwrap();
    assert!(selected(&db).await.is_empty());

    // The scanner is late. The window still ends ten minutes before the scheduled slot.
    set_clock(&db, "2027-03-14T08:15:00Z").await;
    let (first, competing) = tokio::join!(automation::generate(&db), automation::generate(&db));
    first.unwrap();
    competing.unwrap();
    assert_eq!(selected(&db).await, [on_time]);
    let cache: Vec<Uuid> = sqlx::query_scalar("SELECT source_ref FROM linggan_comment_clean_cache")
        .fetch_all(db.pool())
        .await
        .unwrap();
    assert_eq!(cache, [on_time]);

    set_clock(&db, "2027-03-14T08:25:00Z").await;
    automation::generate(&db).await.unwrap();
    assert_eq!(selected(&db).await, [on_time, next_slot]);

    set_clock(&db, "2027-03-14T22:00:00Z").await;
    config.command_ref = Uuid::new_v4();
    config.expected_revision = 1;
    config.time_zone = "Asia/Shanghai".into();
    let changed = automation::change(&db, &config).await.unwrap();
    let original_midnight: String =
        sqlx::query_scalar("SELECT to_jsonb('2027-03-15T07:00:00Z'::timestamptz) #>> '{}'")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(changed["quotaTimeZoneEffectiveAt"], original_midnight);

    // UTC and the requested timezone have now crossed midnight. The old quota still applies.
    set_clock(&db, "2027-03-15T06:55:00Z").await;
    automation::generate(&db).await.unwrap();
    assert_eq!(selected(&db).await, [on_time, next_slot]);

    set_clock(&db, "2027-03-15T07:05:00Z").await;
    automation::generate(&db).await.unwrap();
    assert_eq!(selected(&db).await, [on_time, next_slot, next_day]);
    let setting = automation::read(&db, domain, None).await.unwrap();
    assert_eq!(setting["setting"]["quotaTimeZoneEffectiveAt"], json!(null));
    assert_eq!(setting["selections"].as_array().unwrap().len(), 3);

    // With room left but no new comments, this slot advances without creating an empty selection.
    set_clock(&db, "2027-03-15T07:15:00Z").await;
    automation::generate(&db).await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_comment_research_selection")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(count, 3);
    let on_schedule: bool = sqlx::query_scalar(
        "SELECT next_run_at=scope_001_now()+interval '10 minutes' FROM linggan_comment_research_automation",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(on_schedule);

    config.command_ref = Uuid::new_v4();
    config.expected_revision = 2;
    config.enabled = false;
    config.auto_submit = None;
    config.cadence = None;
    config.interval_minutes = None;
    let paused = automation::change(&db, &config).await.unwrap();
    assert_eq!(paused["cadence"], "incremental");
    assert_eq!(paused["intervalMinutes"], 10);
    assert_eq!(paused["autoSubmit"], false);
    assert_eq!(paused["nextRunAt"], json!(null));
    config.enabled = true;
    config.expected_revision = 3;
    config.command_ref = Uuid::new_v4();
    assert!(matches!(
        automation::change(&db, &config).await,
        Err(FoundationError::Invalid)
    ));
    config.command_ref = Uuid::new_v4();
    config.auto_submit = Some(true);
    assert!(!automation::change(&db, &config).await.unwrap()["nextRunAt"].is_null());
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn incremental_quota_windows_use_actual_day_boundaries_during_dst() {
    let (db, _) = support::setup("cu_incremental_dst_quota").await;
    let (summer, winter, held, truncated, repeated_midnight): (bool, bool, bool, bool, bool) = sqlx::query_as(
        "SELECT
            (SELECT ends_at-starts_at=interval '23 hours'
             FROM linggan_comment_research_quota_window('2027-03-14T18:00:00Z','America/Los_Angeles',NULL,NULL)),
            (SELECT ends_at-starts_at=interval '25 hours'
             FROM linggan_comment_research_quota_window('2027-11-07T18:00:00Z','America/Los_Angeles',NULL,NULL)),
            (SELECT starts_at='2027-03-14T08:00:00Z' AND ends_at='2027-03-15T07:00:00Z'
             FROM linggan_comment_research_quota_window('2027-03-15T06:59:59Z','Asia/Shanghai','2027-03-14T08:00:00Z','2027-03-15T07:00:00Z')),
            (SELECT starts_at='2027-03-14T16:00:00Z' AND ends_at='2027-03-15T16:00:00Z'
             FROM linggan_comment_research_quota_window('2027-03-15T07:00:00Z','Asia/Shanghai','2027-03-14T08:00:00Z','2027-03-15T07:00:00Z')),
            (SELECT starts_at='2027-11-07T04:00:00Z' AND ends_at='2027-11-08T05:00:00Z'
             FROM linggan_comment_research_quota_window('2027-11-07T04:30:00Z','America/Havana',NULL,NULL))",
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(summer && winter && held && truncated && repeated_midnight);
}

async fn set_clock(db: &Database, instant: &str) {
    sqlx::query("UPDATE incremental_proof_clock SET now_at=$1::timestamptz")
        .bind(instant)
        .execute(db.pool())
        .await
        .unwrap();
}

async fn comment(db: &Database, id: &str) -> Uuid {
    support::comments::comment_with_author(
        db,
        "incremental-work",
        id,
        &format!("孩子需要提醒才愿意动笔写作业，合成示例 {id}"),
        Some(id),
        "2026-10-14T00:00:00Z",
    )
    .await
}

async fn selected(db: &Database) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT t.source_ref FROM linggan_comment_research_selection_target t
         JOIN linggan_comment_research_selection s USING(selection_ref)
         ORDER BY s.generated_at,t.position",
    )
    .fetch_all(db.pool())
    .await
    .unwrap()
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn daily_and_incremental_selections_interleave_and_fill_both_age_lanes() {
    for (name, cadence, recent, history) in [
        ("daily_mixed", Cadence::Daily, true, true),
        ("incremental_mixed", Cadence::Incremental, true, true),
        ("daily_history_only", Cadence::Daily, false, true),
        ("incremental_recent_only", Cadence::Incremental, true, false),
    ] {
        let (db, _) = support::setup(name).await;
        for work in ["lane-a", "lane-b", "lane-c"] {
            support::work(&db, work, "合成文章").await;
        }
        sqlx::raw_sql(
            "CREATE TABLE incremental_proof_clock (now_at timestamptz NOT NULL);
             INSERT INTO incremental_proof_clock VALUES ('2027-03-13T07:00:00Z');
             CREATE OR REPLACE FUNCTION scope_001_now() RETURNS timestamptz LANGUAGE sql VOLATILE
                 AS $$ SELECT now_at FROM incremental_proof_clock $$;",
        )
        .execute(db.pool())
        .await
        .unwrap();
        let incremental = matches!(cadence, Cadence::Incremental);
        let limit = if recent && history { 8 } else { 5 };
        automation::change(
            &db,
            &Change {
                command_ref: Uuid::new_v4(),
                domain_ref: support::D,
                expected_revision: 0,
                enabled: true,
                auto_submit: Some(incremental),
                cadence: Some(cadence),
                interval_minutes: Some(10),
                minute_of_day: 960,
                time_zone: "Asia/Shanghai".into(),
                selection_limit: limit,
            },
        )
        .await
        .unwrap();

        let mut old = Vec::new();
        if history {
            for idx in 1..7 {
                set_clock(&db, &format!("2027-03-13T07:0{idx}:00Z")).await;
                old.push(lane_comment(&db, "lane-c", &format!("old-{idx}")).await);
            }
        }
        let mut new = Vec::new();
        if recent {
            for (idx, work) in ["lane-a", "lane-b", "lane-a", "lane-b", "lane-c", "lane-c"]
                .iter()
                .enumerate()
            {
                set_clock(&db, &format!("2027-03-13T08:0{idx}:00Z")).await;
                new.push(lane_comment(&db, work, &format!("new-{idx}")).await);
            }
            set_clock(&db, "2027-03-14T08:00:01Z").await;
            lane_comment(&db, "lane-a", "past-cutoff").await;
        }
        if incremental {
            // 08:10 slot shares the daily 08:00 cutoff even when the scanner runs late.
            sqlx::query(
                "UPDATE linggan_comment_research_automation SET next_run_at='2027-03-14T08:10:00Z'",
            )
            .execute(db.pool())
            .await
            .unwrap();
        }
        set_clock(
            &db,
            if incremental {
                "2027-03-14T08:17:00Z"
            } else {
                "2027-03-14T08:00:00Z"
            },
        )
        .await;
        automation::generate(&db).await.unwrap();

        let expected = match (recent, history) {
            (true, true) => vec![
                new[0], new[2], new[1], old[0], new[3], new[4], new[5], old[1],
            ],
            (true, false) => vec![new[0], new[2], new[1], new[3], new[4]],
            (false, true) => old[..5].to_vec(),
            (false, false) => unreachable!(),
        };
        assert_eq!(selected(&db).await, expected, "{name}");
    }
}

async fn lane_comment(db: &Database, work: &str, id: &str) -> Uuid {
    support::comments::comment_with_author(
        db,
        work,
        id,
        &format!("孩子需要提醒才愿意动笔写作业，合成示例 {id}"),
        Some(id),
        "2026-10-14T00:00:00Z",
    )
    .await
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL; no model dispatch"]
async fn cancelled_registration_refuses_started_or_unknown_dispatch_and_stops_after_one_replacement()
 {
    use crate::ai_foundation::{
        batch_control::{CancelBatch, cancel_batch},
        batch_store,
        store::Command,
    };

    let (db, model) = support::setup("consolidation_cancellation_registration").await;
    let before = Uuid::new_v4();
    let replacement_config = Uuid::new_v4();
    for config in [before, replacement_config] {
        sqlx::query(
            "INSERT INTO linggan_ai_task_config(task_config_ref,task_key,model_config_ref,execution_contract,
                 material_columns,budget_mode,daily_token_limit,origin,prompt_version_ref)
             SELECT $1,cfg.task_key,$2,cfg.execution_contract,cfg.material_columns,'capped',110000,'seed',cfg.prompt_version_ref
             FROM linggan_ai_task_config cfg JOIN linggan_ai_task_setting setting
                ON setting.current_config_ref=cfg.task_config_ref WHERE cfg.task_key='comment_problem_consolidation'"
        ).bind(config).bind(model).execute(db.pool()).await.unwrap();
    }
    sqlx::query("UPDATE linggan_ai_task_setting SET current_config_ref=$1,revision=revision+1 WHERE task_key='comment_problem_consolidation'")
        .bind(replacement_config).execute(db.pool()).await.unwrap();
    for (dispatch, replace) in [
        ("none", false),
        ("none", true),
        ("not_dispatched", true),
        ("started", true),
        ("unknown", true),
    ] {
        let cmd = Uuid::new_v4();
        let mut command = Command::begin(&db, cmd, "synthetic_registration", &json!({}))
            .await
            .unwrap();
        let origin = Uuid::new_v4();
        let consolidation = Uuid::new_v4();
        for (batch, key) in [
            (origin, "comment_understanding"),
            (consolidation, "comment_problem_consolidation"),
        ] {
            sqlx::query(
                "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
                 SELECT $1,task_key,CASE WHEN task_key='comment_problem_consolidation' THEN $4 ELSE current_config_ref END,
                        'automatic',repeat('a',64),1,$2
                 FROM linggan_ai_task_setting WHERE task_key=$3",
            ).bind(batch).bind(cmd).bind(key).bind(before).execute(&mut *command.tx).await.unwrap();
            sqlx::query(
                "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
                 VALUES(gen_random_uuid(),$1,0,'synthetic','{}')",
            )
            .bind(batch)
            .execute(&mut *command.tx)
            .await
            .unwrap();
        }
        sqlx::query(
            "INSERT INTO linggan_comment_problem_consolidation_batch(batch_ref,domain_ref,research_batch_ref)
             VALUES($1,$2,$3)",
        ).bind(consolidation).bind(support::D).bind(origin).execute(&mut *command.tx).await.unwrap();
        if dispatch != "none" {
            sqlx::query(
                "INSERT INTO linggan_model_invocation(invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,
                     state,reserved_tokens,charged_tokens,task_key,task_config_ref,batch_ref,quota_bucket,
                     classification_source,dispatch_state,result,finished_at)
                 SELECT gen_random_uuid(),entry.connection_version_ref,entry.model_ref,model.config_ref,'analyze',repeat('b',64),'failed',
                     1,1,b.task_key,b.task_config_ref,b.batch_ref,'task_day','producer_v1',$3,'{}',scope_001_now()
                 FROM linggan_ai_batch b CROSS JOIN linggan_model_config model
                 JOIN linggan_model_entry entry USING(model_ref)
                 WHERE b.batch_ref=$1 AND model.config_ref=$2",
            ).bind(consolidation).bind(model).bind(dispatch).execute(&mut *command.tx).await.unwrap();
        }
        command
            .finish(json!({ "batchRef": consolidation }))
            .await
            .unwrap();
        let ready = !replace || ["none", "not_dispatched"].contains(&dispatch);
        let cancelled = cancel_batch(
            &db,
            &CancelBatch {
                command_ref: Uuid::new_v4(),
                batch_ref: consolidation,
                expected_revision: 0,
                reason: "SYNTHETIC budget migration".into(),
                replacement_task_config_ref: replace.then_some(replacement_config),
            },
        )
        .await;
        assert_eq!(cancelled.is_ok(), ready, "{dispatch} {replace}");
        let registration: Option<i16> =
            sqlx::query_scalar("SELECT linggan_comment_consolidation_next_registration($1)")
                .bind(origin)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(
            registration,
            (ready && replace).then_some(2),
            "{dispatch} {replace}"
        );
        if registration != Some(2) {
            continue;
        }
        let cmd = Uuid::new_v4();
        let mut command = Command::begin(&db, cmd, "synthetic_replacement", &json!({}))
            .await
            .unwrap();
        let replacement = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref)
             SELECT $1,task_key,task_config_ref,kind,inputs_sha256,item_count,$2
             FROM linggan_ai_batch WHERE batch_ref=$3"
        ).bind(replacement).bind(cmd).bind(consolidation).execute(&mut *command.tx).await.unwrap();
        sqlx::query(
            "INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref)
             VALUES(gen_random_uuid(),$1,0,'synthetic','{}')",
        )
        .bind(replacement)
        .execute(&mut *command.tx)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO linggan_comment_problem_consolidation_batch(batch_ref,domain_ref,research_batch_ref,registration_no)
             VALUES($1,$2,$3,2)",
        ).bind(replacement).bind(support::D).bind(origin).execute(&mut *command.tx).await.unwrap();
        batch_store::cancel_in(&mut command.tx, replacement)
            .await
            .unwrap();
        command
            .finish(json!({ "batchRef": replacement }))
            .await
            .unwrap();
        let after_two: Option<i16> =
            sqlx::query_scalar("SELECT linggan_comment_consolidation_next_registration($1)")
                .bind(origin)
                .fetch_one(db.pool())
                .await
                .unwrap();
        assert_eq!(
            after_two, None,
            "a second cancellation cannot open a third registration"
        );
    }
}
