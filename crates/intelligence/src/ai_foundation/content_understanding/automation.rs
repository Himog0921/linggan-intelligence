//! Read historical automatic Core progress.
use super::{FoundationError, METHOD};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<Value>,
}
/// Works are counted once by their best request: a later success hides an earlier failure.
async fn progress(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    let rows = sqlx::query(
        "WITH w AS (
           SELECT r.work_ref,
                  bool_or(s.result IS NOT NULL) AS done,
                  bool_or(s.result IS NULL AND c.state IN ('pending','running')) AS waiting,
                  max(c.failure_code) FILTER (WHERE s.result IS NULL AND c.state='failed') AS failure
           FROM linggan_content_understanding_request r
           JOIN linggan_ai_batch_item_control c USING(item_ref)
           LEFT JOIN linggan_content_understanding_saved_core s USING(request_ref)
           WHERE r.domain_ref=$1 AND r.method_version=$2
           GROUP BY r.work_ref)
         SELECT CASE WHEN done THEN 'done' WHEN waiting THEN 'waiting' WHEN failure IS NOT NULL THEN failure ELSE 'other' END AS bucket,
                count(*) AS works
         FROM w GROUP BY 1",
    )
    .bind(domain)
    .bind(METHOD)
    .fetch_all(db.pool())
    .await?;
    let (mut done, mut waiting, mut failures) = (0_i64, 0_i64, serde_json::Map::new());
    for row in rows {
        let works: i64 = row.get("works");
        match row.get::<String, _>("bucket").as_str() {
            "done" => done = works,
            "waiting" => waiting = works,
            "other" => {}
            code => {
                failures.insert(code.to_owned(), json!(works));
            }
        }
    }
    Ok(json!({"done": done, "waiting": waiting, "failedByCode": failures}))
}

pub async fn read(db: &Database, domain: Uuid) -> Result<Setting, FoundationError> {
    let row = sqlx::query("SELECT d.domain_ref,COALESCE(a.enabled,false) AS enabled,COALESCE(a.revision,0) AS revision FROM observation_domain d LEFT JOIN linggan_content_understanding_automation a USING(domain_ref) WHERE d.domain_ref=$1")
        .bind(domain)
        .fetch_optional(db.pool())
        .await?
        .ok_or(FoundationError::NotFound)?;
    Ok(Setting {
        domain_ref: domain,
        enabled: row.get("enabled"),
        revision: row.get("revision"),
        configuration_ready: Some(false),
        progress: Some(progress(db, domain).await?),
    })
}
