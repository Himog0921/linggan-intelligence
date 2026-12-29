use crate::ai_foundation::{content_understanding::shared_supply, store::FoundationError};
use linggan_storage_postgres::Database;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

use super::super::{scope, supply};
use super::{Change, Outcome, tick_changes};

const REUSE_SOURCE: &str = "history_work_reuse";

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HistoricalWorkReuseApproval {
    pub work_ref: Uuid,
    pub slot: String,
    pub version: String,
}

/// Inspect each requested operating work against the current component resolver.
/// This reports only identities, states and evidence counts. It registers nothing.
pub async fn preview_historical_work_supply(
    db: &Database,
    domain: Uuid,
    works: &[Uuid],
) -> sqlx::Result<Vec<Value>> {
    if works.is_empty() || works.len() > 30 {
        return Err(sqlx::Error::Protocol("invalid_work_supply_page".into()));
    }
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let mut rows = Vec::with_capacity(works.len());
    for &work in works {
        let Some((profile, scope)) = qualified_scope(&mut tx, domain, work).await? else {
            rows.push(json!({"work_ref":work,"disposition":"permission_lost"}));
            continue;
        };
        rows.push(supply::preview_work(&mut tx, domain, profile, work, &scope).await?);
    }
    tx.rollback().await?;
    Ok(rows)
}

/// Apply an explicitly authorized component list through the usual research
/// change consumer. The frozen version is recalculated before writing a binding.
pub async fn intake_historical_work_reuse(
    db: &Database,
    domain: Uuid,
    actor: Uuid,
    approvals: &[HistoricalWorkReuseApproval],
) -> sqlx::Result<Value> {
    let keys: HashSet<_> = approvals
        .iter()
        .map(|a| (a.work_ref, a.slot.as_str()))
        .collect();
    if approvals.is_empty()
        || approvals.len() > 30
        || keys.len() != approvals.len()
        || approvals.iter().any(|a| {
            a.work_ref.is_nil()
                || !matches!(a.slot.as_str(), "conclusion" | "construction")
                || a.version.len() != 64
                || !a.version.bytes().all(|v| v.is_ascii_hexdigit())
        })
    {
        return Err(sqlx::Error::Protocol("invalid_work_reuse_manifest".into()));
    }
    let mut tx = db.pool().begin().await?;
    let authorized: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM linggan_ops_member m WHERE m.member_ref=$1
          AND m.state='active' AND m.role='admin')",
    )
    .bind(actor)
    .fetch_one(&mut *tx)
    .await?;
    if !authorized || !maintenance_open(&mut tx, domain).await? {
        return Err(sqlx::Error::Protocol("work_reuse_window_closed".into()));
    }
    let mut changes = Vec::with_capacity(approvals.len());
    let mut staged = 0;
    for approval in approvals {
        let prior: Option<Uuid> = sqlx::query_scalar(
            "SELECT change_ref FROM insights_research_change WHERE source_kind=$1 AND source_key=$2::uuid::text
             AND event_version=$3 AND domain_ref=$4 AND work_ref=$2 AND target_key=$5",
        ).bind(REUSE_SOURCE).bind(approval.work_ref).bind(&approval.version)
            .bind(domain).bind(&approval.slot).fetch_optional(&mut *tx).await?;
        if let Some(reference) = prior {
            changes.push(reference);
            continue;
        }
        let Some((profile, scope)) = qualified_scope(&mut tx, domain, approval.work_ref).await?
        else {
            return Err(sqlx::Error::Protocol("work_reuse_scope_changed".into()));
        };
        let preview =
            supply::preview_work(&mut tx, domain, profile, approval.work_ref, &scope).await?;
        let matched = preview["components"].as_array().is_some_and(|components| {
            components.iter().any(|c| {
                c["slot"] == approval.slot && c["historical_reuse"]["version"] == approval.version
            })
        });
        if !matched {
            return Err(sqlx::Error::Protocol("work_reuse_version_changed".into()));
        }
        let reference: Uuid = sqlx::query_scalar(
            "INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref,target_key)
             VALUES($1,$2::uuid::text,$3,$4,$2,$5,$6) RETURNING change_ref",
        ).bind(REUSE_SOURCE).bind(approval.work_ref).bind(&approval.version).bind(domain)
            .bind(profile).bind(&approval.slot).fetch_one(&mut *tx).await?;
        sqlx::query(
            "INSERT INTO insights_research_event(event_key,event_kind,event_digest,domain_ref,
                profile_ref,target_ref,actor_ref,reason_code,change_ref)
             VALUES($1,'historical_core_reuse_approved',$2,$3,$4,$5,$6,'approved_existing_supply',$7)",
        )
        .bind(format!("history-work-reuse-approval:{reference}"))
        .bind(&approval.version)
        .bind(domain)
        .bind(profile)
        .bind(approval.work_ref)
        .bind(actor)
        .bind(reference)
        .execute(&mut *tx)
        .await?;
        changes.push(reference);
        staged += 1;
    }
    tx.commit().await?;

    let paused: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_change WHERE change_ref=ANY($1)
         AND (state='blocked' OR (state='retry' AND next_check_at>scope_001_now())))",
    )
    .bind(&changes)
    .fetch_one(db.pool())
    .await?;
    let applied = if paused {
        0
    } else {
        tick_changes(db, domain, &changes).await?
    };
    let records: Vec<Value> = sqlx::query_scalar(
        "SELECT jsonb_build_object('work_ref',w.work_ref,'slot',w.target_key,'version',w.event_version,
           'change_ref',w.change_ref,'state',w.state,'reason',w.reason,
           'current_revision_ref',b.revision_ref)
         FROM insights_research_change w LEFT JOIN insights_research_brief_item b
           ON b.profile_ref=w.profile_ref AND b.slot=w.target_key WHERE w.change_ref=ANY($1)
         ORDER BY w.work_ref,w.target_key",
    ).bind(&changes).fetch_all(db.pool()).await?;
    Ok(json!({"new_changes":staged,"applied":applied,"items":records}))
}

pub(super) async fn process_reuse(
    db: &Database,
    mut tx: Transaction<'_, Postgres>,
    change: &Change,
) -> sqlx::Result<Outcome> {
    let actor_current: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_event e JOIN linggan_ops_member m ON m.member_ref=e.actor_ref
           WHERE e.change_ref=$1 AND e.domain_ref=$2 AND e.target_ref=$3 AND e.event_digest=$4
             AND e.event_kind='historical_core_reuse_approved' AND m.state='active' AND m.role='admin')",
    )
    .bind(change.id)
    .bind(change.domain)
    .bind(change.work)
    .bind(&change.version)
    .fetch_one(&mut *tx)
    .await?;
    if !actor_current || !maintenance_open(&mut tx, change.domain).await? {
        return Ok(Outcome::Blocked("work_reuse_window_closed"));
    }
    let Some((profile, scope)) = qualified_scope(&mut tx, change.domain, change.work).await? else {
        return Ok(Outcome::Blocked("work_reuse_scope_changed"));
    };
    let Some(reference) =
        supply::historical_need(&mut tx, change.domain, profile, change.work, &change.target)
            .await?
    else {
        return Ok(Outcome::Blocked("work_reuse_need_changed"));
    };
    let need = supply::Need {
        domain: change.domain,
        profile,
        work: change.work,
        reference,
        change: change.id,
        slot: &change.target,
    };
    if supply::apply_historical(db, tx, &need, &scope, &change.version).await? {
        Ok(Outcome::Applied("historical_core_reused"))
    } else {
        Ok(Outcome::Blocked("work_reuse_version_changed"))
    }
}

async fn qualified_scope(
    conn: &mut PgConnection,
    domain: Uuid,
    work: Uuid,
) -> sqlx::Result<Option<(Uuid, scope::SourceScope)>> {
    let profile: Option<Uuid> = sqlx::query_scalar(
        "SELECT p.profile_ref FROM insights_note_semantic_profile p
         JOIN insights_semantic_evaluation e USING(evaluation_ref)
         JOIN insights_research_active_scope a ON a.domain_ref=p.domain_ref AND a.purpose='operating'
         WHERE p.subject_ref=$1 AND p.domain_ref=$2 AND p.visible
           AND p.source_kind='external_material' AND e.facts->'channel_a_auto'='true'::jsonb
           AND NOT EXISTS(SELECT FROM insights_owned_content WHERE content_public_ref=$1)",
    )
    .bind(work)
    .bind(domain)
    .fetch_optional(&mut *conn)
    .await?;
    let scope = scope::source_scope(conn, domain, work).await?;
    Ok(profile.zip(scope).filter(|(_, scope)| {
        scope.read_enabled
            && scope.role == "primary"
            && scope.purpose.as_deref() == Some("operating")
    }))
}

async fn maintenance_open(conn: &mut PgConnection, domain: Uuid) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM insights_research_active_scope s
           JOIN insights_research_policy_revision p ON p.domain_ref=s.domain_ref AND p.revision=s.policy_revision
           WHERE s.domain_ref=$1 AND s.purpose='operating' AND NOT p.dispatch_enabled)
           AND NOT EXISTS(SELECT FROM insights_research_dispatch_approval a
                          WHERE a.domain_ref=$1 AND a.stopped_at IS NULL)",
    ).bind(domain).fetch_one(conn).await
}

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
