use super::{read::available_revision, read_projection::Projection};
use crate::research_text::content_hash;
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};
use uuid::Uuid;

/// Member progress is independent of the current evidence-backed projection.
pub(super) async fn read(
    conn: &mut PgConnection,
    profile: Uuid,
    domain: Uuid,
    member: Uuid,
    expression_only: bool,
    projection: &Projection,
) -> sqlx::Result<Option<Value>> {
    let Some(request) = sqlx::query(
        "SELECT r.request_ref,r.status,r.reason,to_json(r.created_at) AS created_at,
          to_json(r.ended_at) AS ended_at,s.domain_ref IS NOT NULL AS managed,
          r.historical OR coalesce(r.created_at<s.enabled_at,false) AS historical
         FROM insights_research_request r LEFT JOIN insights_research_active_scope s ON s.domain_ref=$3
         WHERE r.profile_ref=$1 AND r.member_ref=$2
         ORDER BY (r.status='pending') DESC,coalesce(r.ended_at,r.created_at) DESC,r.request_ref DESC LIMIT 1",
    )
    .bind(profile)
    .bind(member)
    .bind(domain)
    .fetch_optional(&mut *conn)
    .await?
    else {
        return Ok(None);
    };
    let request_ref: Uuid = request.try_get("request_ref")?;
    let status: &str = request.try_get("status")?;
    let reason: Option<&str> = request.try_get("reason")?;
    let historical: bool = request.try_get("historical")?;
    let managed: bool = request.try_get("managed")?;
    let request_reason = match status {
        "pending" if historical => Some("historical_preview"),
        "pending" if !managed => Some("dispatch_closed"),
        "blocked" if matches!(reason, Some("scope_changed" | "member_permission_lost")) => {
            Some("source_unavailable")
        }
        _ => public_reason(reason),
    };
    let my_request = json!({
        "request_ref":request_ref,"status":status,"reason_code":request_reason,
        "created_at":request.try_get::<Value,_>("created_at")?,
        "ended_at":request.try_get::<Option<Value>,_>("ended_at")?,
    });
    let mut components = Vec::new();
    let mut remaining = Vec::new();
    if status == "pending" && !historical && managed {
        let slots: &[&str] = if expression_only {
            &["expression"]
        } else {
            &["conclusion", "construction", "readers", "expression"]
        };
        for row in sqlx::query(include_str!("read_progress.sql"))
            .bind(request_ref)
            .bind(profile)
            .bind(domain)
            .bind(slots)
            .fetch_all(&mut *conn)
            .await?
        {
            let slot: &str = row.try_get("component_key")?;
            let Some(block) = projection.blocks.iter().find(|block| block["slot"] == slot) else {
                continue;
            };
            if block["state"] == "unavailable" {
                continue;
            }
            let required: bool = row.try_get("required")?;
            let state: &str = row.try_get("state")?;
            let supply: Option<&str> = row.try_get("supplier_state")?;
            let failure: Option<&str> = row.try_get("supplier_failure")?;
            let reason: Option<&str> = row.try_get("reason")?;
            let dependency_unverified = block["reason_code"] == "dependency_unverified";
            let (execution, reason) = if dependency_unverified {
                ("unknown", Some("dependency_unverified"))
            } else {
                execution(state, reason, supply, failure)
            };
            if reason == Some("source_unavailable") {
                continue;
            }
            let available =
                matches!(state, "reused" | "available") && available_revision(block).is_some();
            if required && !available {
                remaining.push(json!({"slot":slot,"reason_code":reason}));
            }
            let updated_at = if dependency_unverified {
                None
            } else {
                row.try_get::<Option<Value>, _>("updated_at")?
            };
            components.push(json!({
                "slot":slot,"required":required,"availability":block["state"],"execution":execution,
                "reason_code":reason,"updated_at":updated_at,
            }));
        }
    }
    let mut result = json!({
        "my_request":my_request,
        "components":(!components.is_empty()).then_some(components),
        "remaining":(!remaining.is_empty()).then_some(remaining),
    });
    result["progress_revision"] = json!(content_hash(&result.to_string()));
    Ok(Some(result))
}

fn execution(
    state: &str,
    reason: Option<&str>,
    supplier: Option<&str>,
    failure: Option<&str>,
) -> (&'static str, Option<&'static str>) {
    let reason = public_reason(reason);
    if reason == Some("dispatch_unresolved") {
        return ("unknown", reason);
    }
    match state {
        "pending" => ("idle", reason),
        "waiting" | "handed_off" | "blocked" => ("waiting", reason),
        "reused" | "available" | "partial" => ("settled", reason),
        "failed" => ("failed", reason.or(Some("execution_failed"))),
        "joined" | "queued" | "running" => match supplier {
            Some("pending") => ("queued", reason),
            Some("running") => ("running", reason),
            Some("failed") if failure == Some("ai_dispatch_unknown") => {
                ("unknown", Some("dispatch_unresolved"))
            }
            Some("failed") => ("failed", Some("execution_failed")),
            Some("succeeded") => ("settled", Some("awaiting_validation")),
            Some("skipped" | "cancelled") => ("waiting", Some("execution_stopped")),
            _ => ("unknown", reason),
        },
        _ => ("unknown", reason),
    }
}

fn public_reason(reason: Option<&str>) -> Option<&'static str> {
    match reason? {
        "missing_image" => Some("missing_image"),
        "missing_material" => Some("missing_material"),
        "insufficient_evidence" => Some("insufficient_evidence"),
        "waiting_p12" => Some("readers_pending"),
        "dispatch_closed" => Some("dispatch_closed"),
        "ai_prior_dispatch_unresolved" | "ai_dispatch_unknown" => Some("dispatch_unresolved"),
        "source_unavailable" | "need_scope_changed" | "usage_not_permitted" => {
            Some("source_unavailable")
        }
        "dependency_unverified" => Some("dependency_unverified"),
        "core_snapshot_changed" => Some("materials_updated"),
        _ => None,
    }
}
