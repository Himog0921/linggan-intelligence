use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use super::{research_call, returned};
use crate::{
    ai_foundation::{
        admission, batch_store::InputRef, billing_pause, store::FoundationError,
        topic_work_research_points as owner, transport::ResponseSchema,
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiRequest, PiResponse, safe_result},
};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::json;
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
pub(super) struct Publication {
    invocation: Uuid,
    request_ref: Uuid,
    prompt_version_ref: Uuid,
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<(PiRequest, Publication), ExecutorError> {
    let InputRef::TopicWorkResearchPoints { request_ref, collection_run_ref } = item.input else {
        return Err(ExecutorError::Invalid);
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Err(FoundationError::AdmissionDenied(vec!["batch_cancelled".into()]).into());
    }
    admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
        .await?;
    admission::check_queue_input_scope(&mut tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    let (hash, packet) =
        owner::frozen_in(&mut tx, request_ref, item.item_ref, item.batch_ref, collection_run_ref.is_some()).await?;
    let call = research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        research_call::Input {
            contract: owner::METHOD,
            reference: request_ref,
            fingerprint: &hash,
            payload: packet.payload,
            response_schema: ResponseSchema {
                name: "topic_work_research_points".into(),
                schema: packet.schema,
            },
            material_class: "note_material",
        },
    )
    .await?;
    tx.commit().await?;
    Ok((
        call.request,
        Publication {
            invocation: call.invocation,
            request_ref,
            prompt_version_ref: call.prompt_version_ref,
        },
    ))
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let (request, prepared) = match prepare(db, item, secrets).await {
        Ok(value) => value,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            let reason = reasons
                .first()
                .map(String::as_str)
                .unwrap_or("admission_denied");
            if reason == "ai_source_unavailable" {
                item.skip_unattempted(db, "ai_source_unavailable").await?;
            } else {
                item.defer(db, reason).await?;
            }
            return Ok(());
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &request).await;
    if let Some(reply) = &response {
        returned::capture(db, item, prepared.invocation, &prepared, reply).await?;
        return returned::publication_result(settle(db, item, &prepared, Some(reply), false).await);
    }
    receipt::finalize(db, item, prepared.invocation, response.as_ref(), || {
        settle(db, item, &prepared, response.as_ref(), false)
    })
    .await
}

pub(super) async fn settle(
    db: &Database,
    item: &ClaimedItem,
    prepared: &Publication,
    response: Option<&PiResponse>,
    terminal_unknown: bool,
) -> Result<(), ExecutorError> {
    let (mut tx, cancelled) =
        returned::lock_publication(db, item, prepared.invocation, response, terminal_unknown)
            .await?;
    let packet = if cancelled {
        None
    } else {
        let allowed_packet = async {
            admission::check_queue_configuration(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                true,
            )
            .await?;
            admission::check_queue_input_scope(
                &mut tx,
                item.task_key,
                item.task_config_ref,
                &item.input,
            )
            .await?;
            owner::frozen_in(&mut tx, prepared.request_ref, item.item_ref, item.batch_ref, false).await
        };
        match allowed_packet.await {
            Ok((_, packet)) => Some(packet),
            Err(FoundationError::Database(error)) => return Err(error.into()),
            Err(_) => None,
        }
    };
    let validation = packet.as_ref().and_then(|packet| {
        response
            .filter(|r| r.ok)
            .and_then(|r| r.text.as_deref())
            .map(|text| packet.decode(text))
    });
    let validation_code = validation.as_ref().and_then(|v| v.as_ref().err()).copied();
    let points = validation.and_then(Result::ok);
    let success = points.is_some();
    let failure = if packet.is_some() && response.is_some_and(|r| r.ok) && !success {
        Some("topic_work_research_points_invalid")
    } else {
        research_call::failure(
            response,
            packet.is_some(),
            success,
            "topic_work_research_points_withheld",
        )
    };
    // An ambiguous transport receipt stays in the invocation ledger. A late saved
    // reply may still produce the only immutable business result for this request.
    if response.is_some() {
        sqlx::query(
            "INSERT INTO linggan_topic_work_research_points_result
             (request_ref,invocation_ref,research_points,failure_code) VALUES($1,$2,$3,$4)",
        )
        .bind(prepared.request_ref)
        .bind(prepared.invocation)
        .bind(points)
        .bind(failure)
        .execute(&mut *tx)
        .await?;
    }
    if response.is_some_and(|r| {
        !r.ok
            && r.diagnostic.as_ref().is_some_and(|d| {
                d.http_status == Some(402)
                    && d.request_sent == Some(true)
                    && d.response_started == Some(true)
            })
    }) {
        billing_pause::record(&mut tx, prepared.invocation).await?;
    }
    if terminal_unknown {
        returned::reconcile_in(
            &mut tx,
            prepared.invocation,
            response.ok_or(ExecutorError::Invalid)?,
            success,
            cancelled,
            failure,
        )
        .await?;
        tx.commit().await?;
        return Ok(());
    }
    let mut metadata = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    metadata["validationCode"] = json!(validation_code);
    metadata["executorReceipt"] = json!(item.lease_token);
    metadata["requestRef"] = json!(prepared.request_ref);
    metadata["promptVersion"] = json!(prepared.prompt_version_ref);
    receipt::observe_in(&mut tx, prepared.invocation, response).await?;
    finish_invocation_in(
        &mut tx,
        prepared.invocation,
        response,
        success,
        failure,
        &metadata,
    )
    .await?;
    let output = json!({"requestRef":prepared.request_ref,"methodVersion":owner::METHOD});
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&output),
            failure,
            counts_as_failure: !success && packet.is_some() && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
