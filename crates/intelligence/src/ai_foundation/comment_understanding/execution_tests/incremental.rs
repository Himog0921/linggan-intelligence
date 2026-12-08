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
            (SELECT starts_at='2027-03-15T07:00:00Z' AND ends_at='2027-03-15T16:00:00Z'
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
