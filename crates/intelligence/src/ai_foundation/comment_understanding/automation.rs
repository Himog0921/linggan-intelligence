//! Historical comment selection and submission receipts.
use super::read_only_tx;
use crate::ai_foundation::store::FoundationError;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

const SETTING: &str = "SELECT jsonb_build_object(
    'domainRef', d.domain_ref, 'enabled', coalesce(a.enabled,false), 'autoSubmit',coalesce(a.auto_submit,false),
    'cadence', coalesce(a.cadence,'daily'), 'intervalMinutes', coalesce(a.interval_minutes,30),
    'minuteOfDay', coalesce(a.minute_of_day,540), 'timeZone', coalesce(a.time_zone,'Asia/Shanghai'),
    'selectionLimit', coalesce(a.selection_limit,300), 'revision', coalesce(a.revision,0),
    'enabledFrom', a.enabled_from, 'nextRunAt', a.next_run_at,
    'quotaTimeZoneEffectiveAt', CASE WHEN a.held_quota_end>scope_001_now() THEN a.held_quota_end END)
    FROM observation_domain d LEFT JOIN linggan_comment_research_automation a USING (domain_ref)
    WHERE d.domain_ref=$1";

pub async fn read(
    db: &Database,
    domain: Uuid,
    before: Option<Uuid>,
) -> Result<Value, FoundationError> {
    let mut tx = read_only_tx(db).await?;
    let setting: Value = sqlx::query_scalar(SETTING)
        .bind(domain)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(FoundationError::NotFound)?;
    let mut selections: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('selectionRef', s.selection_ref,'scheduledAt',s.scheduled_at,
             'generatedAt',s.generated_at,
             'submissionCounts', (SELECT coalesce(jsonb_object_agg(state,n),'{}') FROM
              (SELECT submission_state state,count(*) n FROM linggan_comment_research_selection_target WHERE selection_ref=s.selection_ref GROUP BY submission_state) totals),
             'submissionReasons',(SELECT coalesce(jsonb_agg(reason ORDER BY reason),'[]') FROM
              (SELECT DISTINCT submission_reason reason FROM linggan_comment_research_selection_target WHERE selection_ref=s.selection_ref AND submission_reason IS NOT NULL ORDER BY reason LIMIT 8) reasons),
             'batchRefs',(SELECT coalesce(jsonb_agg(DISTINCT submitted_batch_ref),'[]') FROM linggan_comment_research_selection_target WHERE selection_ref=s.selection_ref AND submitted_batch_ref IS NOT NULL),
             'targetCount',(SELECT count(*) FROM linggan_comment_research_selection_target t WHERE t.selection_ref=s.selection_ref))
         FROM linggan_comment_research_selection s WHERE s.domain_ref=$1 AND
           ($2::uuid IS NULL OR s.scheduled_at < (SELECT scheduled_at FROM linggan_comment_research_selection WHERE domain_ref=$1 AND selection_ref=$2))
         ORDER BY s.scheduled_at DESC LIMIT 21",
    )
    .bind(domain)
    .bind(before)
    .fetch_all(&mut *tx)
    .await?;
    let more = selections.len() > 20;
    selections.truncate(20);
    let next = if more {
        selections.last().map(|item| &item["selectionRef"])
    } else {
        None
    };
    tx.commit().await?;
    Ok(json!({"setting":setting,"selections":selections,"nextBefore":next}))
}

pub async fn read_selection(
    db: &Database,
    domain: Uuid,
    selection: Uuid,
) -> Result<Value, FoundationError> {
    let mut tx = read_only_tx(db).await?;
    let result = sqlx::query_scalar(include_str!("automation_selection.sql"))
        .bind(selection)
        .bind(domain)
        .bind(Option::<Vec<i32>>::None)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(FoundationError::NotFound)?;
    tx.commit().await?;
    Ok(result)
}
