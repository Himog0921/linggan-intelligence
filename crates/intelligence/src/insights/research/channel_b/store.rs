use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use super::{current::Need, outcome};

pub(super) async fn select_in(
    tx: &mut PgConnection,
    scope: super::Scope<'_>,
    stage: &str,
    origin: &str,
    id: Option<Uuid>,
    after: Option<Uuid>,
    limit: i64,
) -> sqlx::Result<Vec<Need>> {
    sqlx::query(include_str!("select.sql"))
        .bind(scope.domain)
        .bind(stage)
        .bind(origin)
        .bind(id)
        .bind(after)
        .bind(limit)
        .bind(scope.profiles)
        .fetch_all(tx)
        .await?
        .into_iter()
        .map(Need::from_row)
        .collect()
}

pub(super) async fn start_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    work: Uuid,
    stage: &str,
    origin: &str,
    method: &str,
    fingerprint: &str,
) -> sqlx::Result<Uuid> {
    sqlx::query_scalar(
        "INSERT INTO insights_comment_b_unit(domain_ref,work_ref,stage,origin,method,input_fingerprint,state)
         VALUES($1,$2,$3,$4,$5,$6,'running') RETURNING unit_ref",
    )
    .bind(domain)
    .bind(work)
    .bind(stage)
    .bind(origin)
    .bind(method)
    .bind(fingerprint)
    .fetch_one(&mut **tx)
    .await
}

pub(super) async fn register_in(
    tx: &mut Transaction<'_, Postgres>,
    unit: Uuid,
    need: &Need,
    position: i32,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO insights_comment_b_unit_target(unit_ref,need_ref,source_ref,position,parent_source_ref,state)
         VALUES($1,$2,$3,$4,$5,'running')",
    )
    .bind(unit)
    .bind(need.id)
    .bind(need.source)
    .bind(position)
    .bind(need.parent_source())
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) struct TargetResult {
    pub state: &'static str,
    pub reason: Option<&'static str>,
    pub result: Option<Value>,
}

impl TargetResult {
    pub fn from_comment(result: Value) -> Self {
        Self {
            state: outcome(&result),
            reason: (result["outcome"] == "needs_context").then_some("model_needs_context"),
            result: Some(result),
        }
    }

    pub fn failed(reason: &'static str) -> Self {
        Self {
            state: "failed",
            reason: Some(reason),
            result: None,
        }
    }

    pub fn withheld(reason: &'static str) -> Self {
        Self {
            state: "withheld",
            reason: Some(reason),
            result: None,
        }
    }
}

pub(super) async fn mark_planned_in(
    tx: &mut Transaction<'_, Postgres>,
    unit: Uuid,
) -> sqlx::Result<()> {
    sqlx::query("UPDATE insights_comment_b_unit_target SET state='planned' WHERE unit_ref=$1")
        .bind(unit)
        .execute(&mut **tx)
        .await?;
    sqlx::query("UPDATE insights_comment_b_unit SET state='planned' WHERE unit_ref=$1")
        .bind(unit)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct LegacyReceipt {
    pub binding_ref: Uuid,
    pub result_ref: Uuid,
    pub invocation_ref: Uuid,
}

pub(super) async fn finish_target_in(
    tx: &mut Transaction<'_, Postgres>,
    unit: Uuid,
    need: Uuid,
    outcome: &TargetResult,
    legacy: Option<LegacyReceipt>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE insights_comment_b_unit_target SET state=$3,reason=$4,result=$5,
           binding_ref=$6,result_ref=$7,invocation_ref=$8
         WHERE unit_ref=$1 AND need_ref=$2 AND state='running'",
    )
    .bind(unit)
    .bind(need)
    .bind(outcome.state)
    .bind(outcome.reason)
    .bind(&outcome.result)
    .bind(legacy.map(|old| old.binding_ref))
    .bind(legacy.map(|old| old.result_ref))
    .bind(legacy.map(|old| old.invocation_ref))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn finish_unit_in(
    tx: &mut Transaction<'_, Postgres>,
    unit: Uuid,
    reason: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE insights_comment_b_unit u SET state=CASE
           WHEN outcomes.is_unknown THEN 'dispatch_unknown'
           WHEN outcomes.all_accepted THEN 'succeeded'
           WHEN outcomes.any_accepted THEN 'partial'
           ELSE 'failed' END,reason=$2,finished_at=scope_001_now()
         FROM (SELECT bool_or(state='dispatch_unknown') AS is_unknown,
                     bool_and(state IN ('accepted','needs_context')) AS all_accepted,
                     bool_or(state IN ('accepted','needs_context')) AS any_accepted
               FROM insights_comment_b_unit_target WHERE unit_ref=$1) outcomes
         WHERE u.unit_ref=$1 AND u.state='running'",
    )
    .bind(unit)
    .bind(reason)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
