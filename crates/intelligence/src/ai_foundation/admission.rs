//! One prequeue/dispatch admission owner; the content-comparison scope adds no egress grants.
use super::{TaskKey, batch_store, store, transport_store};
use batch_store::InputRef;
use sqlx::{Postgres, Transaction};
use store::FoundationError;
use uuid::Uuid;
mod base;
pub(crate) use base::check_queue_configuration;
pub(crate) async fn check_queue_input_scope(
    tx: &mut Transaction<'_, Postgres>,
    task: TaskKey,
    config: Uuid,
    input: &InputRef,
) -> Result<(), FoundationError> {
    if let InputRef::InsightsResearch { lane, .. } = input {
        if task != lane.task() {
            return Err(FoundationError::Invalid);
        }
        for material_class in lane.material_classes() {
            require_egress(tx, task, config, material_class, "egress_not_approved").await?;
        }
        return Ok(());
    }
    if task == TaskKey::OpsTitleLabel {
        if !matches!(input, InputRef::OpsTitleLabel {..}) {
            return Err(FoundationError::Invalid);
        }
        return Err(FoundationError::AdmissionDenied(vec!["own_publication_review_only".into()]));
    }
    if !matches!(task, TaskKey::WorkComparison | TaskKey::CreatorResearch | TaskKey::CreatorAccountResearch) {
        return base::check_queue_input_scope(tx, task, config, input).await;
    }
    if !matches!(
        (task, input),
        (TaskKey::WorkComparison, InputRef::WorkComparison { .. })
            | (TaskKey::CreatorResearch, InputRef::CreatorWorkResearch { .. })
            | (TaskKey::CreatorAccountResearch, InputRef::CreatorAccountResearch { .. })
    ) {
        return Err(FoundationError::Invalid);
    }
    let allowed:bool=sqlx::query_scalar(
        "SELECT COALESCE((SELECT permission.allowed FROM linggan_ai_task_config task \
         JOIN linggan_model_config model ON model.config_ref=task.model_config_ref \
         JOIN linggan_model_capability capability ON capability.capability_ref=model.capability_ref \
         JOIN linggan_ai_current_egress permission ON permission.endpoint_ref=capability.endpoint_ref \
           AND permission.task_key=task.task_key AND permission.material_class='note_material' \
         WHERE task.task_config_ref=$1 AND task.task_key=$2),false)",
    ).bind(config).bind(task.as_str()).fetch_one(&mut **tx).await?;
    if !allowed {
        return Err(FoundationError::AdmissionDenied(vec![
            "egress_not_approved".into(),
        ]));
    }
    if task == TaskKey::CreatorAccountResearch {
        let approved:bool=sqlx::query_scalar("SELECT COALESCE((SELECT permission.allowed FROM linggan_ai_task_config task JOIN linggan_model_config model ON model.config_ref=task.model_config_ref JOIN linggan_model_capability capability ON capability.capability_ref=model.capability_ref JOIN linggan_ai_current_egress permission ON permission.endpoint_ref=capability.endpoint_ref AND permission.task_key=task.task_key AND permission.material_class='public_author_bio' WHERE task.task_config_ref=$1),false)")
            .bind(config).fetch_one(&mut **tx).await?;
        if !approved {
            return Err(FoundationError::AdmissionDenied(vec![
                "author_bio_egress_not_approved".into(),
            ]));
        }
    }
    Ok(())
}

async fn require_egress(
    tx: &mut Transaction<'_, Postgres>,
    task: TaskKey,
    config: Uuid,
    material_class: &str,
    reason: &str,
) -> Result<(), FoundationError> {
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_ai_task_config task
         JOIN linggan_model_config model ON model.config_ref=task.model_config_ref
         JOIN linggan_model_capability capability ON capability.capability_ref=model.capability_ref
         JOIN linggan_ai_current_egress permission ON permission.endpoint_ref=capability.endpoint_ref
           AND permission.task_key=task.task_key AND permission.material_class=$3 AND permission.allowed
         WHERE task.task_config_ref=$1 AND task.task_key=$2)",
    ).bind(config).bind(task.as_str()).bind(material_class).fetch_one(&mut **tx).await?;
    if !allowed {
        return Err(FoundationError::AdmissionDenied(vec![reason.into()]));
    }
    Ok(())
}
