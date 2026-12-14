//! Run one frozen topic assignment and settle its durable reply.
use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use crate::{
    ai_foundation::{
        admission, batch_store::InputRef, store::FoundationError, topic_research as owner,
        topic_research_packet as packet,
    },
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiRequest, PiResponse, safe_result},
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Publication {
    invocation: Uuid,
    request_ref: Uuid,
    prompt_version_ref: Uuid,
    window: Uuid,
    context: Value,
}
pub(super) async fn retire_queued_author_v6(
    db: &Database,
    item: &ClaimedItem,
) -> Result<bool, ExecutorError> {
    let InputRef::TopicResearch { window_ref, .. } = item.input else {
        return Ok(false);
    };
    let old_author: bool = sqlx::query_scalar(
        "SELECT EXISTS(
            SELECT FROM linggan_topic_research_stage stage
            JOIN linggan_topic_research_window w USING(window_ref)
            WHERE stage.item_ref=$1 AND w.window_ref=$2
              AND w.input_refs->>'inputContract'=$3
              AND w.input_refs->>'methodVersion'=$4
              AND NOT (w.input_refs ? 'definitionReassessment')
        )",
    )
    .bind(item.item_ref)
    .bind(window_ref)
    .bind(crate::topic_map_research::CORE_INPUT_CONTRACT)
    .bind(crate::topic_map_research_analysis::METHOD_VERSION)
    .fetch_one(db.pool())
    .await?;
    if old_author {
        item.skip_unattempted(db, "task_retired").await?;
    }
    Ok(old_author)
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<(PiRequest, Publication), ExecutorError> {
    let InputRef::TopicResearch {
        window_ref: request_ref,
        stage_number,
        collection_run_ref,
    } = item.input
    else {
        return Err(ExecutorError::Invalid);
    };
    let data =
        super::super::dispatch::renewing(db, item, owner::frozen(db, request_ref)).await?;
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_for_topic_preparation_in(&mut tx).await? {
        return Err(FoundationError::AdmissionDenied(vec!["batch_cancelled".into()]).into());
    }
    admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
        .await?;
    admission::check_queue_input_scope(&mut tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    let linked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_topic_research_stage s JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref) WHERE s.item_ref=$1 AND s.window_ref=$2 AND s.stage_number=$3 AND b.task_key=$4 AND b.task_config_ref=$5)")
        .bind(item.item_ref).bind(request_ref).bind(stage_number as i32).bind(item.task_key.as_str()).bind(item.task_config_ref).fetch_one(&mut *tx).await?;
    if !linked || stage_number != 0 || data.coverage["executionMode"] != "single_pass" {
        return Err(ExecutorError::Invalid);
    }
    // A queued batch freezes its configuration. A later settings cutover
    // does not change that reference; retire the item before reserving a call.
    let compatible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM linggan_ai_task_config c JOIN linggan_topic_research_v2_config p
         ON p.task_config_ref=c.task_config_ref WHERE c.task_config_ref=$1 AND c.task_key='topic_research')",
    )
    .bind(item.task_config_ref)
    .fetch_one(&mut *tx)
    .await?;
    if !compatible {
        return Err(FoundationError::AdmissionDenied(vec!["task_retired".into()]).into());
    }
    if collection_run_ref.is_some() {
        let domain = serde_json::from_value(data.domain["domainRef"].clone())
            .map_err(|_| ExecutorError::Invalid)?;
        let core = serde_json::from_value(data.coverage["coreRef"].clone())
            .map_err(|_| ExecutorError::Invalid)?;
        let now = linggan_evidence::research_dossier::cutoff_in(&mut tx, None)
            .await
            .map_err(FoundationError::from)?;
        crate::ai_foundation::content_understanding::check_selected_video_core_in(
            &mut tx,
            domain,
            data.work.work_ref,
            core,
            &now,
        )
        .await?;
    }
    let packet = packet::prepare(&mut tx, request_ref, &data).await?;
    let super::research_call::Call {
        invocation,
        request,
        prompt_version_ref,
    } = super::research_call::prepare_in(
        &mut tx,
        item,
        secrets,
        super::research_call::Input {
            contract: owner::CONTRACT,
            reference: request_ref,
            fingerprint: &data.hash,
            payload: json!({"packet":packet.payload}),
            response_schema: crate::ai_foundation::transport::ResponseSchema {
                name: "topic_research_stage".into(),
                schema: packet.schema,
            },
            material_class: if crate::ai_foundation::topic_comment_source::is_comment(&data) {
                "comment_material"
            } else {
                "note_material"
            },
        },
    )
    .await?;
    sqlx::query("INSERT INTO linggan_topic_research_dispatch(item_ref,invocation_ref,context) VALUES($1,$2,$3)").bind(item.item_ref).bind(invocation).bind(&packet.context).execute(&mut *tx).await?;
    item.refresh_dispatch_lease_in(&mut tx).await?;
    tx.commit().await?;
    Ok((
        request,
        Publication {
            invocation,
            request_ref,
            prompt_version_ref,
            window: request_ref,
            context: packet.context,
        },
    ))
}
pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let (request, prepared) = match super::super::preparation::topic(prepare(db, item, secrets)).await {
        Ok(value) => value,
        Err(ExecutorError::Configuration(FoundationError::AdmissionDenied(reasons))) => {
            let reason = reasons
                .first()
                .map(String::as_str)
                .unwrap_or("admission_denied");
            if [
                "ai_source_unavailable",
                "topic_dependency_failed",
                "topic_assignment_not_required",
                "task_retired",
            ]
            .contains(&reason)
            {
                item.skip_unattempted(
                    db,
                    match reason {
                        "task_retired" => "task_retired",
                        "ai_source_unavailable" => "ai_source_unavailable",
                        "topic_assignment_not_required" => "topic_assignment_not_required",
                        _ => "topic_dependency_failed",
                    },
                )
                .await?;
            } else {
                item.defer(db, reason).await?;
            }
            return Ok(());
        }
        Err(error) => return super::super::preparation::handle(db, item, error).await,
    };
    let response = super::super::dispatch::call(db, item, adapter, &request).await;
    if let Some(reply) = &response {
        super::returned::capture(db, item, prepared.invocation, &prepared, reply).await?;
        return super::returned::publication_result(
            settle(db, item, &prepared, Some(reply), false).await,
        );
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
    let (mut tx, cancelled) = super::returned::lock_publication(
        db,
        item,
        prepared.invocation,
        response,
        terminal_unknown,
    )
    .await?;
    let sources = owner::frozen_in(&mut tx, prepared.window).await;
    if let Err(crate::ai_foundation::store::FoundationError::Database(_)) = &sources {
        return Err(sources.err().unwrap().into());
    }
    let validation = response
        .filter(|r| r.ok)
        .and_then(|r| r.text.as_deref())
        .and_then(|text| {
            sources
                .as_ref()
                .ok()
                .map(|source| packet::validate(text, source, &prepared.context))
        });
    let validation_reason = validation
        .as_ref()
        .and_then(|value| value.as_ref().err())
        .copied();
    let mut parsed = validation.and_then(Result::ok);
    // Active assignments compare their complete catalog while holding the write lock in accept_in.
    let candidate_sources_ok = match sources.as_ref() {
        Ok(_) if prepared.context["contract"] == packet::ASSIGNMENT_CONTRACT => true,
        Ok(input) => {
            match packet::candidate_sources_current(&mut tx, input, &prepared.context).await {
                Ok(()) => true,
                Err(crate::ai_foundation::store::FoundationError::Database(e)) => {
                    return Err(e.into());
                }
                Err(_) => false,
            }
        }
        Err(_) => false,
    };
    let allowed = !cancelled
        && candidate_sources_ok
        && sources.is_ok()
        && admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
            .await
            .is_ok()
        && admission::check_queue_input_scope(
            &mut tx,
            item.task_key,
            item.task_config_ref,
            &item.input,
        )
        .await
        .is_ok();
    let mut catalog_changed = false;
    if allowed && parsed.is_some() {
        sqlx::query("SAVEPOINT topic_acceptance")
            .execute(&mut *tx)
            .await?;
        if let Err(error) = packet::publish_in(
            &mut tx,
            prepared.window,
            prepared.invocation,
            sources.as_ref().map_err(|_| ExecutorError::Invalid)?,
            &prepared.context,
            parsed.as_ref().unwrap(),
        )
        .await
        {
            sqlx::query("ROLLBACK TO SAVEPOINT topic_acceptance")
                .execute(&mut *tx)
                .await?;
            match error {
                crate::model_settings::ModelError::Database(e) => return Err(e.into()),
                crate::model_settings::ModelError::Conflict => {
                    catalog_changed = true;
                    parsed = None;
                }
                _ => parsed = None,
            }
        }
    }
    let success = allowed && parsed.is_some();
    let failure = if catalog_changed {
        Some("topic_catalog_changed")
    } else {
        super::research_call::failure(response, allowed, success, "topic_publication_withheld")
    };
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["validationReason"] = json!(validation_reason);
    result["executorReceipt"] = json!(item.lease_token);
    result["requestRef"] = json!(prepared.request_ref);
    result["promptVersion"] = json!(prepared.prompt_version_ref);
    sqlx::query("INSERT INTO linggan_topic_research_stage_result(item_ref,invocation_ref,output,failure_code) VALUES($1,$2,$3,$4)")
        .bind(item.item_ref).bind(prepared.invocation).bind(if success {parsed.as_ref()}else{None}).bind(failure).execute(&mut *tx).await?;
    if terminal_unknown {
        super::returned::reconcile_in(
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
    receipt::observe_in(&mut tx, prepared.invocation, response).await?;
    finish_invocation_in(
        &mut tx,
        prepared.invocation,
        response,
        success,
        failure,
        &result,
    )
    .await?;
    let safe_output = json!({"requestRef":prepared.request_ref,"methodVersion":owner::CONTRACT});
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&safe_output),
            failure,
            counts_as_failure: !success
                && allowed
                && !catalog_changed
                && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
