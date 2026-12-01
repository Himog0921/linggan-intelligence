//! The topic executor consumes one packet and one source-bound decision contract.
mod single_pass;
pub(crate) use single_pass::{prepare, publish_in, validate};

use super::{store::FoundationError, topic_comment_source as comments};
use crate::{
    topic_map_research::ResearchInput,
    topic_map_research_analysis::{self as analysis, ResearchOutput},
};
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

pub(crate) struct Packet {
    pub payload: Value,
    pub schema: Value,
    pub context: Value,
}
fn invalid() -> FoundationError {
    FoundationError::AdmissionDenied(vec!["topic_dependency_failed".into()])
}
pub(crate) async fn draft_in(
    tx: &mut Transaction<'_, Postgres>,
    window: Uuid,
) -> Result<ResearchOutput, FoundationError> {
    // Every supported author publication saves its projection in output_json.
    let projection: Value = sqlx::query_scalar(
        "SELECT r.output_json FROM linggan_topic_research_window w
         JOIN linggan_topic_research_result r ON r.window_ref =
           COALESCE((w.input_refs->>'reusedExtractionWindow')::uuid, w.window_ref)
         WHERE w.window_ref=$1",
    )
    .bind(window)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or_else(invalid)?;
    serde_json::from_value(projection).map_err(|_| invalid())
}
/// Frozen IDs remain unchanged; withdrawn or superseded candidate text cannot be sent or admitted.
pub(crate) async fn candidate_sources_current(
    tx: &mut Transaction<'_, Postgres>,
    input: &ResearchInput,
    context: &Value,
) -> Result<(), FoundationError> {
    let domain: Uuid = serde_json::from_value(input.domain["domainRef"].clone())
        .map_err(|_| FoundationError::Invalid)?;
    let (qualified, _) = crate::topic_map_core::qualified_catalog_in(tx, domain)
        .await
        .map_err(|e| match e {
            crate::model_settings::ModelError::Database(e) => FoundationError::Database(e),
            _ => invalid(),
        })?;
    if context["candidates"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|candidate| {
            !qualified
                .as_array()
                .unwrap()
                .iter()
                .any(|current| current["definitionRef"] == candidate["definitionRef"])
        })
    {
        return Err(FoundationError::AdmissionDenied(vec![
            "ai_source_unavailable".into(),
        ]));
    }
    Ok(())
}
