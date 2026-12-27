//! Serialize each task's day admission and bind insertion to that same database instant.
//! A midnight boundary cannot make the reservation read one day and charge another.
use super::{ExecutorError, probe, queue::ClaimedItem};
use crate::ai_foundation::{TaskKey, store::FoundationError};
use linggan_storage_postgres::Database;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

/// A task supplies its own request identity, price (if known), timeout and evidence.
/// Admission, reservation and execution-contract stamping stay in the caller's transaction.
pub(super) struct Invocation {
    pub reference: Uuid,
    pub connection: Uuid,
    pub model: Option<Uuid>,
    pub config: Option<Uuid>,
    pub operation: &'static str,
    pub hash: String,
    pub reservation: i64,
    pub admitted: String,
    pub deadline_seconds: f64,
    pub egress: Uuid,
    pub result: serde_json::Value,
    pub price: Option<Uuid>,
}

impl Invocation {
    pub async fn insert_in(
        self,
        tx: &mut Transaction<'_, Postgres>,
        item: &ClaimedItem,
    ) -> Result<(), sqlx::Error> {
        self.insert_scoped_in(tx, item, None).await
    }

    pub async fn insert_scoped_in(
        self,
        tx: &mut Transaction<'_, Postgres>,
        item: &ClaimedItem,
        domain: Option<Uuid>,
    ) -> Result<(), sqlx::Error> {
        let bucket = if item.task_key == TaskKey::ModelProbe {
            "probe"
        } else {
            "task_day"
        };
        sqlx::query(
            "INSERT INTO linggan_model_invocation(
                invocation_ref,connection_version_ref,model_ref,config_ref,operation,request_hash,
                state,reserved_tokens,charged_tokens,task_key,task_config_ref,batch_ref,round_no,
                quota_bucket,classification_source,dispatch_admitted_at,deadline_at,egress_event_ref,
                result,created_at,price_ref,budget_domain_ref)
             VALUES($1,$2,$3,$4,$5,$6,'running',$7,$7,$8,$9,$10,$11,$12,'producer_v1',
                $13::text::timestamptz,$13::text::timestamptz+make_interval(secs=>$14),
                $15,$16,$13::text::timestamptz,$17,$18)",
        )
        .bind(self.reference)
        .bind(self.connection)
        .bind(self.model)
        .bind(self.config)
        .bind(self.operation)
        .bind(self.hash)
        .bind(self.reservation)
        .bind(item.task_key.as_str())
        .bind(item.task_config_ref)
        .bind(item.batch_ref)
        .bind((item.position / linggan_contracts::ai_limits::AI_LIMITS.round_size + 1) as i32)
        .bind(bucket)
        .bind(self.admitted)
        .bind(self.deadline_seconds)
        .bind(self.egress)
        .bind(self.result)
        .bind(self.price)
        .bind(domain)
        .execute(&mut **tx)
        .await?;
        Ok(())
    }
}

pub(super) async fn preflight(db: &Database, item: &ClaimedItem) -> Result<(), ExecutorError> {
    // Probes freeze different limits in the input. Catalogue listing has no reservation.
    let probe_reservation = probe::reservation(&item.input)?;
    let mut conn = db.pool().acquire().await?;
    let (at, _, exhausted) = check_in(
        &mut conn,
        item.task_key,
        item.task_config_ref,
        probe_reservation,
    )
    .await?;
    if exhausted {
        return Err(exhausted_at(&mut conn, &at).await?);
    }
    Ok(())
}

async fn check_in(
    conn: &mut PgConnection,
    task: TaskKey,
    config: Uuid,
    reservation: Option<i64>,
) -> Result<(String, String, bool), ExecutorError> {
    Ok(sqlx::query_as(
        "WITH instant AS MATERIALIZED (SELECT scope_001_now() AS at)
         SELECT instant.at::text,cfg.budget_mode,
           COALESCE(cfg.budget_mode='capped' AND (
             SELECT COALESCE(sum(usage.charged_tokens),0) FROM linggan_ai_budget_usage usage
             WHERE usage.task_key=cfg.task_key AND usage.budget_day=linggan_ai_budget_day(instant.at)
           ) + COALESCE($3, model.input_token_limit::bigint + model.output_token_limit) > cfg.daily_token_limit,false)
         FROM linggan_ai_task_config cfg CROSS JOIN instant
         LEFT JOIN linggan_model_config model ON model.config_ref=cfg.model_config_ref
         WHERE cfg.task_config_ref=$1 AND cfg.task_key=$2",
    )
    .bind(config)
    .bind(task.as_str())
    .bind(reservation)
    .fetch_one(conn)
    .await?)
}

async fn exhausted_at(conn: &mut PgConnection, at: &str) -> Result<ExecutorError, ExecutorError> {
    let retry_at = sqlx::query_scalar(
        "SELECT ((linggan_ai_budget_day($1::text::timestamptz)+1)::timestamp
                 AT TIME ZONE 'Asia/Shanghai')::text",
    )
    .bind(at)
    .fetch_one(conn)
    .await?;
    Ok(ExecutorError::DailyBudgetExhausted { retry_at })
}

pub(super) async fn admit_in(
    tx: &mut Transaction<'_, Postgres>,
    task: TaskKey,
    config: Uuid,
    reservation: u64,
) -> Result<String, ExecutorError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended(current_database()||':'||current_schema()||':ai-budget:'||$1,4540139))")
        .bind(task.as_str()).execute(&mut **tx).await?;
    let reservation = i64::try_from(reservation).map_err(|_| ExecutorError::Invalid)?;
    let (admitted_at, mode, exhausted) = check_in(tx, task, config, Some(reservation)).await?;
    if mode == "unconfigured" {
        return Err(
            FoundationError::AdmissionDenied(vec!["daily_budget_unconfigured".into()]).into(),
        );
    }
    if exhausted {
        return Err(exhausted_at(tx, &admitted_at).await?);
    }
    Ok(admitted_at)
}

pub(super) async fn latest_price_in(
    tx: &mut Transaction<'_, Postgres>,
    model: Option<Uuid>,
    endpoint: Uuid,
) -> Result<Option<Uuid>, ExecutorError> {
    Ok(sqlx::query_scalar("SELECT price.price_ref FROM linggan_model_price price
        JOIN linggan_ai_model_identity identity USING(identity_ref)
        JOIN linggan_model_connection_version v ON v.connection_ref=identity.connection_ref
        JOIN linggan_model_entry m ON m.connection_version_ref=v.version_ref AND m.model_id=identity.model_id
        WHERE m.model_ref=$1 AND price.endpoint_ref=$2 ORDER BY price.revision_sequence DESC LIMIT 1")
        .bind(model).bind(endpoint).fetch_optional(&mut **tx).await?)
}

/// Reserve a conservative USD amount before dispatch. The database serializes creative tasks
/// and leaves ambiguous calls charged at their reservation until a known cost is available.
pub(super) async fn reserve_creative_in(
    tx: &mut Transaction<'_, Postgres>,
    invocation: Uuid,
    price: Option<Uuid>,
    tokens: i64,
    admitted_at: &str,
) -> Result<(), ExecutorError> {
    let outcome: String =
        sqlx::query_scalar("SELECT linggan_creation_ai_reserve($1,$2,$3,$4::text::timestamptz)")
            .bind(invocation)
            .bind(price)
            .bind(tokens)
            .bind(admitted_at)
            .fetch_one(&mut **tx)
            .await?;
    if outcome != "reserved" {
        return Err(FoundationError::AdmissionDenied(vec![outcome]).into());
    }
    Ok(())
}
