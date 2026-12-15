//! Creator account analysis uses frozen dossier inputs and the shared execution ledger.
use super::super::{
    ExecutorError,
    queue::ClaimedItem,
    receipt::{self, ItemResult},
};
use crate::{
    ai_foundation::{admission, creator_account_input, creator_account_research as owner},
    model_invocation::finish_invocation_in,
    model_secrets::ModelSecretStore,
    pi_adapter::{PiResponse, safe_result},
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(super) async fn prepare_in(
    tx: &mut Transaction<'_, Postgres>,
    item: &ClaimedItem,
    request_ref: Uuid,
    secrets: &dyn ModelSecretStore,
) -> Result<super::research_call::Call, ExecutorError> {
    let linked: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM linggan_creator_account_research_request WHERE request_ref=$1 AND task_config_ref=$2 AND batch_ref=$3 AND method_version=$4)")
        .bind(request_ref).bind(item.task_config_ref).bind(item.batch_ref).bind(owner::CONTRACT).fetch_one(&mut **tx).await?;
    if !linked {
        return Err(ExecutorError::Invalid);
    }
    let data = owner::frozen_in(tx, request_ref).await?;
    let input = creator_account_input::prepare(&data);
    super::research_call::prepare_in(
        tx,
        item,
        secrets,
        super::research_call::Input {
            contract: owner::CONTRACT,
            reference: request_ref,
            fingerprint: &linggan_evidence::creator_discovery::account_research_fingerprint(
                &data.works.iter().collect::<Vec<_>>(),
            ),
            payload: json!({"input":input.packet}),
            response_schema: crate::ai_foundation::transport::ResponseSchema {
                name: "creator_account_research".into(),
                schema: creator_account_input::schema(),
            },
            material_class: "note_material",
        },
    )
    .await
}

pub(super) async fn settle(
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
        .and_then(|v| {
            sources.as_ref().ok().and_then(|d| {
                creator_account_input::validate(&v, &creator_account_input::prepare(d))
            })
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
    sqlx::query("INSERT INTO linggan_creator_account_research_result(request_ref,invocation_ref,result,failure_code) VALUES($1,$2,$3,$4)")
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
