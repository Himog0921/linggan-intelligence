use crate::ai_foundation::{content_understanding::shared_supply, store::FoundationError};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

use super::super::scope;

/// Read the current shared Core candidate for each approved historical work.
/// Component and evidence acceptance are still decided by the normal consumer.
pub async fn preview_historical_core(
    db: &Database,
    domain: Uuid,
    works: &[Uuid],
) -> sqlx::Result<Vec<Value>> {
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut rows = Vec::with_capacity(works.len());
    for &work in works {
        let authorized = scope::source_scope(&mut tx, domain, work)
            .await?
            .is_some_and(|scope| {
                scope.read_enabled
                    && scope.role == "primary"
                    && scope.purpose.as_deref() == Some("operating")
            });
        let row = if !authorized {
            json!({"disposition":"permission_lost","reason":"source_unavailable"})
        } else if let Some(packet) = shared_supply::packet(&mut tx, domain, work)
            .await
            .map_err(storage_error)?
        {
            let readiness = &packet.coverage["materialReadiness"];
            let mut result = match shared_supply::core(&mut tx, domain, &packet)
                .await
                .map_err(storage_error)?
            {
                shared_supply::CoreLookup::Published(core) => json!({
                    "disposition":"existing", "request_ref":core.attempt.request,
                    "result_ref":core.result(), "invocation_ref":core.attempt.invocation,
                    "reason":"core_snapshot_match",
                }),
                shared_supply::CoreLookup::Attempted(attempt)
                    if attempt.in_flight()
                        || attempt.reason.as_deref() == Some("ai_dispatch_unknown") =>
                {
                    json!({"disposition":"in_flight","request_ref":attempt.request,
                           "reason":attempt.reason,"state":attempt.state})
                }
                shared_supply::CoreLookup::Attempted(attempt) => {
                    json!({"disposition":gap(readiness),"request_ref":attempt.request,
                           "reason":attempt.reason,"state":attempt.state})
                }
                shared_supply::CoreLookup::Missing { snapshot_changed } => {
                    json!({"disposition":gap(readiness),"snapshot_changed":snapshot_changed})
                }
            };
            result["readiness"] = readiness.clone();
            result["material_snapshot_identity"] =
                json!(packet.snapshot.material_snapshot_identity);
            result
        } else {
            json!({"disposition":"missing_material","reason":"current_packet_unavailable"})
        };
        rows.push(json!({"work_ref":work,"core":row}));
    }
    tx.commit().await?;
    Ok(rows)
}

fn gap(readiness: &Value) -> &'static str {
    if readiness["state"] == "ready" {
        "research_needed"
    } else {
        "missing_material"
    }
}

fn storage_error(error: FoundationError) -> sqlx::Error {
    match error {
        FoundationError::Database(error) => error,
        error => sqlx::Error::Protocol(error.to_string()),
    }
}
