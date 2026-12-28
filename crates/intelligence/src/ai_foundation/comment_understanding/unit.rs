use crate::ai_foundation::store::FoundationError;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// The frozen L1 Core card the unit was planned against.
pub async fn l1_card_in(
    tx: &mut Transaction<'_, Postgres>,
    l1_request_ref: Uuid,
) -> Result<Option<Value>, FoundationError> {
    Ok(sqlx::query_scalar("SELECT result->'card' FROM linggan_content_understanding_saved_core WHERE request_ref=$1 AND result IS NOT NULL")
        .bind(l1_request_ref)
        .fetch_optional(&mut **tx)
        .await?)
}
