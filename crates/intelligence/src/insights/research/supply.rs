//! Resolve one P13 component from current, authorized research. Production resolution is non-paying.
mod publish;
pub(super) use publish::satisfies;
mod recipe;

use super::scope;
use crate::ai_foundation::{
    content_understanding::shared_supply::{self, Attempt, CoreLookup, DeepRequest},
    store::FoundationError,
};
use linggan_storage_postgres::Database;
use recipe::Plan;
use serde_json::{Value, json};
use sqlx::PgConnection;
use uuid::Uuid;

struct Need<'a> {
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    reference: Uuid,
    slot: &'a str,
    change: Uuid,
}

pub(super) async fn resolve(
    db: &Database,
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    need: Uuid,
    slot: &str,
) -> sqlx::Result<()> {
    let mut tx = db.pool().begin().await?;
    let change: Option<Uuid> = sqlx::query_scalar(
        "SELECT n.last_change FROM insights_research_need n
         JOIN insights_research_active_scope a USING(domain_ref,policy_revision)
         JOIN insights_note_semantic_profile p USING(profile_ref)
         WHERE n.need_ref=$1 AND n.domain_ref=$2 AND n.profile_ref=$3 AND n.work_ref=$4
           AND n.lane='A' AND n.question_key=$5 AND n.state NOT IN ('superseded','cancelled')
           AND p.subject_ref=n.work_ref AND p.domain_ref=n.domain_ref AND p.visible
           AND p.source_kind='external_material' AND p.evaluation_ref IS NOT NULL
           AND EXISTS (SELECT FROM insights_research_demand d
                       WHERE d.need_ref=n.need_ref AND d.state='active')",
    )
    .bind(need)
    .bind(domain)
    .bind(profile)
    .bind(work)
    .bind(slot)
    .fetch_optional(&mut *tx)
    .await?
    .flatten();
    let Some(change) = change else {
        return Ok(());
    };
    let need = Need {
        domain,
        profile,
        work,
        reference: need,
        slot,
        change,
    };
    let target = scope::source_scope(&mut tx, domain, work).await?;
    let Some(target) = target.filter(|scope| scope.read_enabled) else {
        status(
            &mut tx,
            &need,
            "blocked",
            Some("source_unavailable"),
            json!({}),
        )
        .await?;
        return tx.commit().await;
    };
    let expression_only =
        target.purpose.as_deref() != Some("operating") || target.role != "primary";
    if expression_only && slot != "expression" {
        status(
            &mut tx,
            &need,
            "blocked",
            Some("usage_not_permitted"),
            json!({}),
        )
        .await?;
        return tx.commit().await;
    }
    let previous = publish::current(&mut tx, &need, &target).await?;
    if slot == "readers" {
        let (state, reason) = if previous.has_content() {
            ("reused", None)
        } else {
            ("waiting", Some("waiting_p12"))
        };
        status(&mut tx, &need, state, reason, json!({})).await?;
        return tx.commit().await;
    }

    let Some(packet) = shared_supply::packet(&mut tx, domain, work)
        .await
        .map_err(storage_error)?
    else {
        status(
            &mut tx,
            &need,
            "waiting",
            Some("missing_material"),
            json!({}),
        )
        .await?;
        return tx.commit().await;
    };
    let mut plan = Plan::new(slot, &packet, &previous);
    let core = shared_supply::core(&mut tx, domain, &packet)
        .await
        .map_err(storage_error)?;
    let mut candidates = Vec::new();
    match core {
        CoreLookup::Published(core) => {
            let mut core_candidates = recipe::from_core(&mut tx, &need, &packet, &core).await?;
            if !core_candidates.is_empty() {
                let binding = bind(
                    &mut tx,
                    &need,
                    "core",
                    &core.attempt,
                    Some(core.result()),
                    None,
                )
                .await?;
                for candidate in &mut core_candidates {
                    candidate.link(binding, core.result(), core.attempt.invocation);
                }
                plan.core_covers(&core_candidates);
                candidates.append(&mut core_candidates);
            }
            if let Some(first) = plan.questions.first() {
                let questions = plan.questions.clone();
                let requested: Vec<_> = questions
                    .iter()
                    .map(|question| question.value.clone())
                    .collect();
                let request = DeepRequest {
                    mode: first.mode,
                    base_mode: None,
                    questions: &requested,
                };
                let (manifest, supplies) =
                    shared_supply::deep_results(&mut tx, domain, &packet, &core, &request)
                        .await
                        .map_err(storage_error)?;
                for question in questions {
                    for supply in supplies
                        .iter()
                        .filter(|supply| supply.contains(&question.value))
                    {
                        if supply.status(&question.value) == Some("answered") {
                            let mut found = recipe::from_deep(
                                &mut tx, &need, &packet, &question, &manifest, supply,
                            )
                            .await?;
                            if !found.is_empty() {
                                let result = supply.attempt.request;
                                let binding = bind(
                                    &mut tx,
                                    &need,
                                    "deep",
                                    &supply.attempt,
                                    Some(result),
                                    None,
                                )
                                .await?;
                                for candidate in &mut found {
                                    candidate.link(binding, result, supply.attempt.invocation);
                                }
                                candidates.append(&mut found);
                                plan.answer(&question);
                                break;
                            }
                            bind(
                                &mut tx,
                                &need,
                                "deep",
                                &supply.attempt,
                                None,
                                Some("insufficient_evidence"),
                            )
                            .await?;
                            plan.wait_for(&question, "insufficient_evidence");
                        } else if supply.attempt.reason.as_deref() == Some("ai_dispatch_unknown") {
                            bind(
                                &mut tx,
                                &need,
                                "deep",
                                &supply.attempt,
                                None,
                                Some("ai_prior_dispatch_unresolved"),
                            )
                            .await?;
                            plan.wait_for(&question, "ai_prior_dispatch_unresolved");
                        } else if supply.attempt.in_flight() {
                            bind(&mut tx, &need, "deep", &supply.attempt, None, None).await?;
                            plan.wait_for(&question, "joined");
                        } else if supply.findings.is_some()
                            || supply.attempt.reason.as_deref()
                                == Some("content_understanding_deep_insufficient_evidence")
                        {
                            bind(
                                &mut tx,
                                &need,
                                "deep",
                                &supply.attempt,
                                None,
                                Some("insufficient_evidence"),
                            )
                            .await?;
                            plan.wait_for(&question, "insufficient_evidence");
                        } else {
                            bind(&mut tx, &need, "deep", &supply.attempt, None, None).await?;
                            plan.wait_for(&question, "deep_attempt_finished");
                        }
                    }
                }
            }
        }
        CoreLookup::Attempted(attempt) => {
            let gap = match (attempt.reason.as_deref(), attempt.in_flight()) {
                (Some("ai_dispatch_unknown"), _) => "ai_prior_dispatch_unresolved",
                (_, true) => "joined",
                _ => "core_attempt_finished",
            };
            bind(&mut tx, &need, "core", &attempt, None, Some(gap)).await?;
            plan.core_wait(gap);
        }
        CoreLookup::Missing { snapshot_changed } => {
            plan.core_wait(if snapshot_changed {
                "core_snapshot_changed"
            } else if packet.coverage["materialReadiness"]["state"] != "ready" {
                "missing_material"
            } else {
                "dispatch_closed"
            });
        }
    }
    tx.commit().await?;

    let publication = publish::apply(db, &need, previous, &plan, candidates).await?;
    let (state, reason) = plan.status(publication);
    let mut conn = db.pool().acquire().await?;
    status(&mut conn, &need, state, reason, plan.detail()).await
}

async fn status(
    conn: &mut PgConnection,
    need: &Need<'_>,
    state: &str,
    reason: Option<&str>,
    detail: Value,
) -> sqlx::Result<()> {
    sqlx::query(
        "UPDATE insights_research_need n SET state=$2,reason=$3,detail=$4,updated_at=scope_001_now()
         WHERE n.need_ref=$1 AND n.last_change=$5 AND n.state NOT IN ('superseded','cancelled')
           AND (n.state,n.reason,n.detail) IS DISTINCT FROM ($2,$3,$4)",
    )
    .bind(need.reference)
    .bind(state)
    .bind(reason)
    .bind(detail)
    .bind(need.change)
    .execute(conn)
    .await?;
    Ok(())
}

async fn bind(
    conn: &mut PgConnection,
    need: &Need<'_>,
    producer: &str,
    attempt: &Attempt,
    result: Option<Uuid>,
    gap: Option<&str>,
) -> sqlx::Result<Uuid> {
    let disposition = match (result.is_some(), attempt.in_flight(), gap) {
        (true, _, _) => "existing",
        (_, true, _) => "shared",
        (_, _, Some("insufficient_evidence" | "ai_prior_dispatch_unresolved")) => "waiting",
        _ => "failed",
    };
    sqlx::query_scalar(
        "INSERT INTO insights_research_binding
           (need_ref,producer_kind,command_ref,supplier_request_ref,batch_ref,item_ref,
            method,input_fingerprint,disposition,reason,accepted_result_ref)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)
         ON CONFLICT (need_ref,producer_kind,input_fingerprint) DO UPDATE SET
             command_ref=excluded.command_ref,supplier_request_ref=excluded.supplier_request_ref,
             batch_ref=excluded.batch_ref,item_ref=excluded.item_ref,reason=excluded.reason,
             disposition=CASE WHEN insights_research_binding.supplier_request_ref=excluded.supplier_request_ref
                       AND (insights_research_binding.accepted_result_ref IS NOT NULL
                            OR insights_research_binding.disposition IN ('shared','produced'))
                       THEN insights_research_binding.disposition ELSE excluded.disposition END,
             accepted_result_ref=CASE WHEN insights_research_binding.supplier_request_ref=excluded.supplier_request_ref
                       THEN coalesce(excluded.accepted_result_ref,insights_research_binding.accepted_result_ref)
                       ELSE excluded.accepted_result_ref END
         RETURNING binding_ref",
    )
    .bind(need.reference)
    .bind(producer)
    .bind(attempt.command)
    .bind(attempt.request)
    .bind(attempt.batch)
    .bind(attempt.item)
    .bind(if producer == "core" { shared_supply::CORE_METHOD } else { shared_supply::DEEP_METHOD })
    .bind(&attempt.fingerprint)
    .bind(disposition)
    .bind(attempt.reason.as_deref().or(gap))
    .bind(result)
    .fetch_one(conn)
    .await
}

fn storage_error(error: FoundationError) -> sqlx::Error {
    match error {
        FoundationError::Database(error) => error,
        error => sqlx::Error::Protocol(error.to_string()),
    }
}

#[cfg(test)]
mod tests;
