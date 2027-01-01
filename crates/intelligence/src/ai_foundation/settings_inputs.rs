//! Legacy AI writing preview sample selector (retired in 0321_retire_content_workbench_legacy).
use super::store::FoundationError;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};

pub async fn writing_samples(_db: &Database) -> Result<Value, FoundationError> {
    Ok(json!({"state":"not_connected","samples":[],"examined":null,"limit":50}))
}
