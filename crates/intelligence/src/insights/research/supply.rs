//! Resolve one P13 component from current, authorized research. Production resolution is non-paying.
mod publish;
pub(super) use publish::satisfies;
mod asset;
mod recipe;

use super::scope;
use crate::ai_foundation::{
    content_understanding::{
        Packet,
        shared_supply::{self, Attempt, CoreLookup, CoreSupply, DeepRequest},
    },
    store::FoundationError,
};
use linggan_storage_postgres::Database;
use recipe::{Candidate, Plan};
use serde_json::{Value, json};
use sqlx::{PgConnection, Postgres, Transaction};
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
    let change = active_change(&mut tx, domain, profile, work, need, slot).await?;
    let Some((change, change_kind)) = change else {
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

    let refresh_expression = slot == "expression"
        && matches!(
            change_kind.as_str(),
            "deep" | "material" | "media" | "usage" | "policy" | "reconcile"
        );
    if slot == "expression" && previous.satisfies(slot) && !refresh_expression {
        status(
            &mut tx,
            &need,
            "reused",
            None,
            json!({"origins":["reuse_published"]}),
        )
        .await?;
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
    let (plan, candidates) =
        resolve_candidates(&mut tx, &need, &packet, &previous, refresh_expression).await?;
    tx.commit().await?;

    let publication = publish::apply(db, &need, previous, &plan, candidates).await?;
    let (state, reason) = plan.status(publication);
    let mut conn = db.pool().acquire().await?;
    status(&mut conn, &need, state, reason, plan.detail()).await
}

async fn resolve_candidates(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    packet: &Packet,
    previous: &publish::Previous,
    refresh_expression: bool,
) -> sqlx::Result<(Plan, Vec<Candidate>)> {
    let mut plan = Plan::new(need.slot, packet, previous, refresh_expression);
    if previous.has_content() {
        plan.origin("reuse_published");
    }
    let core = shared_supply::core(tx, need.domain, packet)
        .await
        .map_err(storage_error)?;
    let current_core = match &core {
        CoreLookup::Published(core) => Some(core),
        _ => None,
    };
    let mut candidates = Vec::new();
    consult_deep(tx, need, packet, current_core, &mut plan, &mut candidates).await?;
    candidates.extend(consult_core(tx, need, packet, core, &mut plan).await?);
    if need.slot == "expression"
        && !previous.has_title_suggestion()
        && !candidates.iter().any(|candidate| {
            candidate.claim_kind == "editorial_suggestion"
                && candidate
                    .asset
                    .as_ref()
                    .is_some_and(|asset| asset["asset_kind"] == "title")
        })
    {
        let local = recipe::local(tx, need, packet).await?;
        if !local.is_empty() {
            plan.origin("local_projection");
            candidates.extend(local);
        }
    }
    Ok((plan, candidates))
}

async fn active_change(
    conn: &mut PgConnection,
    domain: Uuid,
    profile: Uuid,
    work: Uuid,
    need: Uuid,
    slot: &str,
) -> sqlx::Result<Option<(Uuid, String)>> {
    sqlx::query_as(
        "SELECT n.last_change,c.source_kind FROM insights_research_need n
         JOIN insights_research_change c ON c.change_ref=n.last_change
         JOIN insights_research_active_scope a ON a.domain_ref=n.domain_ref AND a.policy_revision=n.policy_revision
         JOIN insights_note_semantic_profile p ON p.profile_ref=n.profile_ref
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
    .fetch_optional(conn)
    .await
}

async fn consult_core(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    packet: &Packet,
    core: CoreLookup,
    plan: &mut Plan,
) -> sqlx::Result<Vec<Candidate>> {
    let mut candidates = Vec::new();
    match core {
        CoreLookup::Published(core) if plan.needs_core() => {
            let mut core_candidates = recipe::from_core(tx, need, packet, &core).await?;
            if !core_candidates.is_empty() {
                let binding =
                    bind(tx, need, "core", &core.attempt, Some(core.result()), None).await?;
                for candidate in &mut core_candidates {
                    candidate.link(binding, core.result(), core.attempt.invocation);
                }
                plan.core_covers(&core_candidates);
                plan.origin("reuse_core");
                candidates.append(&mut core_candidates);
            }
        }
        CoreLookup::Published(_) => {}
        CoreLookup::Attempted(attempt) if !plan.questions.is_empty() => {
            let gap = match (attempt.reason.as_deref(), attempt.in_flight()) {
                (Some("ai_dispatch_unknown"), _) => "ai_prior_dispatch_unresolved",
                (_, true) => "joined",
                _ => "core_attempt_finished",
            };
            bind(tx, need, "core", &attempt, None, Some(gap)).await?;
            plan.core_wait(gap);
        }
        CoreLookup::Attempted(_) => {}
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
    Ok(candidates)
}

async fn consult_deep(
    tx: &mut Transaction<'_, Postgres>,
    need: &Need<'_>,
    packet: &Packet,
    core: Option<&CoreSupply>,
    plan: &mut Plan,
    candidates: &mut Vec<Candidate>,
) -> sqlx::Result<()> {
    for question in plan.questions.clone() {
        let request = DeepRequest {
            mode: question.mode,
            base_mode: None,
            questions: std::slice::from_ref(&question.value),
        };
        let (histories, incompatible) = shared_supply::historical_deep(
            tx,
            need.domain,
            need.work,
            core,
            &request,
            need.slot == "expression",
        )
        .await
        .map_err(storage_error)?;
        if let Some(reason) = incompatible {
            plan.wait_for(&question, reason);
        }

        let mut answered = false;
        for history in &histories {
            let supply = &history.supply;
            let Some(supplied_question) = supply.questions.iter().find(|old| {
                old.same_meaning(&question.value) && supply.status(old) == Some("answered")
            }) else {
                plan.wait_for(&question, "insufficient_evidence");
                continue;
            };
            let mut found =
                recipe::from_deep(tx, need, packet, &question, supplied_question, history).await?;
            if found.is_empty() {
                plan.wait_for(&question, "incompatible_deep_basis");
                continue;
            }
            found.retain(|candidate| !candidates.iter().any(|prior| prior.key == candidate.key));
            if !found.is_empty() {
                let result = supply.attempt.request;
                let binding = bind(tx, need, "deep", &supply.attempt, Some(result), None).await?;
                for candidate in &mut found {
                    candidate.link(binding, result, supply.attempt.invocation);
                }
                candidates.append(&mut found);
                plan.origin("reuse_deep");
            }
            answered = true;
            if need.slot != "expression" {
                break;
            }
        }
        if answered {
            plan.answer(&question);
            continue;
        }
        let Some(core) = core else { continue };
        let (_, attempts) = shared_supply::deep_results(tx, need.domain, packet, core, &request)
            .await
            .map_err(storage_error)?;
        for attempt in attempts
            .iter()
            .filter(|result| result.findings.is_none())
            .map(|result| &result.attempt)
        {
            let (gap, binding_gap) = if attempt.reason.as_deref() == Some("ai_dispatch_unknown") {
                (
                    "ai_prior_dispatch_unresolved",
                    Some("ai_prior_dispatch_unresolved"),
                )
            } else if attempt.in_flight() {
                ("joined", None)
            } else if attempt.reason.as_deref()
                == Some("content_understanding_deep_insufficient_evidence")
            {
                ("insufficient_evidence", Some("insufficient_evidence"))
            } else {
                ("deep_attempt_finished", None)
            };
            bind(tx, need, "deep", attempt, None, binding_gap).await?;
            plan.wait_for(&question, gap);
        }
    }
    Ok(())
}

pub(super) fn has_local_expression_input(title: &str) -> bool {
    !asset::title_quantities(title).is_empty()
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
    let fingerprint = if result.is_some()
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM insights_research_binding
             WHERE need_ref=$1 AND producer_kind=$2 AND input_fingerprint=$3
               AND accepted_result_ref IS NOT NULL AND supplier_request_ref<>$4)",
        )
        .bind(need.reference)
        .bind(producer)
        .bind(&attempt.fingerprint)
        .bind(attempt.request)
        .fetch_one(&mut *conn)
        .await?
    {
        crate::research_text::content_hash(
            &json!(["shared-supplier", attempt.fingerprint, attempt.request]).to_string(),
        )
    } else {
        attempt.fingerprint.clone()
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
    .bind(fingerprint)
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
