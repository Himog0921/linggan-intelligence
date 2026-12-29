use linggan_intelligence::insights::research::schedule::{
    HistoricalWorkReuseApproval, intake_historical_work_reuse, preview_historical_work_supply,
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{ADHD, Result};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: String,
    domain_ref: Uuid,
    components: Vec<HistoricalWorkReuseApproval>,
}

pub(super) async fn preview(db: &Database, path: &str) -> Result<Value> {
    let works: Vec<Uuid> = serde_json::from_slice(&std::fs::read(path)?)?;
    Ok(json!({"works":preview_historical_work_supply(db, ADHD, &works).await?}))
}

pub(super) async fn apply(db: &Database, path: &str, actor: Uuid) -> Result<Value> {
    let manifest: Manifest = serde_json::from_slice(&std::fs::read(path)?)?;
    if manifest.schema != "history-work-reuse.v1" || manifest.domain_ref != ADHD {
        return Err("原作复用清单版本或经营域不符".into());
    }
    let receipt =
        intake_historical_work_reuse(db, manifest.domain_ref, actor, &manifest.components).await?;
    let complete = receipt["items"].as_array().is_some_and(|items| {
        items.len() == manifest.components.len()
            && items
                .iter()
                .all(|item| item["state"] == "applied" && item["current_revision_ref"].is_string())
    });
    if !complete {
        eprintln!("{}", serde_json::to_string_pretty(&receipt)?);
        return Err("本批尚未全部读回，停止续批并按回执核对同一清单".into());
    }
    Ok(receipt)
}
