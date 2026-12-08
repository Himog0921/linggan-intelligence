//! Scheduled selections preserve source identity and use the ordinary operator confirmation path.
mod submission;
use super::{MAX_SELECTIONS, start::read_only_tx};
use crate::{
    ai_foundation::store::{Command, FoundationError},
    comment_cleaning::CLEANER_VERSION,
    comment_study_catalog,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Postgres, Transaction};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cadence {
    Daily,
    Incremental,
}

impl Cadence {
    fn as_str(self) -> &'static str {
        match self {
            Self::Daily => "daily",
            Self::Incremental => "incremental",
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Change {
    pub command_ref: Uuid,
    pub domain_ref: Uuid,
    pub expected_revision: i64,
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_submit: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cadence: Option<Cadence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_minutes: Option<i32>,
    pub minute_of_day: i32,
    pub time_zone: String,
    pub selection_limit: i32,
}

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

pub async fn change(db: &Database, request: &Change) -> Result<Value, FoundationError> {
    if request.command_ref.is_nil()
        || request.domain_ref.is_nil()
        || (request.auto_submit == Some(true) && !request.enabled)
        || request.expected_revision < 0
        || request
            .interval_minutes
            .is_some_and(|minutes| !(10..=720).contains(&minutes))
        || !(0..1440).contains(&request.minute_of_day)
        || !(1..=MAX_SELECTIONS as i32).contains(&request.selection_limit)
        || request.time_zone.is_empty()
        || request.time_zone.len() > 128
    {
        return Err(FoundationError::Invalid);
    }
    let mut command = Command::begin(
        db,
        request.command_ref,
        "comment_research_automation",
        request,
    )
    .await?;
    if let Some(receipt) = command.replay()? {
        return Ok(receipt);
    }
    let valid_zone: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_timezone_names WHERE name=$1)")
            .bind(&request.time_zone)
            .fetch_one(&mut *command.tx)
            .await?;
    if !valid_zone {
        return Err(FoundationError::Invalid);
    }
    sqlx::query(
        "INSERT INTO linggan_comment_research_automation(domain_ref)
         SELECT domain_ref FROM observation_domain WHERE domain_ref=$1 ON CONFLICT DO NOTHING",
    )
    .bind(request.domain_ref)
    .execute(&mut *command.tx)
    .await?;
    let (revision, auto_submit, cadence, interval_minutes): (i64, bool, String, i32) =
        sqlx::query_as(
            "SELECT revision,auto_submit,cadence,interval_minutes
         FROM linggan_comment_research_automation WHERE domain_ref=$1 FOR UPDATE",
        )
        .bind(request.domain_ref)
        .fetch_optional(&mut *command.tx)
        .await?
        .ok_or(FoundationError::NotFound)?;
    if revision != request.expected_revision {
        return Err(FoundationError::Conflict);
    }
    let cadence = match request.cadence {
        Some(value) => value.as_str(),
        None => cadence.as_str(),
    };
    let incremental = cadence == "incremental";
    let auto_submit = request.enabled && request.auto_submit.unwrap_or(auto_submit);
    let interval_minutes = request.interval_minutes.unwrap_or(interval_minutes);
    if request.enabled && incremental && !auto_submit {
        return Err(FoundationError::Invalid);
    }
    sqlx::query(
        "WITH change_time AS MATERIALIZED (SELECT scope_001_now() AS instant),
         held_window AS (
             SELECT quota.starts_at,quota.ends_at
             FROM linggan_comment_research_automation a CROSS JOIN change_time
             CROSS JOIN LATERAL linggan_comment_research_quota_window(
                 instant,a.time_zone,a.held_quota_start,a.held_quota_end) quota
             WHERE a.domain_ref=$1 AND a.revision>0 AND a.time_zone<>$4
         )
         UPDATE linggan_comment_research_automation a
         SET enabled=$2,auto_submit=$6,minute_of_day=$3,time_zone=$4,selection_limit=$5,revision=a.revision+1,
             cadence=$7,interval_minutes=$8,
             held_quota_start=coalesce(held_window.starts_at,a.held_quota_start),
             held_quota_end=coalesce(held_window.ends_at,a.held_quota_end),
             enabled_from=CASE WHEN $2 THEN coalesce(a.enabled_from,instant) ELSE a.enabled_from END,
             next_run_at=CASE WHEN $2 THEN CASE WHEN $7='incremental' THEN instant+make_interval(mins=>$8)
                            ELSE linggan_comment_research_next_run(instant,$3,$4) END END
         FROM change_time LEFT JOIN held_window ON true
         WHERE a.domain_ref=$1",
    )
    .bind(request.domain_ref)
    .bind(request.enabled)
    .bind(request.minute_of_day)
    .bind(&request.time_zone)
    .bind(request.selection_limit)
    .bind(auto_submit)
    .bind(cadence)
    .bind(interval_minutes)
    .execute(&mut *command.tx)
    .await?;
    let receipt: Value = sqlx::query_scalar(SETTING)
        .bind(request.domain_ref)
        .fetch_one(&mut *command.tx)
        .await?;
    command.finish(receipt).await
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum ScanError {
    #[error(transparent)]
    Selection(#[from] comment_study_catalog::StudyCatalogError),
    #[error(transparent)]
    Submission(#[from] FoundationError),
}

pub(crate) async fn tick(db: &Database) -> Result<(), ScanError> {
    let generation = generate(db).await;
    let submission = submission::advance(db).await;
    if let Err(generation_error) = generation {
        if let Err(submission_error) = submission {
            eprintln!("scheduled comment submission deferred: {submission_error}");
        }
        return Err(generation_error.into());
    }
    submission.map_err(ScanError::from)
}

struct Due {
    domain_ref: Uuid,
    enabled_from: String,
    scheduled_at: String,
    selection_limit: i32,
    auto_submit: bool,
    incremental: bool,
}

// Claiming the schedule, freezing the sources and advancing the next slot commit together.
pub(super) async fn generate(
    db: &Database,
) -> Result<(), comment_study_catalog::StudyCatalogError> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET LOCAL statement_timeout='15s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout='3s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    let due: Option<(Uuid, String, String, i32, bool, bool)> = sqlx::query_as(
        "SELECT a.domain_ref,a.enabled_from::text AS enabled_from,a.next_run_at::text AS scheduled_at,
                a.selection_limit,a.auto_submit,a.cadence='incremental' AS incremental
         FROM linggan_comment_research_automation a JOIN observation_domain d USING(domain_ref)
         WHERE a.enabled AND a.next_run_at<=scope_001_now() AND d.status='active'
         ORDER BY a.next_run_at,a.domain_ref LIMIT 1 FOR UPDATE OF a SKIP LOCKED",
    )
    .fetch_optional(&mut *tx)
    .await?;
    let Some((domain_ref, enabled_from, scheduled_at, selection_limit, auto_submit, incremental)) =
        due
    else {
        return Ok(());
    };
    let due = Due {
        domain_ref,
        enabled_from,
        scheduled_at,
        selection_limit,
        auto_submit,
        incremental,
    };
    let (generated_at, cutoff): (String, String) = sqlx::query_as(
        "WITH generation AS MATERIALIZED (SELECT scope_001_now() AS instant)
         SELECT instant::text,
                (CASE WHEN $1 THEN $2::timestamptz-interval '10 minutes' ELSE instant END)::text
         FROM generation",
    )
    .bind(due.incremental)
    .bind(&due.scheduled_at)
    .fetch_one(&mut *tx)
    .await?;
    let limit = if due.incremental {
        remaining_quota_in(&mut tx, due.domain_ref, &generated_at).await?
    } else {
        i64::from(due.selection_limit)
    };
    if limit > 0 {
        let cache = comment_study_catalog::refresh_clean_cache_in(
            &mut tx,
            due.domain_ref,
            comment_study_catalog::MAX_REFRESH_LIMIT,
            Some((&due.enabled_from, &cutoff)),
        )
        .await?;
        if cache.examined_count == comment_study_catalog::MAX_REFRESH_LIMIT as usize {
            // Continue this slot on the next scan so pending earlier comments cannot be overtaken.
            tx.commit().await?;
            return Ok(());
        }
        let select_sql = format!(
            "{} {}",
            comment_study_catalog::facts_sql(),
            include_str!("automation.sql")
        );
        let targets: Vec<(Uuid, String, Uuid, bool)> = sqlx::query_as(AssertSqlSafe(select_sql))
            .bind(due.domain_ref)
            .bind(&cutoff)
            .bind(CLEANER_VERSION)
            .bind(Option::<Uuid>::None)
            .bind(Option::<String>::None)
            .bind(&due.enabled_from)
            .bind(limit)
            .bind(due.auto_submit)
            .fetch_all(&mut *tx)
            .await?;
        if !due.incremental || !targets.is_empty() {
            store_selection_in(&mut tx, &due, &generated_at, targets).await?;
        }
    }
    sqlx::query(
        "UPDATE linggan_comment_research_automation
         SET next_run_at=CASE WHEN cadence='incremental' THEN scope_001_now()+make_interval(mins=>interval_minutes)
                             ELSE linggan_comment_research_next_run($2::timestamptz,minute_of_day,time_zone) END
         WHERE domain_ref=$1",
    )
    .bind(due.domain_ref)
    .bind(&generated_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn remaining_quota_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    generated_at: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT greatest(0,a.selection_limit-(
             SELECT count(*) FROM linggan_comment_research_selection s
             JOIN linggan_comment_research_selection_target t USING(domain_ref,selection_ref)
             WHERE s.domain_ref=a.domain_ref AND s.generated_at>=quota.starts_at AND s.generated_at<quota.ends_at
         ))
         FROM linggan_comment_research_automation a
         CROSS JOIN LATERAL linggan_comment_research_quota_window(
             $2::timestamptz,a.time_zone,a.held_quota_start,a.held_quota_end) quota
         WHERE a.domain_ref=$1",
    )
    .bind(domain)
    .bind(generated_at)
    .fetch_one(&mut **tx)
    .await
}

async fn store_selection_in(
    tx: &mut Transaction<'_, Postgres>,
    due: &Due,
    generated_at: &str,
    targets: Vec<(Uuid, String, Uuid, bool)>,
) -> Result<(), sqlx::Error> {
    let selection = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_comment_research_selection(selection_ref,domain_ref,scheduled_at,generated_at)
         VALUES($1,$2,$3::timestamptz,$4::timestamptz)",
    )
    .bind(selection)
    .bind(due.domain_ref)
    .bind(&due.scheduled_at)
    .bind(generated_at)
    .execute(&mut **tx)
    .await?;
    let mut works = Vec::with_capacity(targets.len());
    let mut comments = Vec::with_capacity(targets.len());
    let mut sources = Vec::with_capacity(targets.len());
    let mut retries = Vec::with_capacity(targets.len());
    for (work, external_id, source, is_retry) in targets {
        works.push(work);
        comments.push(external_id);
        sources.push(source);
        retries.push(is_retry);
    }
    sqlx::query(
        "INSERT INTO linggan_comment_research_selection_target
            (domain_ref,selection_ref,position,work_ref,comment_external_id,source_ref,submission_state,next_check_at,is_retry)
         SELECT $1,$2,t.position::integer,t.work_ref,t.comment_external_id,t.source_ref,
                CASE WHEN $6 THEN 'pending' ELSE 'manual' END,CASE WHEN $6 THEN scope_001_now() END,t.is_retry
         FROM unnest($3::uuid[],$4::text[],$5::uuid[],$7::boolean[]) WITH ORDINALITY
            AS t(work_ref,comment_external_id,source_ref,is_retry,position)",
    )
    .bind(due.domain_ref)
    .bind(selection)
    .bind(works)
    .bind(comments)
    .bind(sources)
    .bind(due.auto_submit)
    .bind(retries)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
