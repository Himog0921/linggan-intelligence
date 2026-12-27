//! Run a P16 packet through the same executor, transport and immutable usage
//! receipts as other research calls. Lane consumers validate the returned JSON.
use super::{
    super::{ExecutorError, budget, dispatch, preparation, queue::ClaimedItem, receipt},
    returned,
};
use crate::{
    ai_foundation::{
        TaskKey, admission,
        batch_store::InputRef,
        billing_pause,
        store::FoundationError,
        transport_store::{self, FrozenModel},
    },
    insights::research::dispatch::{self as research, Binding, Job, Lane},
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiRequest, PiResponse, safe_result},
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(super) struct Publication {
    job: Uuid,
    invocation: Uuid,
}

fn denied(code: &'static str) -> ExecutorError {
    FoundationError::AdmissionDenied(vec![code.into()]).into()
}

async fn qualified_model_in(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    binding: &Binding,
    lane: Lane,
) -> Result<(FrozenModel, Vec<Uuid>), ExecutorError> {
    if item.task_config_ref != binding.task_config
        || item.task_key != lane.task()
        || item.kind != "automatic"
    {
        return Err(denied("research_dispatch_binding_changed"));
    }
    admission::check_queue_configuration(tx, item.task_key, item.task_config_ref, false).await?;
    admission::check_queue_input_scope(tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    let model = transport_store::load_frozen_in(tx, binding.model_config).await?;
    let price = budget::latest_price_in(tx, model.current_model_ref, model.endpoint_ref).await?;
    if model.connection_version_ref != binding.connection
        || price != Some(binding.price)
        || model.current_model_ref.is_none()
        || model.limits.attempts != 1
        || (item.task_key == TaskKey::ContentUnderstandingDeep
            && model.limits.thinking_level != "high")
    {
        return Err(denied("research_dispatch_binding_changed"));
    }
    let events = sqlx::query_scalar(
        "SELECT event_ref FROM linggan_ai_current_egress
         WHERE endpoint_ref=$1 AND task_key=$2 AND material_class=ANY($3) AND allowed
         ORDER BY material_class",
    )
    .bind(model.endpoint_ref)
    .bind(item.task_key.as_str())
    .bind(lane.material_classes())
    .fetch_all(&mut **tx)
    .await?;
    if events.len() != lane.material_classes().len() {
        return Err(denied("egress_not_approved"));
    }
    Ok((model, events))
}

async fn priced_reservation_in(
    tx: &mut Transaction<'_, Postgres>,
    binding: &Binding,
    lane: Lane,
    input: u64,
    output: u64,
) -> Result<String, ExecutorError> {
    // The approval row is locked for the lifetime of this reservation's transaction.
    // In-flight calls keep their hold; a finished call of unknown cost halts this window.
    let (denial, hold): (Option<String>, Option<String>) = sqlx::query_as(
        "WITH estimate AS (
           SELECT a.max_pico_usd,t.max_call_pico_usd,
                  CASE WHEN p.input_micro_usd_per_million IS NOT NULL
                        AND p.output_micro_usd_per_million IS NOT NULL
                        AND p.cached_read_micro_usd_per_million IS NOT NULL
                        AND p.cached_write_micro_usd_per_million IS NOT NULL THEN
                   $3::bigint::numeric*greatest(p.input_micro_usd_per_million,
                       p.cached_read_micro_usd_per_million,p.cached_write_micro_usd_per_million)
                   +$4::bigint::numeric*p.output_micro_usd_per_million END AS amount
           FROM insights_research_dispatch_approval a JOIN insights_research_dispatch_task t USING(approval_ref)
           JOIN linggan_model_price p USING(price_ref)
           WHERE a.approval_ref=$1 AND t.task_key=$2
         ), usage AS (
           SELECT coalesce(sum(coalesce(quote_pico_usd,reserved_pico_usd)),0) AS held,
                  count(*) FILTER(WHERE state<>'running' AND quote_pico_usd IS NULL) AS unknown
           FROM insights_research_dispatch_cost WHERE approval_ref=$1
         )
         SELECT CASE WHEN amount IS NULL THEN 'research_dispatch_price_unknown'
                     WHEN unknown>0 THEN 'research_dispatch_cost_unknown'
                     WHEN amount>max_call_pico_usd THEN 'research_dispatch_call_cap'
                     WHEN held+amount>max_pico_usd THEN 'research_dispatch_budget_exhausted'
                END, amount::text FROM estimate CROSS JOIN usage",
    )
    .bind(binding.approval)
    .bind(lane.task().as_str())
    .bind(i64::try_from(input).map_err(|_| ExecutorError::Invalid)?)
    .bind(i64::try_from(output).map_err(|_| ExecutorError::Invalid)?)
    .fetch_one(&mut **tx)
    .await?;
    if let Some(reason) = denial {
        return Err(FoundationError::AdmissionDenied(vec![reason]).into());
    }
    hold.ok_or(ExecutorError::Invalid)
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<(PiRequest, Publication), ExecutorError> {
    let InputRef::InsightsResearch { job_ref, .. } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Err(denied("batch_cancelled"));
    }
    let (job, digest, approval) =
        research::frozen_in(&mut tx, job_ref, item.batch_ref, item.item_ref).await?;
    let binding = research::active_binding_in(&mut tx, &job, approval)
        .await?
        .ok_or_else(|| denied("research_dispatch_scope_closed"))?;
    let qualified = qualified_model_in(&mut tx, item, &binding, job.lane).await?;
    let (model, _) = &qualified;
    item.check_selected_collection_in(&mut tx, job.lane.material_classes()[0])
        .await?;
    if secrets.is_synthetic()
        && !(model.local_endpoint && model.base_url.starts_with("http://127.0.0.1:"))
    {
        return Err(denied("synthetic_endpoint_required"));
    }
    // The frozen lane method owns the complete prompt. The source task config
    // provides the approved model and controls; its separate Skill stays with
    // the original task handler.
    let workspace =
        sqlx::query_scalar("SELECT workspace_ref FROM linggan_model_workspace WHERE singleton")
            .fetch_one(&mut *tx)
            .await?;
    let request = model.request(
        secrets.get(workspace, model.secret_ref)?,
        job.system.clone(),
        job.prompt.clone(),
        Some(job.schema.clone()),
    );
    request.wire_bytes()?;
    let publication =
        reserve_call_in(&mut tx, item, &job, &binding, &qualified, &request, &digest).await?;
    tx.commit().await?;
    Ok((request, publication))
}

async fn reserve_call_in(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    job: &Job,
    binding: &Binding,
    qualified: &(FrozenModel, Vec<Uuid>),
    request: &PiRequest,
    digest: &str,
) -> Result<Publication, ExecutorError> {
    let (model, events) = qualified;
    let reservation = model
        .limits
        .input_tokens
        .checked_add(model.limits.output_tokens)
        .ok_or(ExecutorError::Invalid)?;
    let reserved_pico_usd = priced_reservation_in(
        tx,
        binding,
        job.lane,
        model.limits.input_tokens,
        model.limits.output_tokens,
    )
    .await?;
    let admitted = budget::admit_in(tx, item.task_key, binding.task_config, reservation).await?;
    if research::active_binding_in(tx, job, binding.approval)
        .await?
        .is_none()
    {
        return Err(denied("research_dispatch_scope_closed"));
    }
    if !research::target_current_in(tx, job).await? {
        return Err(denied("ai_source_unavailable"));
    }
    let invocation = Uuid::new_v4();
    let system_digest = content_hash(&request.system);
    let request_hash = content_hash(
        &json!([
            digest,
            binding.task_config,
            binding.connection,
            binding.price,
            binding.skill,
            system_digest
        ])
        .to_string(),
    );
    budget::Invocation {
        reference: invocation,
        connection: binding.connection,
        model: model.current_model_ref,
        config: Some(binding.model_config),
        operation: "analyze",
        hash: request_hash,
        reservation: i64::try_from(reservation).map_err(|_| ExecutorError::Invalid)?,
        admitted,
        deadline_seconds: request.timeout_ms as f64 / 1000.0 + 10.0,
        egress: events[0],
        result: json!({
            "producer":"insights-research-dispatch.v1",
            "requestRef":job.job_ref,
            "methodVersion":job.method,
            "approvalRef":binding.approval,
            "sourceConfigPromptVersion":binding.prompt,
            "sourceConfigSkillVersion":binding.skill,
            "packetDigest":digest,
            "systemDigest":system_digest
        }),
        price: Some(binding.price),
    }
    .insert_scoped_in(tx, item, Some(job.domain))
    .await?;

    sqlx::query(
        "INSERT INTO insights_research_dispatch_reservation(invocation_ref,job_ref,egress_event_refs,reserved_pico_usd)
         VALUES($1,$2,$3,$4::text::numeric)",
    )
    .bind(invocation)
    .bind(job.job_ref)
    .bind(events)
    .bind(reserved_pico_usd)
    .execute(&mut **tx)
    .await?;
    let changed = sqlx::query(
        "UPDATE linggan_ai_batch_item_control c SET invocation_ref=$2,attempt_count=1,
          executed_config_ref=cfg.task_config_ref,executed_skill_version_ref=cfg.skill_version_ref,
          execution_contract=cfg.execution_contract
         FROM linggan_ai_task_config cfg WHERE c.item_ref=$1 AND cfg.task_config_ref=$3 AND c.attempt_count=0",
    )
    .bind(item.item_ref)
    .bind(invocation)
    .bind(binding.task_config)
    .execute(&mut **tx)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(ExecutorError::FenceLost);
    }
    Ok(Publication {
        job: job.job_ref,
        invocation,
    })
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let (request, publication) = match prepare(db, item, secrets).await {
        Ok(prepared) => prepared,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            return match reasons.first().map(String::as_str) {
                Some("research_dispatch_scope_closed") => {
                    item.skip_unattempted(db, "research_dispatch_scope_closed")
                        .await
                }
                Some("ai_source_unavailable") => {
                    item.skip_unattempted(db, "ai_source_unavailable").await
                }
                Some(reason) => item.defer(db, reason).await,
                None => item.defer(db, "admission_denied").await,
            };
        }
        Err(ExecutorError::Model(crate::model_settings::ModelError::Invalid)) => {
            return item
                .skip_unattempted(db, "ai_input_invalid_before_dispatch")
                .await;
        }
        Err(error) => return preparation::handle(db, item, error).await,
    };
    let response = dispatch::call(db, item, adapter, &request).await;
    if let Some(response) = &response {
        returned::capture(db, item, publication.invocation, &publication, response).await?;
        return returned::publication_result(
            settle(db, item, &publication, Some(response), false).await,
        );
    }
    receipt::finalize(db, item, publication.invocation, None, || {
        settle(db, item, &publication, None, false)
    })
    .await
}

fn outcome(
    response: Option<&PiResponse>,
    allowed: bool,
) -> (&'static str, Option<&'static str>, Option<Value>) {
    let Some(response) = response else {
        return ("dispatch_unknown", Some("ai_dispatch_unknown"), None);
    };
    if !response.ok
        && response
            .diagnostic
            .as_ref()
            .is_none_or(|d| d.request_sent.is_none() && d.terminal_received != Some(true))
    {
        return ("dispatch_unknown", Some("ai_dispatch_unknown"), None);
    }
    if !allowed {
        return ("withheld", Some("insights_research_withheld"), None);
    }
    if response.failure_code.as_deref() == Some("output_limit")
        || response
            .diagnostic
            .as_ref()
            .and_then(|d| d.finish_reason.as_deref())
            == Some("length")
    {
        return ("failed", Some("insights_research_truncated"), None);
    }
    if !response.ok {
        return ("failed", Some("ai_provider_failed"), None);
    }
    let output = response
        .text
        .as_deref()
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .filter(Value::is_object);
    if output.is_none() {
        return ("failed", Some("ai_output_invalid"), None);
    }
    ("returned", None, output)
}

pub(super) async fn settle(
    db: &Database,
    item: &ClaimedItem,
    publication: &Publication,
    response: Option<&PiResponse>,
    terminal_unknown: bool,
) -> Result<(), ExecutorError> {
    let (mut tx, cancelled) =
        returned::lock_publication(db, item, publication.invocation, response, terminal_unknown)
            .await?;
    if terminal_unknown {
        // A lost original lease preserves the provider receipt and its usage.
        // Reconciliation must not turn a late result into current research.
        returned::reconcile_in(
            &mut tx,
            publication.invocation,
            response.ok_or(ExecutorError::Invalid)?,
            false,
            cancelled,
            Some("insights_research_withheld"),
        )
        .await?;
        tx.commit().await?;
        return Ok(());
    }
    let allowed = if cancelled {
        false
    } else {
        match currently_publishable_in(&mut tx, item, publication).await {
            Ok(allowed) => allowed,
            Err(error) if error.is_database() => return Err(error),
            Err(_) => false,
        }
    };
    if response.is_some_and(|r| {
        !r.ok
            && r.diagnostic.as_ref().is_some_and(|d| {
                d.http_status == Some(402)
                    && d.request_sent == Some(true)
                    && d.response_started == Some(true)
            })
    }) {
        billing_pause::record(&mut tx, publication.invocation).await?;
    }
    let (state, failure, content) = outcome(response, allowed);
    let metadata = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    let mut metadata = metadata;
    metadata["executorReceipt"] = json!(item.lease_token);
    metadata["researchReceiptState"] = json!(state);
    receipt::observe_in(&mut tx, publication.invocation, response).await?;
    finish_invocation_in(
        &mut tx,
        publication.invocation,
        response,
        state == "returned",
        failure,
        &metadata,
    )
    .await?;
    sqlx::query(
        "INSERT INTO insights_research_dispatch_receipt(job_ref,invocation_ref,state,reason,output)
         VALUES($1,$2,$3,$4,$5)",
    )
    .bind(publication.job)
    .bind(publication.invocation)
    .bind(state)
    .bind(failure)
    .bind(content)
    .execute(&mut *tx)
    .await?;
    let output = json!({"jobRef":publication.job});
    receipt::write_item_in(
        &mut tx,
        item,
        receipt::ItemResult {
            success: state == "returned",
            cancelled,
            output: (state == "returned").then_some(&output),
            failure,
            counts_as_failure: allowed && state != "returned" && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn currently_publishable_in(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    publication: &Publication,
) -> Result<bool, ExecutorError> {
    let original_owner: Uuid = sqlx::query_scalar(
        "SELECT instance_ref FROM linggan_ai_execution_attempt WHERE invocation_ref=$1",
    )
    .bind(publication.invocation)
    .fetch_one(&mut **tx)
    .await?;
    if original_owner != item.owner.instance_ref() {
        return Ok(false);
    }
    let (job, _, approval) =
        research::frozen_in(tx, publication.job, item.batch_ref, item.item_ref).await?;
    let binding = research::active_binding_in(tx, &job, approval)
        .await?
        .ok_or_else(|| denied("research_dispatch_scope_closed"))?;
    qualified_model_in(tx, item, &binding, job.lane).await?;
    // Comment packets are qualified target by target by their owning lane.
    if matches!(job.lane, Lane::WorkL2) {
        return Ok(research::target_current_in(tx, &job).await?);
    }
    Ok(true)
}
