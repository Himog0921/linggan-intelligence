//! Claims carry both instance and item generations. A claim is not dispatch admission.
use super::{ExecutorError, ExecutorFence};
use crate::ai_foundation::{TaskKey, batch_store::InputRef, rounds, selected_collection_scope};
use linggan_contracts::ai_limits::AI_LIMITS;
use linggan_evidence::selected_collection_run;
use linggan_storage_postgres::Database;
use serde_json::json;
use sqlx::Row;
use std::{collections::BTreeSet, time::Duration};
use uuid::Uuid;
const LEASE_SECONDS: i32 = 30;
// A topic packet can restore several frozen windows while this transaction owns the item row.
pub(super) const TOPIC_PREPARATION_TIMEOUT: Duration = Duration::from_secs(180);
const TOPIC_PREPARATION_LEASE_SECONDS: f64 = TOPIC_PREPARATION_TIMEOUT.as_secs() as f64 + 15.0;
const PRIORITY_MAX_BATCH_ITEMS: i32 = 8;
const PRIORITY_MAX_RUNNING: i32 = 2;
#[derive(Debug, Clone)]
pub struct ClaimedItem {
    pub item_ref: Uuid,
    pub batch_ref: Uuid,
    pub position: u32,
    pub task_key: TaskKey,
    pub task_config_ref: Uuid,
    pub kind: String,
    pub input: InputRef,
    pub lease_generation: i64,
    pub lease_token: Uuid,
    pub(crate) owner: ExecutorFence,
}
impl ClaimedItem {
    pub(crate) async fn skip_unattempted(
        &self,
        db: &Database,
        code: &'static str,
    ) -> Result<(), ExecutorError> {
        let mut tx = self.owner.begin(db, false).await?;
        let cancelled = self.lock_in(&mut tx).await?;
        let changed=sqlx::query("UPDATE linggan_ai_batch_item_control SET state=$2,usable=false,failure_code=$3,lease_token=NULL,lease_expires_at=NULL,lease_instance_ref=NULL,lease_instance_generation=NULL,finished_at=scope_001_now() WHERE item_ref=$1 AND attempt_count=0 AND invocation_ref IS NULL")
            .bind(self.item_ref).bind(if cancelled{"cancelled"}else{"skipped"}).bind(code).execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(ExecutorError::FenceLost);
        }
        rounds::evaluate_in(&mut tx, self.batch_ref).await?;
        tx.commit().await?;
        Ok(())
    }
    pub(crate) async fn check_selected_collection_in(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        material_class: &str,
    ) -> Result<(), ExecutorError> {
        let selected_item = matches!(
            self.input,
            InputRef::ContentUnderstanding {
                collection_run_ref: Some(_),
                ..
            } | InputRef::TopicResearch {
                collection_run_ref: Some(_),
                ..
            } | InputRef::TopicWorkResearchPoints {
                collection_run_ref: Some(_),
                ..
            } | InputRef::TopicAssignmentUnit {
                collection_run_ref: Some(_),
                ..
            }
        );
        if !selected_item && !selected_collection_run::configured() {
            return Ok(());
        }
        let Some(selected) = selected_collection_scope::lock_filter_in(tx).await? else {
            return Err(selected_collection_scope::scope_denied().into());
        };
        if material_class != "note_material"
            || !selected_item_allowed_in(tx, self.item_ref, &selected).await?
        {
            return Err(selected_collection_scope::scope_denied().into());
        }
        Ok(())
    }
    pub(crate) async fn lock_in(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<bool, ExecutorError> {
        // Cancellation and settlement own the batch before any item, avoiding lock upgrades.
        sqlx::query("SELECT batch_ref FROM linggan_ai_batch_control WHERE batch_ref=$1 FOR UPDATE")
            .bind(self.batch_ref)
            .fetch_one(&mut **tx)
            .await?;
        let cancelled=sqlx::query_scalar("SELECT b.cancel_requested FROM linggan_ai_batch_item_control c JOIN linggan_ai_batch_item item USING(item_ref) JOIN linggan_ai_batch_control b USING(batch_ref) WHERE c.item_ref=$1 AND c.state='running' AND c.lease_generation=$2 AND c.lease_token=$3 AND c.lease_instance_ref=$4 AND c.lease_instance_generation=$5 AND c.lease_expires_at>clock_timestamp() FOR UPDATE OF c")
            .bind(self.item_ref).bind(self.lease_generation).bind(self.lease_token).bind(self.owner.instance_ref()).bind(self.owner.generation()).fetch_optional(&mut **tx).await?;
        cancelled.ok_or(ExecutorError::FenceLost)
    }
    /// The extended lease is visible only to the transaction holding the batch/item locks.
    /// Commit restores the normal lease, and rollback leaves the original claim recoverable.
    pub(super) async fn lock_for_topic_preparation_in(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<bool, ExecutorError> {
        let cancelled = self.lock_in(tx).await?;
        if !cancelled {
            self.renew_in(tx, TOPIC_PREPARATION_LEASE_SECONDS).await?;
        }
        Ok(cancelled)
    }

    pub(super) async fn refresh_dispatch_lease_in(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<(), ExecutorError> {
        self.renew_in(tx, LEASE_SECONDS as f64).await
    }

    async fn renew_in(
        &self,
        tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
        seconds: f64,
    ) -> Result<(), ExecutorError> {
        let changed=sqlx::query("UPDATE linggan_ai_batch_item_control SET lease_expires_at=clock_timestamp()+make_interval(secs=>$4) WHERE item_ref=$1 AND state='running' AND lease_generation=$2 AND lease_token=$3 AND lease_instance_ref=$5 AND lease_instance_generation=$6 AND lease_expires_at>clock_timestamp()")
            .bind(self.item_ref).bind(self.lease_generation).bind(self.lease_token).bind(seconds).bind(self.owner.instance_ref()).bind(self.owner.generation()).execute(&mut **tx).await?;
        if changed.rows_affected() != 1 {
            return Err(ExecutorError::FenceLost);
        }
        Ok(())
    }

    pub async fn renew(&self, db: &Database) -> Result<(), ExecutorError> {
        let mut tx = self.owner.begin(db, false).await?;
        self.refresh_dispatch_lease_in(&mut tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub async fn defer(&self, db: &Database, reason: &str) -> Result<(), ExecutorError> {
        self.defer_at(db, reason, None).await
    }

    pub(super) async fn defer_until(
        &self,
        db: &Database,
        reason: &str,
        retry_at: &str,
    ) -> Result<(), ExecutorError> {
        self.defer_at(db, reason, Some(retry_at)).await
    }

    async fn defer_at(
        &self,
        db: &Database,
        reason: &str,
        retry_at: Option<&str>,
    ) -> Result<(), ExecutorError> {
        if reason.is_empty()
            || reason.len() > 80
            || !reason.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')
        {
            return Err(ExecutorError::Invalid);
        }
        let mut tx = self.owner.begin(db, false).await?;
        self.lock_in(&mut tx).await?;
        let pending: Option<bool>=sqlx::query_scalar("UPDATE linggan_ai_batch_item_control c SET state=CASE WHEN b.cancel_requested THEN 'cancelled' ELSE 'pending' END,usable=CASE WHEN b.cancel_requested THEN false ELSE NULL END,finished_at=CASE WHEN b.cancel_requested THEN scope_001_now() ELSE NULL END,lease_token=NULL,lease_expires_at=NULL,lease_instance_ref=NULL,lease_instance_generation=NULL,wait_reason=$4,next_attempt_at=COALESCE($7::text::timestamptz,clock_timestamp()+interval '5 seconds') FROM linggan_ai_batch_item item JOIN linggan_ai_batch_control b USING(batch_ref) WHERE c.item_ref=$1 AND item.item_ref=c.item_ref AND c.state='running' AND c.lease_generation=$2 AND c.lease_token=$3 AND c.lease_instance_ref=$5 AND c.lease_instance_generation=$6 AND c.attempt_count=0 AND c.invocation_ref IS NULL AND c.lease_expires_at>clock_timestamp() RETURNING c.state='pending'")
            .bind(self.item_ref).bind(self.lease_generation).bind(self.lease_token).bind(reason).bind(self.owner.instance_ref()).bind(self.owner.generation()).bind(retry_at).fetch_optional(&mut *tx).await?;
        let pending = pending.ok_or(ExecutorError::FenceLost)?;
        rounds::evaluate_in(&mut tx, self.batch_ref).await?;
        tx.commit().await?;
        if pending && let Some(retry_at) = retry_at {
            eprintln!("{}", json!({
                "event":"ai_item_deferred", "taskKey":self.task_key.as_str(),
                "itemRef":self.item_ref, "waitReason":reason, "nextAttemptAt":retry_at,
            }));
        }
        Ok(())
    }
}
pub async fn claim_next(
    db: &Database,
    owner: ExecutorFence,
) -> Result<Option<ClaimedItem>, ExecutorError> {
    claim_with_lens(db,owner,crate::ops_content_lens::enabled_from_env()).await
}

pub(super) async fn claim_with_lens(db:&Database,owner:ExecutorFence,lens_enabled:bool)->Result<Option<ClaimedItem>,ExecutorError>{
    let mut tx = owner.begin(db, true).await?;
    let Some(selected) = selected_collection_scope::filter_in(&mut tx).await? else {
        return Ok(None);
    };
    claim_in(tx, owner, lens_enabled, &selected).await
}

async fn claim_in(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    owner: ExecutorFence,
    lens_enabled: bool,
    selected: &selected_collection_scope::Filter,
) -> Result<Option<ClaimedItem>, ExecutorError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,4540139))")
        .bind(owner.instance_ref().to_string())
        .execute(&mut *tx)
        .await?;
    let capacity:bool=sqlx::query_scalar("SELECT (SELECT count(*) FROM linggan_ai_batch_item_control WHERE state='running' AND lease_instance_ref=$1)<concurrency FROM linggan_ai_executor_instance WHERE instance_ref=$1").bind(owner.instance_ref()).fetch_one(&mut *tx).await?;
    if !capacity {
        return Ok(None);
    }
    const CLAIM_BASE: &str = concat!(
        "SELECT item.item_ref,item.batch_ref,item.position,item.input_ref,b.task_key,b.task_config_ref,b.kind,c.lease_generation,priority.small_interactive AS claim_priority,CASE WHEN c.started_at IS NULL THEN (EXTRACT(EPOCH FROM (scope_001_now()-b.created_at))*1000)::bigint END AS first_claim_wait_ms FROM linggan_ai_batch_item_control c JOIN linggan_ai_batch_item item USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) JOIN linggan_ai_batch_control bc USING(batch_ref) JOIN linggan_ai_task t ON t.task_key=b.task_key JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=b.task_config_ref
         CROSS JOIN LATERAL (SELECT b.kind='interactive' AND b.item_count<=$4 AS small_interactive) priority
         WHERE c.state='pending' AND c.next_attempt_at<=scope_001_now() AND bc.state='open' AND NOT bc.cancel_requested AND t.lifecycle='active' AND t.task_key IN ('content_understanding','content_understanding_deep','model_probe','writing_legacy','creation_title','ocr_recognition','work_comparison','creator_research','comment_understanding','comment_problem_consolidation','direction_list_draft','direction_proposal','ops_title_label','creator_account_research','topic_research','topic_work_research_points') AND (b.task_key NOT IN ('direction_list_draft','direction_proposal') OR item.input_ref->>'kind'='operating_direction') AND (b.task_key<>'ops_title_label' OR $3) AND cfg.execution_contract=t.handler_contract AND c.attempt_count<$1 AND item.position<(bc.last_round_no+1)*$2 AND NOT EXISTS(SELECT 1 FROM linggan_ai_control switch WHERE switch.scope_key IN ('global','executor','task:'||b.task_key) AND NOT switch.enabled) AND (b.task_key<>'ocr_recognition' OR NOT EXISTS(SELECT 1 FROM linggan_ai_batch_item previous JOIN linggan_ai_batch_item_control previous_control USING(item_ref) WHERE previous.batch_ref=b.batch_ref AND previous.position<item.position AND (previous_control.state NOT IN('succeeded','failed','skipped','cancelled') OR previous_control.failure_code='ai_dispatch_unknown')))",
        " AND NOT EXISTS(SELECT 1 FROM linggan_model_config mc
          JOIN linggan_model_entry me ON me.model_ref=mc.model_ref
          JOIN linggan_model_connection_version mv ON mv.version_ref=me.connection_version_ref
          WHERE mc.config_ref=cfg.model_config_ref AND linggan_ai_billing_paused(mv.connection_ref))",
        " AND (NOT priority.small_interactive OR (
            SELECT count(*) FROM linggan_ai_batch_item running_item
            JOIN linggan_ai_batch_item_control running_control USING(item_ref)
            WHERE running_item.batch_ref=b.batch_ref AND running_control.state='running'
          )<$5)",
        include_str!("comment_understanding_order.sql"),
    );
    const CLAIM_ORDER: &str = " ORDER BY claim_priority DESC,b.created_at,b.batch_ref,item.position FOR UPDATE OF c SKIP LOCKED LIMIT 1";
    let scoped = selected.collection_run_ref.is_some();
    let sql = if scoped {
        format!(
            "WITH selected_collection AS (SELECT $6::uuid AS run_ref,$7::uuid AS domain_ref,$8::uuid[] AS work_refs) {CLAIM_BASE}{}{}",
            include_str!("selected_collection_item.sql"), CLAIM_ORDER
        )
    } else {
        format!("{CLAIM_BASE} AND NOT (item.input_ref ? 'collectionRunRef'){CLAIM_ORDER}")
    };
    let query = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(AI_LIMITS.max_attempts as i32)
        .bind(AI_LIMITS.round_size as i32)
        .bind(lens_enabled)
        .bind(PRIORITY_MAX_BATCH_ITEMS)
        .bind(PRIORITY_MAX_RUNNING);
    let query = if scoped {
        query
            .bind(selected.collection_run_ref)
            .bind(selected.domain)
            .bind(selected.works.as_deref())
    } else {
        query
    };
    let row = query.fetch_optional(&mut *tx).await?;
    let Some(row) = row else { return Ok(None) };
    let priority: bool = row.get("claim_priority");
    let first_claim_wait_ms: Option<i64> = row.get("first_claim_wait_ms");
    let item = lease_row(tx, owner, row, None).await?;
    eprintln!(
        "ai executor claimed task={} batch={} kind={} item={} priority={priority} first_claim_wait_ms={first_claim_wait_ms:?}",
        item.task_key.as_str(), item.batch_ref, item.kind, item.item_ref,
    );
    Ok(Some(item))
}

pub(super) async fn lease_row(
    mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
    owner: ExecutorFence,
    row: sqlx::postgres::PgRow,
    existing_token: Option<Uuid>,
) -> Result<ClaimedItem, ExecutorError> {
    let current_generation = row.get::<i64, _>("lease_generation");
    // A saved reply belongs to its original attempt. Only its executor owner changes.
    let (lease_token, generation) = match existing_token {
        Some(token) => (token, current_generation),
        None => (Uuid::new_v4(), current_generation.checked_add(1).ok_or(ExecutorError::Invalid)?),
    };
    let item_ref: Uuid = row.get("item_ref");
    sqlx::query("UPDATE linggan_ai_batch_item_control SET state='running',lease_generation=$2,lease_token=$3,lease_expires_at=clock_timestamp()+make_interval(secs=>$4),lease_instance_ref=$5,lease_instance_generation=$6,wait_reason=NULL,started_at=COALESCE(started_at,scope_001_now()) WHERE item_ref=$1")
        .bind(item_ref).bind(generation).bind(lease_token).bind(LEASE_SECONDS as f64).bind(owner.instance_ref()).bind(owner.generation()).execute(&mut *tx).await?;
    let item = claimed_row(&row, owner, generation, lease_token)?;
    tx.commit().await?;
    Ok(item)
}

pub(super) fn claimed_row(row: &sqlx::postgres::PgRow, owner: ExecutorFence, generation: i64, lease_token: Uuid) -> Result<ClaimedItem, ExecutorError> {
    Ok(ClaimedItem {
        item_ref: row.get("item_ref"),
        batch_ref: row.get("batch_ref"),
        position: row.get::<i32, _>("position") as u32,
        task_key: serde_json::from_value(json!(row.get::<String, _>("task_key")))
            .map_err(|_| ExecutorError::Invalid)?,
        task_config_ref: row.get("task_config_ref"),
        kind: row.get("kind"),
        input: serde_json::from_value(row.get("input_ref")).map_err(|_| ExecutorError::Invalid)?,
        lease_generation: generation,
        lease_token,
        owner,
    })
}
async fn selected_item_allowed_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    item_ref: Uuid,
    selected: &selected_collection_scope::Filter,
) -> Result<bool, sqlx::Error> {
    if selected.collection_run_ref.is_none() {
        return Ok(false);
    }
    sqlx::query_scalar(concat!(
        "WITH selected_collection AS (SELECT $2::uuid AS run_ref,$3::uuid AS domain_ref,$4::uuid[] AS work_refs)
         SELECT EXISTS(SELECT 1 FROM linggan_ai_batch_item item JOIN linggan_ai_batch b USING(batch_ref)
         WHERE item.item_ref=$1",
        include_str!("selected_collection_item.sql"),
        ")"
    ))
    .bind(item_ref)
    .bind(selected.collection_run_ref)
    .bind(selected.domain)
    .bind(selected.works.as_deref())
    .fetch_one(&mut **tx)
    .await
}

/// Attempted leases settle as unknown; recovery never blindly sends another provider request.
pub async fn recover_expired(db: &Database, owner: ExecutorFence) -> Result<u64, ExecutorError> {
    let mut tx = owner.begin_mode(db, false, true).await?;
    let rows=sqlx::query("WITH locked_batches AS MATERIALIZED (SELECT b.batch_ref FROM linggan_ai_batch_control b WHERE b.state='open' AND EXISTS(SELECT 1 FROM linggan_ai_batch_item item JOIN linggan_ai_batch_item_control c USING(item_ref) WHERE item.batch_ref=b.batch_ref AND c.state='running' AND NOT EXISTS(SELECT 1 FROM linggan_ai_returned_response saved WHERE saved.invocation_ref=c.invocation_ref) AND (c.lease_expires_at<=clock_timestamp() OR NOT linggan_ai_executor_is_owner(c.lease_instance_ref,c.lease_instance_generation,false))) ORDER BY b.batch_ref FOR UPDATE OF b SKIP LOCKED LIMIT 100) SELECT c.item_ref,c.attempt_count,c.invocation_ref,item.batch_ref,b.cancel_requested FROM linggan_ai_batch_item_control c JOIN linggan_ai_batch_item item USING(item_ref) JOIN locked_batches locked USING(batch_ref) JOIN linggan_ai_batch_control b USING(batch_ref) WHERE c.state='running' AND NOT EXISTS(SELECT 1 FROM linggan_ai_returned_response saved WHERE saved.invocation_ref=c.invocation_ref) AND (c.lease_expires_at<=clock_timestamp() OR NOT linggan_ai_executor_is_owner(c.lease_instance_ref,c.lease_instance_generation,false)) ORDER BY c.lease_expires_at,c.item_ref FOR UPDATE OF c SKIP LOCKED LIMIT 100").fetch_all(&mut *tx).await?;
    let mut batches = BTreeSet::new();
    for row in &rows {
        let attempted = row.get::<i32, _>("attempt_count") > 0;
        if attempted {
            let returned: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_ai_returned_response WHERE invocation_ref=$1)")
                .bind(row.get::<Option<Uuid>, _>("invocation_ref")).fetch_one(&mut *tx).await?;
            if returned { continue; }
            crate::model_invocation::finish_invocation_in(
                &mut tx,
                row.get("invocation_ref"),
                None,
                false,
                Some("ai_dispatch_unknown"),
                &json!({"executorRecovery":true}),
            )
            .await
            .map_err(|_| ExecutorError::Invalid)?;
        }
        let cancelled: bool = row.get("cancel_requested");
        sqlx::query("UPDATE linggan_ai_batch_item_control SET state=$2,usable=$3,failure_code=$4,counts_as_failure=$5,finished_at=CASE WHEN $2='pending' THEN NULL ELSE scope_001_now() END,lease_token=NULL,lease_expires_at=NULL,lease_instance_ref=NULL,lease_instance_generation=NULL,wait_reason=CASE WHEN $2='pending' THEN 'unattempted_lease_recovered' ELSE NULL END WHERE item_ref=$1")
            .bind(row.get::<Uuid,_>("item_ref")).bind(if attempted{"failed"}else if cancelled{"cancelled"}else{"pending"})
            .bind(if attempted||cancelled{Some(false)}else{None}).bind(if attempted{Some("ai_dispatch_unknown")}else{None}).bind(attempted).execute(&mut *tx).await?;
        batches.insert(row.get::<Uuid, _>("batch_ref"));
    }
    for batch in batches {
        rounds::evaluate_in(&mut tx, batch).await?;
    }
    tx.commit().await?;
    Ok(rows.len() as u64)
}

#[cfg(test)]
#[path = "selected_collection_tests.rs"]
mod selected_collection_tests;
