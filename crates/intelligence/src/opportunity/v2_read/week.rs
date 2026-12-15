use super::{
    Generation, POLICY_VERSION, ReadError, SAMPLE_SMALL, Tx, WITHDRAWN_LABEL, begin, generation,
    pool_generation, rules, week_meta,
};
use crate::opportunity::{
    outcome::read_performance_json,
    topic_pool::TopicPoolPolicy,
    weekly_selection::protection::{AutoProtection, NotEvaluable, ProtectionRule},
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChoiceReport {
    protection: AutoProtection,
    #[serde(default)]
    bucket_summary: Option<Value>,
}

pub async fn read_week(db: &Database, domain: Uuid, requested: &str) -> Result<Value, ReadError> {
    read_week_for(db, domain, requested, None).await
}

pub async fn read_week_for(
    db: &Database,
    domain: Uuid,
    requested: &str,
    viewer: Option<Uuid>,
) -> Result<Value, ReadError> {
    let (mut tx, name) = begin(db, domain).await?;
    let mut meta = week_meta(&mut tx, requested).await?;
    let week = meta["week"].as_str().ok_or(ReadError::Week)?;
    let is_current = meta["isCurrent"] == true;
    let row = sqlx::query(include_str!("week.sql"))
        .bind(domain)
        .bind(week)
        .fetch_one(&mut *tx)
        .await?;
    let receipt: Option<Value> = row.try_get("report")?;
    let receipt = receipt
        .map(serde_json::from_value::<ChoiceReport>)
        .transpose()?;
    let is_planning = is_current && receipt.is_none();
    let choices = if is_planning {
        json!({
            "picks":[],"queue":[],"ineligible":[],"ineligibleTotal":0,"handled":[],
            "validPicks":0,"published":null,"claimed":0,"backfills":0,"shortfall":0,
            "bySource":{"ownHit":0,"externalHit":0,"commentProblem":0,"manualSeed":0}
        })
    } else {
        decisions(&mut tx, domain, week, None, is_current, None, viewer).await?
    };
    let snapshot = if is_current {
        match generation(&mut tx, domain).await? {
            Some(generation) => Some(generation),
            None => pool_generation(&mut tx, domain).await?,
        }
    } else {
        None
    };
    let active_policy = TopicPoolPolicy::load_in(&mut tx, domain).await?;
    let quota: Option<i32> = row.try_get("quota")?;
    let quota = quota.unwrap_or(active_policy.weekly_quota);
    let policy: Option<String> = row.try_get("policy_version")?;
    let picked_at: Option<String> = row.try_get("picked_at")?;
    let data = data(&row, snapshot, is_planning, is_current)?;
    let window_start: String = row.try_get("window_start")?;
    let window_end: String = row.try_get("window_end")?;
    let eval_now: String = sqlx::query_scalar(
        "SELECT (to_jsonb(statement_timestamp() AT TIME ZONE 'UTC') #>> '{}') || 'Z'",
    )
    .fetch_one(&mut *tx)
    .await?;
    let performance = read_performance_json(
        &mut tx,
        domain,
        week,
        &window_start,
        &window_end,
        &eval_now,
        active_policy.own_hit_min_views,
    )
    .await?;
    let protection = auto_protection(receipt.as_ref().map(|r| r.protection), picked_at.as_deref());
    let bucket_summary = receipt.as_ref().and_then(|r| r.bucket_summary.clone());
    meta["pickedAt"] = json!(picked_at);
    Ok(json!({
        "domain":{"domainRef":domain,"name":name}, "week":meta,
        "availableWeeks":row.try_get::<Value,_>("available_weeks")?,
        "rules":rules(policy.as_deref().unwrap_or(POLICY_VERSION),quota,&active_policy),
        "policy":active_policy,
        "bucketSummary":bucket_summary,
        "data":data,
        "weekStats":{
            "validPicks":choices["validPicks"],"quota":quota,"published":choices["published"],
            "claimed":choices["claimed"],"backfills":choices["backfills"],"shortfall":choices["shortfall"],
            "bySource":choices["bySource"]
        },
        "performance":performance, "autoProtection":protection,
        "handled":choices["handled"], "picks":choices["picks"], "queue":choices["queue"],
        "ineligible":choices["ineligible"], "ineligibleTotal":choices["ineligibleTotal"]
    }))
}

pub(in crate::opportunity) async fn decisions(
    tx: &mut Tx<'_>,
    domain: Uuid,
    week: &str,
    problem: Option<Uuid>,
    is_current: bool,
    pick_ref: Option<Uuid>,
    viewer: Option<Uuid>,
) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(include_str!("decisions.sql"))
        .bind(domain)
        .bind(week)
        .bind(problem)
        .bind(is_current)
        .bind(WITHDRAWN_LABEL)
        .bind(SAMPLE_SMALL)
        .bind(pick_ref)
        .bind(viewer)
        .fetch_one(&mut **tx)
        .await
}

fn data(
    row: &PgRow,
    live: Option<Generation>,
    is_planning: bool,
    is_current: bool,
) -> Result<Value, sqlx::Error> {
    let historical_ref: Option<Uuid> = row.try_get("snapshot_ref")?;
    let snapshot_ref = live.as_ref().map(|s| s.id).or(historical_ref);
    let as_of = live.as_ref().map(|s| s.as_of.as_str());
    let pending: bool = row.try_get("projection_pending")?;
    let mut result = json!({
        "snapshotRef":snapshot_ref,"asOf":as_of,
        "state":if is_planning || (live.is_some() && pending) { "refreshing" }
            else if live.is_some() || (!is_current && snapshot_ref.is_some()) { "ready" } else { "unavailable" }
    });
    if is_planning {
        let reason: Option<String> = row.try_get("reason")?;
        let label = match reason.as_deref() {
            Some("projection_pending") => "投影更新中",
            Some("snapshot_stale") => "等待本周快照验证",
            Some("source_changed" | "inputs_changed") => "等待来源更新",
            Some("inputs_busy") => "等待来源写入完成",
            Some("selection_failed" | "selection_timed_out") => "选择重试中",
            _ => "生成中",
        };
        result["reason"] = json!(label);
    }
    Ok(result)
}

fn auto_protection(value: Option<AutoProtection>, picked_at: Option<&str>) -> Value {
    match value {
        Some(AutoProtection::NotTriggered) => json!({"state":"not_triggered"}),
        Some(AutoProtection::Triggered { rule }) => json!({
            "state":"triggered","triggeredAt":picked_at,"rule":rule,
            "detail":match rule {
                ProtectionRule::GapTwoWeeks => "连续两周命中率差距达到熔断线",
                ProtectionRule::ZeroHits15 => "窗口内已达到发布门槛且未命中",
            }
        }),
        Some(AutoProtection::WaitingForSecondWeek) => {
            json!({"state":"not_evaluable","reason":"waiting_for_second_week"})
        }
        Some(AutoProtection::NotEvaluable { reason }) => {
            json!({"state":"not_evaluable","reason":reason})
        }
        None => json!({"state":"not_evaluable","reason":NotEvaluable::NoPublishedData}),
    }
}
