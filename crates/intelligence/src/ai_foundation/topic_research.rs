//! Read historical topic assignment and research-point progress.
use super::store::FoundationError;
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

pub const CONTRACT: &str = "topic-research-stage.v1";

pub async fn read(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    let (summary, points, runs): (Value, Value, Value) =
        sqlx::query_as(include_str!("topic_research/progress.sql"))
            .bind(domain)
            .fetch_one(db.pool())
            .await?;
    Ok(json!({
        "summary": summary,
        "progress": {"assignments": summary, "workResearchPoints": points},
        "domainRef": domain,
        "methodVersion": CONTRACT,
        "runs": runs,
    }))
}

#[cfg(test)]
mod progress_tests;
