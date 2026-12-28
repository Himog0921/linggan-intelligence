//! Read the historical topic automation setting.
use super::store::FoundationError;
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use sqlx::Row;
use uuid::Uuid;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Setting {
    pub domain_ref: Uuid,
    pub enabled: bool,
    pub revision: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration_ready: Option<bool>,
}
pub async fn read(db: &Database, domain: Uuid) -> Result<Setting, FoundationError> {
    let row=sqlx::query("SELECT d.domain_ref,COALESCE(a.enabled,false) AS enabled,COALESCE(a.revision,0) AS revision FROM observation_domain d LEFT JOIN linggan_topic_research_automation a USING(domain_ref) WHERE d.domain_ref=$1")
        .bind(domain).fetch_optional(db.pool()).await?.ok_or(FoundationError::NotFound)?;
    Ok(Setting {
        configuration_ready: Some(false),
        domain_ref: domain,
        enabled: row.get("enabled"),
        revision: row.get("revision"),
    })
}
