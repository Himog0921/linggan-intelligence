//! Creator work and account analyses use frozen dossier inputs and the shared execution ledger.
use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use super::creator_account_research as account;
use crate::{
    ai_foundation::{
        TaskKey, admission, batch_store::InputRef, creator_research as owner,
        store::FoundationError,
    },
    creator_discovery_input,
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiAdapter, PiResponse, safe_result},
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn schema() -> Value {
    let field = json!({"type":"object","additionalProperties":false,"required":["value","reason","evidenceFragmentIds"],"properties":{
        "value":{"type":"string"},"reason":{"type":"string"},"evidenceFragmentIds":{"type":"array","items":{"type":"string"}}}});
    json!({"type":"object","additionalProperties":false,"required":["relevance","traits","topicHints"],"properties":{
      "relevance":field,"traits":{"type":"object","additionalProperties":false,"required":["personal_experience","professional_output","explicit_promotion"],
      "properties":{"personal_experience":field,"professional_output":field,"explicit_promotion":field}},
      "topicHints":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["text","evidenceFragmentIds"],"properties":{"text":{"type":"string"},"evidenceFragmentIds":{"type":"array","items":{"type":"string"}}}}}}})
}

async fn prepare(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
) -> Result<(Uuid, super::research_call::Call), ExecutorError> {
    let request_ref = match (item.task_key, &item.input) {
        (TaskKey::CreatorResearch, InputRef::CreatorWorkResearch { request_ref })
        | (TaskKey::CreatorAccountResearch, InputRef::CreatorAccountResearch { request_ref }) => {
            *request_ref
        }
        _ => return Err(ExecutorError::Invalid),
    };
    let mut tx = item.owner.begin(db, true).await?;
    if item.lock_in(&mut tx).await? {
        return Err(FoundationError::AdmissionDenied(vec!["batch_cancelled".into()]).into());
    }
    admission::check_queue_configuration(&mut tx, item.task_key, item.task_config_ref, true)
        .await?;
    admission::check_queue_input_scope(&mut tx, item.task_key, item.task_config_ref, &item.input)
        .await?;
    let call = if item.task_key == TaskKey::CreatorAccountResearch {
        account::prepare_in(&mut tx, item, request_ref, secrets).await?
    } else {
        prepare_in(&mut tx, item, request_ref, secrets).await?
    };
    tx.commit().await?;
    Ok((request_ref, call))
}

async fn prepare_in(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    request_ref: Uuid,
    secrets: &dyn ModelSecretStore,
) -> Result<super::research_call::Call, ExecutorError> {
    let linked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_creator_research_request WHERE request_ref=$1 AND task_config_ref=$2 AND batch_ref=$3 AND method_version=$4)")
        .bind(request_ref).bind(item.task_config_ref).bind(item.batch_ref).bind(owner::CONTRACT).fetch_one(&mut **tx).await?;
    if !linked {
        return Err(ExecutorError::Invalid);
    }
    let data = owner::frozen_in(tx, request_ref).await?;
    let (input, _) = creator_discovery_input::prepare(&data.domain, &data.works[0], &data.as_of);
    super::research_call::prepare_in(
        tx,
        item,
        secrets,
        super::research_call::Input {
            contract: owner::CONTRACT,
            reference: request_ref,
            fingerprint: &data.works[0].fingerprint,
            payload: json!({"input":input}),
            response_schema: crate::ai_foundation::transport::ResponseSchema {
                name: "creator_work_research".into(),
                schema: schema(),
            },
            material_class: "note_material",
        },
    )
    .await
}

pub(super) async fn execute(
    db: &Database,
    item: &ClaimedItem,
    secrets: &dyn ModelSecretStore,
    adapter: &PiAdapter,
) -> Result<(), ExecutorError> {
    let (request_ref, prepared) = match prepare(db, item, secrets).await {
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
    let response = super::super::dispatch::call(db, item, adapter, &prepared.request).await;
    receipt::finalize(db, item, prepared.invocation, response.as_ref(), || async {
        if item.task_key == TaskKey::CreatorAccountResearch {
            account::settle(db, item, request_ref, &prepared, response.as_ref()).await
        } else {
            settle(db, item, request_ref, &prepared, response.as_ref()).await
        }
    })
    .await
}

async fn settle(
    db: &Database,
    item: &ClaimedItem,
    request_ref: Uuid,
    prepared: &super::research_call::Call,
    response: Option<&PiResponse>,
) -> Result<(), ExecutorError> {
    let (mut tx, cancelled) = receipt::lock_in(db, item, prepared.invocation, response).await?;
    let sources = owner::frozen_in(&mut tx, request_ref).await;
    let parsed = response
        .filter(|r| r.ok)
        .and_then(|r| r.text.as_deref())
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .filter(|v| {
            v.is_object()
                && v["relevance"].is_object()
                && v["traits"].is_object()
                && v["topicHints"].is_array()
        })
        .and_then(|v| {
            sources
                .as_ref()
                .ok()
                .map(|d| creator_discovery_input::validate_response(&v, &d.works[0].fragments))
        });
    let allowed = !cancelled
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
    let success = allowed && parsed.is_some();
    let failure =
        super::research_call::failure(response, allowed, success, "creator_publication_withheld");
    let mut result = response
        .map(safe_result)
        .unwrap_or_else(|| json!({"ok":false}));
    result["executorReceipt"] = json!(item.lease_token);
    result["requestRef"] = json!(request_ref);
    result["promptVersion"] = json!(prepared.prompt_version_ref);
    sqlx::query("INSERT INTO linggan_creator_research_result(request_ref,invocation_ref,result,failure_code) VALUES($1,$2,$3,$4)")
        .bind(request_ref).bind(prepared.invocation).bind(if success {parsed.as_ref()} else {None}).bind(failure).execute(&mut *tx).await?;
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
    let safe_output = json!({"requestRef":request_ref,"methodVersion":owner::CONTRACT});
    receipt::write_item_in(
        &mut tx,
        item,
        ItemResult {
            success,
            cancelled,
            output: success.then_some(&safe_output),
            failure,
            counts_as_failure: !success && allowed && !receipt::not_dispatched(response),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
