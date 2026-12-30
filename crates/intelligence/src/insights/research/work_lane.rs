//! Publish original-work reader decisions from the automatic P11 work stream.
mod context;
mod contract;
mod input;
mod publish;

use crate::{
    ai_foundation::{
        content_understanding::shared_supply::{self, CoreLookup},
        store::FoundationError,
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Row, Transaction, types::Json};
use uuid::Uuid;

use super::{
    dispatch::{self, Job, Lane, ReceiptState},
    source::{SourceSpec, observation_version},
};
use context::{Insight, Topic};
pub(super) use input::Basis;
use input::Input;

pub(super) const METHOD: &str = "insights-work-reader-tasks.v1";
const SYSTEM: &str = include_str!("work_lane/method.txt");

struct Need {
    reference: Uuid,
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    policy_revision: i32,
    change: Uuid,
}

impl Need {
    async fn current(conn: &mut PgConnection, id: Uuid) -> sqlx::Result<Option<Self>> {
        sqlx::query("SELECT * FROM insights_research_work_task_scope WHERE need_ref=$1")
            .bind(id)
            .fetch_optional(conn)
            .await?
            .map(|row| {
                Ok(Self {
                    reference: id,
                    domain: row.try_get("domain_ref")?,
                    profile: row.try_get("profile_ref")?,
                    work: row.try_get("work_ref")?,
                    policy_revision: row.try_get("policy_revision")?,
                    change: row.try_get("last_change")?,
                })
            })
            .transpose()
    }
}

struct WorkJob {
    reference: Uuid,
    basis: Vec<Basis>,
    topics: Vec<Topic>,
    context: Vec<Insight>,
}

pub(super) async fn preview_input(
    conn: &mut PgConnection,
    domain: Uuid,
    work: Uuid,
) -> sqlx::Result<&'static str> {
    let input = Input::current(conn, domain, work).await?;
    Ok(input_gap(&input).map_or("current_source_ready", |(_, reason)| reason))
}

pub(super) async fn direct_basis(
    conn: &mut PgConnection,
    domain: Uuid,
    work: Uuid,
) -> sqlx::Result<Option<Vec<Basis>>> {
    let input = Input::current(conn, domain, work).await?;
    Ok(input_gap(&input).is_none().then(|| input.basis()))
}

fn input_gap(input: &Input) -> Option<(&'static str, &'static str)> {
    if !input.has_body() {
        return Some(("waiting", "original_body_unavailable"));
    }
    if input.needs_contact_review() {
        return Some(("withheld", "contact_review_required"));
    }
    None
}

impl WorkJob {
    fn read(row: sqlx::postgres::PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            reference: row.try_get("job_ref")?,
            basis: row.try_get::<Json<_>, _>("source_basis")?.0,
            topics: row.try_get::<Json<_>, _>("available_topics")?.0,
            context: row.try_get::<Json<_>, _>("research_context")?.0,
        })
    }
}

/// Called by the production worker after the non-paying P11/P13 scheduler.
pub async fn tick(db: &Database, domain: Option<Uuid>) -> sqlx::Result<usize> {
    let needs: Vec<Uuid> = sqlx::query_scalar(include_str!("work_lane/queue.sql"))
        .bind(domain)
        .bind(METHOD)
        .fetch_all(db.pool())
        .await?;
    let mut count = 0;
    for id in needs {
        let mut tx = db.pool().begin().await?;
        // Use the existing domain lock used to publish research evidence and revisions.
        sqlx::query(
            "SELECT d.domain_ref FROM observation_domain d JOIN insights_research_need n USING(domain_ref)
             WHERE n.need_ref=$1 FOR UPDATE OF d",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if let Some(need) = Need::current(&mut tx, id).await? {
            count += process(&mut tx, &need).await?;
        }
        tx.commit().await?;
    }
    Ok(count)
}

async fn process(tx: &mut Transaction<'_, Postgres>, need: &Need) -> sqlx::Result<usize> {
    let input = Input::current(tx, need.domain, need.work).await?;
    if let Some((state, reason)) = input_gap(&input) {
        return finish(tx, need, None, state, reason, 0).await;
    }
    let fingerprint = input.fingerprint();
    let job = sqlx::query(
        "SELECT j.job_ref,j.source_basis,j.available_topics,j.research_context
         FROM insights_research_work_task_job j JOIN insights_research_need n USING(need_ref)
         WHERE n.domain_ref=$1 AND n.profile_ref=$2 AND n.policy_revision=$3
           AND n.work_ref=$4 AND j.fingerprint=$5
         ORDER BY j.job_ref LIMIT 1",
    )
    .bind(need.domain)
    .bind(need.profile)
    .bind(need.policy_revision)
    .bind(need.work)
    .bind(&fingerprint)
    .fetch_optional(&mut **tx)
    .await?
    .map(WorkJob::read)
    .transpose()?;
    if let Some(job) = job {
        return settle(tx, need, &input, &job).await;
    }
    let Some(job) = prepare(tx, need, &input, &fingerprint).await? else {
        return Ok(0);
    };
    finish(tx, need, Some(job), "waiting", "awaiting_model_receipt", 0).await
}

async fn prepare(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need,
    input: &Input,
    fingerprint: &str,
) -> sqlx::Result<Option<Uuid>> {
    let Some(packet) = shared_supply::packet(tx, need.domain, need.work)
        .await
        .map_err(storage_error)?
    else {
        finish(tx, need, None, "waiting", "material_not_admitted", 0).await?;
        return Ok(None);
    };
    if let CoreLookup::Attempted(attempt) = shared_supply::core(tx, need.domain, &packet)
        .await
        .map_err(storage_error)?
        && (attempt.in_flight() || attempt.reason.as_deref() == Some("ai_dispatch_unknown"))
    {
        finish(tx, need, None, "waiting", "awaiting_shared_core", 0).await?;
        return Ok(None);
    }
    let mut insights = context::work(tx, need.domain, need.profile).await?;
    insights.retain(|insight| !dispatch::requires_contact_review(&insight.text));
    let mut topics = context::topics(tx, need.domain, None, &input.search_terms()).await?;
    topics.retain(|topic| !dispatch::requires_contact_review(&json!(topic.frame).to_string()));
    let basis = input.basis();
    let schema = contract::schema();
    let request = Job {
        job_ref: Uuid::new_v4(),
        lane: Lane::WorkL2,
        domain: need.domain,
        work: need.work,
        policy_revision: i64::from(need.policy_revision),
        fingerprint: fingerprint.to_owned(),
        method: METHOD.into(),
        system: SYSTEM.into(),
        prompt: json!({
            "result_schema":schema.schema,
            "original_materials":input.prompt_materials(),
            "prior_text_research":context::research_packet(&insights),
            "available_topics":context::topic_packet(&topics),
        })
        .to_string(),
        schema,
        evidence: json!({"original_materials":basis}),
    };
    let Some(job) = dispatch::enqueue_in(tx, &request).await? else {
        finish(
            tx,
            need,
            None,
            "waiting",
            "dispatch_authorization_unavailable",
            0,
        )
        .await?;
        return Ok(None);
    };
    sqlx::query(
        "INSERT INTO insights_research_work_task_job
            (job_ref,need_ref,fingerprint,source_basis,available_topics,research_context)
         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(job_ref) DO NOTHING",
    )
    .bind(job)
    .bind(need.reference)
    .bind(fingerprint)
    .bind(Json(basis))
    .bind(Json(topics))
    .bind(Json(insights))
    .execute(&mut **tx)
    .await?;
    Ok(Some(job))
}

async fn settle(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need,
    input: &Input,
    job: &WorkJob,
) -> sqlx::Result<usize> {
    let id = Some(job.reference);
    let Some(receipt) = dispatch::receipt_in(tx, job.reference).await? else {
        return match dispatch::unattempted_reason_in(tx, job.reference).await? {
            Some(reason) => finish(tx, need, id, "withheld", &reason, 0).await,
            None => finish(tx, need, id, "waiting", "awaiting_model_receipt", 0).await,
        };
    };
    match receipt.state {
        ReceiptState::Returned if receipt.output.is_some() => {
            let result = publish::apply(tx, need, input, job, &receipt).await?;
            finish(tx, need, id, result.state, result.reason, result.published).await
        }
        ReceiptState::Withheld => finish(tx, need, id, "withheld", "receipt_withheld", 0).await,
        ReceiptState::DispatchUnknown => {
            finish(tx, need, id, "failed", "dispatch_unknown", 0).await
        }
        ReceiptState::Returned | ReceiptState::Failed => {
            finish(tx, need, id, "failed", "model_receipt_unusable", 0).await
        }
    }
}

/// Shared dispatcher revalidates the current source and every retained context before
/// transferring or accepting a result for this request.
pub(super) async fn dispatch_current_in(
    conn: &mut PgConnection,
    job: Uuid,
    fingerprint: &str,
    prompt: &str,
) -> sqlx::Result<bool> {
    let row = sqlx::query(
        "SELECT j.job_ref,j.source_basis,j.available_topics,j.research_context,
            n.domain_ref,n.profile_ref,n.work_ref
         FROM insights_research_work_task_job j JOIN insights_research_need n USING(need_ref)
         WHERE j.job_ref=$1 AND j.fingerprint=$2 AND EXISTS(
            SELECT FROM insights_research_work_task_scope s
            WHERE s.domain_ref=n.domain_ref AND s.profile_ref=n.profile_ref
              AND s.work_ref=n.work_ref AND s.policy_revision=n.policy_revision)",
    )
    .bind(job)
    .bind(fingerprint)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(row) = row else { return Ok(false) };
    let domain: Uuid = row.try_get("domain_ref")?;
    let profile: Uuid = row.try_get("profile_ref")?;
    let work: Uuid = row.try_get("work_ref")?;
    let job = WorkJob::read(row)?;
    let Ok(packet) = serde_json::from_str::<Value>(prompt) else {
        return Ok(false);
    };
    if packet.get("available_topics") != Some(&context::topic_packet(&job.topics))
        || packet.get("prior_text_research") != Some(&context::research_packet(&job.context))
    {
        return Ok(false);
    }
    if Input::current(conn, domain, work).await?.fingerprint() != fingerprint {
        return Ok(false);
    }
    if !job.context.is_empty() {
        let current = context::work(conn, domain, profile).await?;
        if job.context.iter().any(|insight| !current.contains(insight)) {
            return Ok(false);
        }
    }
    let current = context::current_topics(conn, domain, &job.topics).await?;
    Ok(job.topics.iter().all(|topic| current.contains(topic)))
}

async fn finish(
    conn: &mut PgConnection,
    need: &Need,
    job: Option<Uuid>,
    state: &str,
    reason: &str,
    published: usize,
) -> sqlx::Result<usize> {
    sqlx::query(
        "INSERT INTO insights_research_work_task_check
            (need_ref,change_ref,job_ref,state,reason,next_check_at)
         VALUES($1,$2,$3,$4,$5,CASE WHEN $4='waiting'
            AND $5 NOT IN ('original_body_unavailable','material_not_admitted')
            THEN scope_001_now()+interval '1 minute' END)
         ON CONFLICT(need_ref) DO UPDATE SET
            change_ref=excluded.change_ref,job_ref=excluded.job_ref,state=excluded.state,
            reason=excluded.reason,next_check_at=excluded.next_check_at,checked_at=scope_001_now()
         WHERE (insights_research_work_task_check.change_ref,insights_research_work_task_check.job_ref,
            insights_research_work_task_check.state,insights_research_work_task_check.reason,
            insights_research_work_task_check.next_check_at) IS DISTINCT FROM
            (excluded.change_ref,excluded.job_ref,excluded.state,excluded.reason,excluded.next_check_at)",
    )
    .bind(need.reference)
    .bind(need.change)
    .bind(job)
    .bind(state)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(published)
}

fn storage_error(error: FoundationError) -> sqlx::Error {
    match error {
        FoundationError::Database(error) => error,
        error => sqlx::Error::Protocol(error.to_string()),
    }
}
