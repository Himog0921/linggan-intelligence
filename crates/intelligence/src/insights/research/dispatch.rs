//! P16 paid research uses the regular AI queue and invocation ledger. A lane
//! supplies one frozen packet and owns its evidence and result qualification.
use crate::{
    ai_foundation::{
        TaskKey,
        batch_store::{self, BatchInput, BatchKind, InputRef},
        store::{Command, FoundationError},
        transport::ResponseSchema,
    },
    research_text::content_hash,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Acquire, PgConnection, Postgres, Row, Transaction};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    WorkL2,
    CommentUnit,
    CommentDiscovery,
}

impl Lane {
    pub(crate) fn task(self) -> TaskKey {
        match self {
            Self::WorkL2 => TaskKey::ContentUnderstandingDeep,
            Self::CommentUnit => TaskKey::CommentUnderstanding,
            Self::CommentDiscovery => TaskKey::TopicResearch,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::WorkL2 => "work_l2",
            Self::CommentUnit => "comment_unit",
            Self::CommentDiscovery => "comment_discovery",
        }
    }

    fn method(self) -> &'static str {
        match self {
            Self::WorkL2 => super::work_lane::METHOD,
            Self::CommentUnit => crate::ai_foundation::comment_understanding::CONTRACT,
            Self::CommentDiscovery => super::reader_assets::DISCOVERY_METHOD,
        }
    }

    pub(crate) fn material_classes(self) -> &'static [&'static str] {
        match self {
            Self::WorkL2 => &["note_material"],
            Self::CommentUnit | Self::CommentDiscovery => &["note_material", "comment_material"],
        }
    }
}

/// Keep suspect contact information local. This is a narrow hold for manual
/// review, never a claim that all other text is anonymous.
pub(super) fn requires_contact_review(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if [
        "@",
        "＠",
        "http://",
        "https://",
        "www.",
        "微信号：",
        "手机号：",
        "联系方式：",
        "微信号:",
        "手机号:",
        "联系方式:",
    ]
    .iter()
    .any(|marker| lower.contains(marker))
    {
        return true;
    }
    let mut digits = 0;
    for ch in text.chars() {
        if ch.is_ascii_digit() || ('０'..='９').contains(&ch) {
            digits += 1;
            if digits >= 7 {
                return true;
            }
        } else if !matches!(ch, ' ' | '-' | '－') {
            digits = 0;
        }
    }
    false
}

#[test]
fn outbound_contact_review_does_not_rewrite_quotations() {
    for text in [
        "请看 HTTPS://example.invalid",
        "联系方式：家长群",
        "＠一位家长",
        "123 4567",
        "１３８-００００-００００",
    ] {
        assert!(requires_contact_review(text));
    }
    assert!(!requires_contact_review(
        "孩子用了 20 分钟，第 3 天重新读了一遍题。"
    ));
}

pub struct Job {
    pub job_ref: Uuid,
    pub lane: Lane,
    pub domain: Uuid,
    pub work: Uuid,
    pub policy_revision: i64,
    pub fingerprint: String,
    pub method: String,
    pub system: String,
    pub prompt: String,
    pub schema: ResponseSchema,
    pub evidence: Value,
}

pub(crate) struct Binding {
    pub approval: Uuid,
    pub task_config: Uuid,
    pub model_config: Uuid,
    pub connection: Uuid,
    pub price: Uuid,
    pub prompt: Option<Uuid>,
    pub skill: Option<Uuid>,
}

async fn binding_in(conn: &mut PgConnection, job: &Job) -> sqlx::Result<Option<Binding>> {
    if job.method != job.lane.method() {
        return Ok(None);
    }
    let row = sqlx::query(
        "SELECT approval_ref,task_config_ref,model_config_ref,connection_version_ref,price_ref,
                prompt_version_ref,skill_version_ref
         FROM insights_research_dispatch_active_scope
         WHERE domain_ref=$1 AND work_ref=$2 AND lane=$3 AND policy_revision=$4 AND method=$5",
    )
    .bind(job.domain)
    .bind(job.work)
    .bind(job.lane.key())
    .bind(i32::try_from(job.policy_revision).map_err(|_| invalid("invalid policy revision"))?)
    .bind(&job.method)
    .fetch_optional(conn)
    .await?;
    row.map(|r| {
        Ok(Binding {
            approval: r.try_get("approval_ref")?,
            task_config: r.try_get("task_config_ref")?,
            model_config: r.try_get("model_config_ref")?,
            connection: r.try_get("connection_version_ref")?,
            price: r.try_get("price_ref")?,
            prompt: r.try_get("prompt_version_ref")?,
            skill: r.try_get("skill_version_ref")?,
        })
    })
    .transpose()
}

fn invalid(reason: &'static str) -> sqlx::Error {
    sqlx::Error::InvalidArgument(reason.into())
}

fn database_error(error: FoundationError) -> sqlx::Error {
    match error {
        FoundationError::Database(error) => error,
        _ => invalid("invalid research dispatch command"),
    }
}

fn packet_digest(job: &Job) -> String {
    content_hash(
        &json!([
            job.domain,
            job.work,
            job.lane,
            job.policy_revision,
            job.method,
            job.fingerprint,
            job.system,
            job.prompt,
            job.schema,
            job.evidence
        ])
        .to_string(),
    )
}

/// Uses the regular Automatic queue. An absent approval leaves the lane in
/// its normal waiting path without writing a command or taking a work slot.
pub async fn enqueue_in(
    tx: &mut Transaction<'_, Postgres>,
    job: &Job,
) -> sqlx::Result<Option<Uuid>> {
    let digest = packet_digest(job);
    let mut command = Command::begin_in(
        tx.begin().await?,
        job.job_ref,
        "insights_research_dispatch",
        &json!({"requestDigest":digest, "jobRef":job.job_ref}),
    )
    .await
    .map_err(database_error)?;
    if command.replay::<Value>().map_err(database_error)?.is_some() {
        return Ok(Some(job.job_ref));
    }

    let Some(binding) = binding_in(&mut command.tx, job).await? else {
        return Ok(None);
    };
    let Some(binding) = active_binding_in(&mut command.tx, job, binding.approval).await? else {
        return Ok(None);
    };
    let items = [BatchInput {
        item_key: job.job_ref.to_string(),
        input: InputRef::InsightsResearch {
            job_ref: job.job_ref,
            lane: job.lane,
        },
    }];
    let input_hash =
        batch_store::input_hash(job.lane.task(), &items, false).map_err(database_error)?;
    let batch = match batch_store::insert_batch(
        &mut command.tx,
        job.job_ref,
        job.lane.task(),
        binding.task_config,
        BatchKind::Automatic,
        &items,
        &input_hash,
    )
    .await
    {
        Ok(batch) => batch,
        Err(
            FoundationError::AdmissionDenied(_)
            | FoundationError::ConfigurationIncomplete
            | FoundationError::NotConnected,
        ) => return Ok(None),
        Err(error) => return Err(database_error(error)),
    };
    let item: Uuid =
        sqlx::query_scalar("SELECT item_ref FROM linggan_ai_batch_item WHERE batch_ref=$1")
            .bind(batch)
            .fetch_one(&mut *command.tx)
            .await?;
    sqlx::query(
        "INSERT INTO insights_research_dispatch_enrollment(approval_ref,work_ref)
         SELECT approval_ref,$2 FROM insights_research_dispatch_approval
         WHERE approval_ref=$1 AND NOT ($2=ANY(work_refs))
         ON CONFLICT DO NOTHING",
    )
    .bind(binding.approval)
    .bind(job.work)
    .execute(&mut *command.tx)
    .await?;
    sqlx::query(
        "INSERT INTO insights_research_dispatch_job(job_ref,approval_ref,lane,domain_ref,work_ref,
           policy_revision,method,input_fingerprint,request_digest,system_prompt,user_prompt,
           response_schema,evidence,batch_ref,item_ref)
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15)",
    )
    .bind(job.job_ref)
    .bind(binding.approval)
    .bind(job.lane.key())
    .bind(job.domain)
    .bind(job.work)
    .bind(i32::try_from(job.policy_revision).map_err(|_| invalid("invalid policy revision"))?)
    .bind(&job.method)
    .bind(&job.fingerprint)
    .bind(&digest)
    .bind(&job.system)
    .bind(&job.prompt)
    .bind(json!(job.schema))
    .bind(&job.evidence)
    .bind(batch)
    .bind(item)
    .execute(&mut *command.tx)
    .await?;
    command
        .finish(json!({"jobRef":job.job_ref,"batchRef":batch,"itemRef":item}))
        .await
        .map_err(database_error)?;
    Ok(Some(job.job_ref))
}

async fn lock_approval_in(conn: &mut PgConnection, approval: Uuid) -> sqlx::Result<()> {
    sqlx::query("SELECT approval_ref FROM insights_research_dispatch_approval WHERE approval_ref=$1 FOR UPDATE")
        .bind(approval)
        .fetch_one(conn)
        .await?;
    Ok(())
}

pub(crate) async fn frozen_in(
    conn: &mut PgConnection,
    job_ref: Uuid,
    batch: Uuid,
    item: Uuid,
) -> sqlx::Result<(Job, String, Uuid)> {
    let row = sqlx::query(
        "SELECT * FROM insights_research_dispatch_job WHERE job_ref=$1 AND batch_ref=$2 AND item_ref=$3",
    )
    .bind(job_ref)
    .bind(batch)
    .bind(item)
    .fetch_one(conn)
    .await?;
    let lane = serde_json::from_value(json!(row.try_get::<String, _>("lane")?))
        .map_err(|_| invalid("invalid research lane"))?;
    let schema = serde_json::from_value(row.try_get("response_schema")?)
        .map_err(|_| invalid("invalid research response schema"))?;
    let job = Job {
        job_ref,
        lane,
        domain: row.try_get("domain_ref")?,
        work: row.try_get("work_ref")?,
        policy_revision: i64::from(row.try_get::<i32, _>("policy_revision")?),
        fingerprint: row.try_get("input_fingerprint")?,
        method: row.try_get("method")?,
        system: row.try_get("system_prompt")?,
        prompt: row.try_get("user_prompt")?,
        schema,
        evidence: row.try_get("evidence")?,
    };
    let digest: String = row.try_get("request_digest")?;
    if packet_digest(&job) != digest {
        return Err(invalid("different frozen research packet"));
    }
    Ok((job, digest, row.try_get("approval_ref")?))
}

pub(crate) async fn active_binding_in(
    conn: &mut PgConnection,
    job: &Job,
    approval: Uuid,
) -> sqlx::Result<Option<Binding>> {
    lock_approval_in(conn, approval).await?;
    Ok(binding_in(conn, job)
        .await?
        .filter(|binding| binding.approval == approval))
}

pub(crate) async fn target_current_in(conn: &mut PgConnection, job: &Job) -> sqlx::Result<bool> {
    match job.lane {
        Lane::WorkL2 => {
            super::work_lane::dispatch_current_in(conn, job.job_ref, &job.fingerprint, &job.prompt)
                .await
        }
        Lane::CommentUnit | Lane::CommentDiscovery => {
            super::channel_b::dispatch_current_in(conn, job.job_ref, &job.fingerprint).await
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReceiptState {
    Returned,
    Failed,
    DispatchUnknown,
    Withheld,
}

pub struct Receipt {
    pub invocation: Uuid,
    pub batch: Uuid,
    pub item: Uuid,
    pub state: ReceiptState,
    pub reason: Option<String>,
    pub output: Option<Value>,
}

/// Generic queue recovery can close an ambiguous call before the lane sees it.
/// Read the original invocation fence in either case.
pub async fn receipt_in(
    tx: &mut Transaction<'_, Postgres>,
    job_ref: Uuid,
) -> sqlx::Result<Option<Receipt>> {
    let row = sqlx::query(
        "SELECT c.invocation_ref,j.batch_ref,j.item_ref,j.approval_ref,
                coalesce(r.reason,c.failure_code) AS reason,r.output,
                coalesce(r.state,CASE WHEN c.failure_code='ai_dispatch_unknown' THEN 'dispatch_unknown' END) AS receipt_state
         FROM insights_research_dispatch_job j
         JOIN linggan_ai_batch_item_control c USING(item_ref)
         LEFT JOIN insights_research_dispatch_receipt r USING(job_ref,invocation_ref)
         WHERE j.job_ref=$1 AND c.invocation_ref IS NOT NULL
               AND (r.state IS NOT NULL OR c.failure_code='ai_dispatch_unknown')",
    )
    .bind(job_ref)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(r) = row else { return Ok(None) };
    let state = match r.try_get::<&str, _>("receipt_state")? {
        "returned" => ReceiptState::Returned,
        "failed" => ReceiptState::Failed,
        "dispatch_unknown" => ReceiptState::DispatchUnknown,
        "withheld" => ReceiptState::Withheld,
        _ => return Err(invalid("invalid research dispatch receipt")),
    };
    let mut receipt = Receipt {
        invocation: r.try_get("invocation_ref")?,
        batch: r.try_get("batch_ref")?,
        item: r.try_get("item_ref")?,
        state,
        reason: r.try_get("reason")?,
        output: r.try_get("output")?,
    };
    if state == ReceiptState::Returned {
        let (job, _, approval) = frozen_in(tx, job_ref, receipt.batch, receipt.item).await?;
        if active_binding_in(tx, &job, approval).await?.is_none() {
            receipt.state = ReceiptState::Withheld;
            receipt.output = None;
            receipt.reason = Some("insights_research_withheld".into());
        }
    }
    Ok(Some(receipt))
}

pub async fn unattempted_reason_in(
    tx: &mut Transaction<'_, Postgres>,
    job_ref: Uuid,
) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar(
        "SELECT coalesce(c.failure_code,'research_dispatch_cancelled')
         FROM insights_research_dispatch_job j JOIN linggan_ai_batch_item_control c USING(item_ref)
         WHERE j.job_ref=$1 AND c.invocation_ref IS NULL AND c.state IN ('skipped','cancelled','failed')",
    )
    .bind(job_ref)
    .fetch_optional(&mut **tx)
    .await
}

#[cfg(test)]
pub(crate) mod test_fixture;

#[cfg(test)]
mod tests;
