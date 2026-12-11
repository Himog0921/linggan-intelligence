//! Read-only observations over existing tables. Each source runs in its own read-only,
//! time-bounded transaction, so one slow or missing table only makes its own signal unknown.
use super::{
    EvaluationContext, Signal,
    classify::{self, thresholds::*},
};
use linggan_storage_postgres::Database;
use sqlx::{Row, postgres::PgRow};

/// Upper bound for one observation query. The evaluation must never hold a host's pool.
const STATEMENT_TIMEOUT: &str = "SET LOCAL statement_timeout='5s'";

/// Same eligibility as the patrol scheduler's due-rule query, without the due time.
macro_rules! schedulable_rules {
    () => {
        "(SELECT count(*) FROM collection_monitor_rule rule \
          JOIN collection_observation_target target USING(target_ref) \
          JOIN collection_monitor_rule_revision revision ON revision.rule_revision_ref=rule.active_revision_ref \
          WHERE rule.retired_at IS NULL AND target.monitoring_enabled AND target.lifecycle_state='monitoring' \
            AND revision.automatic_enabled AND revision.mode='fixed' AND rule.monitor_next_run_at IS NOT NULL)"
    };
}

/// Age in whole seconds and ISO text of a timestamp expression, both NULL when it is NULL.
macro_rules! age_and_text {
    ($expr:literal, $name:literal) => {
        concat!(
            "floor(extract(epoch FROM clock_timestamp()-(",
            $expr,
            ")))::bigint AS ",
            $name,
            "_age, ",
            "to_jsonb(",
            $expr,
            ")#>>'{}' AS ",
            $name,
            "_at"
        )
    };
}

const CAPTURE: &str = concat!(
    "SELECT (SELECT count(*) FROM linggan_runtime_capture_package \
       WHERE accepted_at>=clock_timestamp()-make_interval(hours=>$1)) AS accepted, \
     (SELECT to_jsonb(max(accepted_at))#>>'{}' FROM linggan_runtime_capture_package) AS last_at, ",
    schedulable_rules!(),
    " AS rules, \
     (SELECT count(*) FROM execution_station WHERE retired_at IS NULL AND accepting_tasks) AS stations"
);

const MEDIA: &str = concat!(
    "WITH work AS (SELECT w.state,w.next_attempt_at,w.attempt_count,w.lease_expires_at,w.updated_at, \
       j.processor_kind||':'||j.processor_version=ANY($1) AS current_version, j.processor_kind \
       FROM linggan_media_processing_work w JOIN linggan_media_processing_job j USING(job_ref) \
       WHERE w.state<>'completed' OR w.updated_at>=clock_timestamp()-interval '30 days'), \
     summary AS (SELECT \
       count(*) FILTER (WHERE current_version AND state IN('pending','retry_wait') \
         AND next_attempt_at<=clock_timestamp() AND attempt_count<3) AS claimable, \
       count(*) FILTER (WHERE current_version AND state='leased' AND lease_expires_at>clock_timestamp()) AS leases, \
       count(*) FILTER (WHERE NOT current_version AND processor_kind<>'image_ocr' \
         AND state IN('pending','retry_wait')) AS outdated, \
       min(next_attempt_at) FILTER (WHERE current_version AND state IN('pending','retry_wait') \
         AND next_attempt_at<=clock_timestamp() AND attempt_count<3) AS oldest_due, \
       max(updated_at) FILTER (WHERE current_version AND state<>'pending') AS last_progress FROM work) \
     SELECT claimable,leases,outdated,to_jsonb(last_progress)#>>'{}' AS progress_at, ",
    age_and_text!("GREATEST(last_progress,oldest_due)", "stall"),
    " FROM summary"
);

const LIMIT_SKIPS: &str = "WITH grouped AS (SELECT b.task_key,b.kind,c.failure_code,count(*) AS n,min(c.finished_at) AS first_at \
     FROM linggan_ai_batch_item_control c JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) \
     WHERE c.state IN('skipped','failed') AND c.failure_code=ANY($1) AND b.kind<>'probe' \
       AND c.finished_at>=clock_timestamp()-make_interval(hours=>$2) GROUP BY 1,2,3) \
   SELECT COALESCE(sum(n),0)::bigint AS total,to_jsonb(min(first_at))#>>'{}' AS first_at, \
     COALESCE((SELECT jsonb_agg(jsonb_build_object('taskKey',task_key,'kind',kind,'failureCode',failure_code,'count',n) \
       ORDER BY n DESC,task_key) FROM (SELECT * FROM grouped ORDER BY n DESC,task_key LIMIT 20) top),'[]'::jsonb) AS by_task \
   FROM grouped";

const OPPORTUNITY: &str = concat!(
    "SELECT count(*) FILTER (WHERE projection_pending) AS queued, ",
    age_and_text!(
        "min(pending_since) FILTER (WHERE projection_pending)",
        "oldest"
    ),
    " FROM linggan_opportunity_v2_snapshot_validation"
);

const EXECUTOR: &str = concat!(
    "SELECT i.state, ",
    age_and_text!("i.heartbeat_at", "heartbeat"),
    ", (SELECT count(*) FROM linggan_ai_executor_instance WHERE started_at>=clock_timestamp()-interval '1 hour') AS started, \
     (SELECT count(*) FROM linggan_ai_executor_instance lost JOIN linggan_ai_executor_instance successor \
        ON successor.generation=lost.generation+1 \
      WHERE lost.state='lost' AND successor.started_at>=clock_timestamp()-interval '24 hours') AS lost, \
     (SELECT enabled FROM linggan_ai_control WHERE scope_key='global') AS global_enabled, \
     (SELECT enabled FROM linggan_ai_control WHERE scope_key='executor') AS executor_enabled \
   FROM linggan_ai_executor_current c LEFT JOIN linggan_ai_executor_instance i USING(instance_ref,generation) \
   WHERE c.singleton"
);

const STATIONS: &str = concat!(
    "SELECT count(*) FILTER (WHERE retired_at IS NULL) AS active, \
       count(*) FILTER (WHERE retired_at IS NULL AND accepting_tasks) AS accepting, ",
    age_and_text!(
        "max(last_dispatch_answer_at) FILTER (WHERE retired_at IS NULL AND accepting_tasks)",
        "answer"
    ),
    ", (SELECT last_dispatch_answer_code FROM execution_station WHERE retired_at IS NULL AND accepting_tasks \
        ORDER BY last_dispatch_answer_at DESC NULLS LAST LIMIT 1) AS answer_code, ",
    schedulable_rules!(),
    " AS rules FROM execution_station"
);

const DISPATCH_UNKNOWN: &str = "WITH open AS (SELECT b.task_key,c.finished_at FROM linggan_ai_batch_item_control c \
     JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) \
     WHERE c.failure_code='ai_dispatch_unknown' AND b.kind<>'probe' AND NOT EXISTS(SELECT 1 FROM linggan_ai_returned_response saved \
       WHERE saved.invocation_ref=c.invocation_ref AND saved.local_state IS NOT NULL)) \
   SELECT count(*) AS unresolved, \
     count(*) FILTER (WHERE finished_at>=clock_timestamp()-make_interval(hours=>$1)) AS recent, \
     to_jsonb(min(finished_at))#>>'{}' AS oldest_at, \
     COALESCE((SELECT jsonb_agg(jsonb_build_object('taskKey',task_key,'count',n) ORDER BY n DESC,task_key) \
       FROM (SELECT task_key,count(*) AS n FROM open GROUP BY 1 ORDER BY 2 DESC,1 LIMIT 20) top),'[]'::jsonb) AS by_task \
   FROM open";

const BRAKES: &str = "SELECT count(*) AS braked,to_jsonb(min(updated_at))#>>'{}' AS earliest_at, \
     COALESCE(jsonb_agg(jsonb_build_object('scopeKey',scope_key,'reason',reason,'since',updated_at) \
       ORDER BY updated_at,scope_key),'[]'::jsonb) AS scopes \
   FROM linggan_ai_control WHERE NOT enabled AND starts_with(reason,'automatic_brake:')";

/// Current processor versions the media worker claims (image OCR runs elsewhere).
fn current_media_versions() -> Vec<String> {
    ["asr", "thumbnail", "audio_extract"]
        .into_iter()
        .filter_map(|kind| {
            linggan_evidence::processor_version_for_kind(kind).map(|v| format!("{kind}:{v}"))
        })
        .collect()
}

pub(super) fn error_reason(error: &sqlx::Error) -> String {
    if matches!(error, sqlx::Error::PoolTimedOut) {
        return "pool_timeout".to_owned();
    }
    match error.as_database_error().and_then(|e| e.code()) {
        Some(code) if code == "57014" => "statement_timeout".to_owned(),
        Some(code) if code == "42P01" => "table_missing".to_owned(),
        Some(code) => format!("sqlstate_{code}"),
        None => "database_unavailable".to_owned(),
    }
}

async fn read<'q>(
    database: &Database,
    query: sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>,
) -> Result<PgRow, sqlx::Error> {
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET TRANSACTION READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query(STATEMENT_TIMEOUT).execute(&mut *tx).await?;
    let row = query.fetch_one(&mut *tx).await?;
    tx.rollback().await?;
    Ok(row)
}

fn finish(
    key: &'static str,
    stage: &'static str,
    row: Result<PgRow, sqlx::Error>,
    classify: impl FnOnce(&PgRow) -> Result<Signal, sqlx::Error>,
) -> Signal {
    match row.and_then(|row| classify(&row)) {
        Ok(signal) => signal,
        Err(error) => Signal::unknown(key, stage, &error_reason(&error)),
    }
}

pub(super) async fn now(database: &Database) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT to_jsonb(clock_timestamp())#>>'{}'")
        .fetch_one(database.pool())
        .await
}

pub(super) async fn all(db: &Database, context: &EvaluationContext) -> Vec<Signal> {
    let capture = read(db, sqlx::query(CAPTURE).bind(CAPTURE_WINDOW_HOURS)).await;
    let media = read(db, sqlx::query(MEDIA).bind(current_media_versions())).await;
    let skips = read(
        db,
        sqlx::query(LIMIT_SKIPS)
            .bind(AI_LIMIT_SKIP_CODES.map(str::to_owned).to_vec())
            .bind(AI_LIMIT_SKIP_WINDOW_HOURS),
    )
    .await;
    let opportunity = read(db, sqlx::query(OPPORTUNITY)).await;
    let executor = read(db, sqlx::query(EXECUTOR)).await;
    let stations = read(db, sqlx::query(STATIONS)).await;
    let unknown = read(
        db,
        sqlx::query(DISPATCH_UNKNOWN).bind(DISPATCH_UNKNOWN_WINDOW_HOURS),
    )
    .await;
    let brakes = read(db, sqlx::query(BRAKES)).await;
    vec![
        finish("capture_supply", "collection", capture, |r| {
            Ok(classify::capture(&classify::Capture {
                accepted: r.try_get("accepted")?,
                last_accepted_at: r.try_get("last_at")?,
                schedulable_rules: r.try_get("rules")?,
                accepting_stations: r.try_get("stations")?,
            }))
        }),
        finish("execution_stations", "collection", stations, |r| {
            Ok(classify::stations(&classify::Stations {
                active: r.try_get("active")?,
                accepting: r.try_get("accepting")?,
                last_answer_age_seconds: r.try_get("answer_age")?,
                last_answer_at: r.try_get("answer_at")?,
                last_answer_code: r.try_get("answer_code")?,
                schedulable_rules: r.try_get("rules")?,
            }))
        }),
        finish("media_processing", "media", media, |r| {
            Ok(classify::media(&classify::Media {
                claimable: r.try_get("claimable")?,
                active_leases: r.try_get("leases")?,
                outdated_waiting: r.try_get("outdated")?,
                stall_age_seconds: r.try_get("stall_age")?,
                stall_since: r.try_get("stall_at")?,
                last_progress_at: r.try_get("progress_at")?,
            }))
        }),
        finish("ai_executor", "executor", executor, |r| {
            Ok(classify::executor(&classify::Executor {
                instance_state: r.try_get("state")?,
                heartbeat_age_seconds: r.try_get("heartbeat_age")?,
                heartbeat_at: r.try_get("heartbeat_at")?,
                started_last_hour: r.try_get("started")?,
                lost_last_day: r.try_get("lost")?,
                global_enabled: r.try_get("global_enabled")?,
                executor_enabled: r.try_get("executor_enabled")?,
            }))
        }),
        finish("ai_input_limit_skips", "ai", skips, |r| {
            Ok(classify::limit_skips(&classify::LimitSkips {
                total: r.try_get("total")?,
                first_at: r.try_get("first_at")?,
                by_task: r.try_get("by_task")?,
            }))
        }),
        finish("ai_dispatch_unknown", "ai", unknown, |r| {
            Ok(classify::dispatch_unknown(&classify::DispatchUnknown {
                unresolved: r.try_get("unresolved")?,
                new_in_window: r.try_get("recent")?,
                oldest_at: r.try_get("oldest_at")?,
                by_task: r.try_get("by_task")?,
            }))
        }),
        finish("ai_automatic_brake", "ai", brakes, |r| {
            Ok(classify::brakes(&classify::Brakes {
                braked: r.try_get("braked")?,
                earliest_at: r.try_get("earliest_at")?,
                scopes: r.try_get("scopes")?,
            }))
        }),
        finish("opportunity_card_queue", "opportunity", opportunity, |r| {
            Ok(classify::opportunity_queue(&classify::OpportunityQueue {
                queued: r.try_get("queued")?,
                oldest_age_seconds: r.try_get("oldest_age")?,
                oldest_queued_at: r.try_get("oldest_at")?,
                projection_enabled: context.opportunity_projection_enabled,
            }))
        }),
    ]
}
