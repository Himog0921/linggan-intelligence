//! Consume independent reader targets and publish evidence-backed reader assets.
mod current;
mod packet;
mod production;
mod reuse;
mod validate;
pub(super) use production::dispatch_current_in;
pub use production::dispatch_tick;
#[cfg(test)]
mod replay;
pub mod session;
mod store;

use crate::ai_foundation::comment_understanding::CONTRACT;
use linggan_storage_postgres::Database;
use serde_json::Value;
use uuid::Uuid;

use self::{
    current::observe_production_in,
    packet::{Stage, Target},
    store::TargetResult,
};
use super::{reader_assets, schedule::comment_legacy};

const PAGE_SIZE: i64 = 40;

/// Keep an already qualified review when historical offline evidence is discovered later.
pub(super) async fn has_other_review_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    work: Uuid,
    key: &str,
    request: Uuid,
) -> sqlx::Result<bool> {
    let needs = sqlx::query(
        "SELECT n.*, (n.detail->>'source_ref')::uuid AS source_ref, 0::bigint AS truncations
         FROM insights_research_need n
         JOIN insights_research_active_scope a ON a.domain_ref=n.domain_ref
           AND a.policy_revision=n.policy_revision AND a.purpose='operating'
         WHERE n.domain_ref=$1 AND n.work_ref=$2 AND n.target_key=$3
           AND n.lane='B' AND n.question_key='comment_understanding'
           AND n.state NOT IN ('blocked','cancelled','superseded')
           AND n.detail->>'source_ref' IS NOT NULL
           AND EXISTS (SELECT FROM insights_comment_b_unit_target t
             WHERE t.need_ref=n.need_ref AND t.state IN ('accepted','needs_context'))",
    )
    .bind(domain)
    .bind(work)
    .bind(key)
    .fetch_all(&mut **tx)
    .await?;
    for row in needs {
        let need = current::Need::from_row(row)?;
        let Some(observation) = observe_production_in(tx, &need).await? else {
            continue;
        };
        let target = Target { need, observation };
        let Some(review) = reuse::find_in(tx, &target).await? else {
            continue;
        };
        if review.origin != "legacy"
            || target.need.detail["legacy"]["request_ref"] != serde_json::json!(request)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Import proven legacy results and record planning separately from dispatch.
pub async fn tick(db: &Database, domain: Option<Uuid>) -> sqlx::Result<usize> {
    consume(
        db,
        Scope {
            domain,
            profiles: None,
        },
    )
    .await
}

/// Use the same scope for legacy imports and both planning stages.
pub async fn tick_profiles(db: &Database, domain: Uuid, profiles: &[Uuid]) -> sqlx::Result<usize> {
    consume(
        db,
        Scope {
            domain: Some(domain),
            profiles: Some(profiles),
        },
    )
    .await
}

#[derive(Clone, Copy)]
struct Scope<'a> {
    domain: Option<Uuid>,
    profiles: Option<&'a [Uuid]>,
}

async fn consume(db: &Database, scope: Scope<'_>) -> sqlx::Result<usize> {
    let consumed = import_legacy(db, scope).await?;
    for stage in [Stage::Comment, Stage::Discovery] {
        let mut tx = db.pool().begin().await?;
        let units = plan_in(&mut tx, scope, stage, "pending").await?;
        for unit in units {
            let id = register_in(&mut tx, &unit, "pending").await?;
            if !unit.fits {
                store::finish_unit_in(&mut tx, id, Some("input_over_limit")).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(consumed)
}

async fn import_legacy(db: &Database, scope: Scope<'_>) -> sqlx::Result<usize> {
    let mut consumed = 0;
    let mut cursor = None;
    while consumed < PAGE_SIZE as usize {
        let mut tx = db.pool().begin().await?;
        let mut needs =
            store::select_in(&mut tx, scope, "comment", "legacy", None, cursor, 1).await?;
        let Some(need) = needs.pop() else {
            break;
        };
        cursor = Some(need.id);
        if import_legacy_need_in(&mut tx, need).await? {
            tx.commit().await?;
            consumed += 1;
        }
    }
    Ok(consumed)
}

/// Consume the exact needs owned by one historical manifest. Planning and dispatch
/// remain on their regular entry points.
pub(super) async fn import_exact_legacy(
    db: &Database,
    domain: Uuid,
    needs: &[Uuid],
) -> sqlx::Result<usize> {
    let scope = Scope {
        domain: Some(domain),
        profiles: None,
    };
    let mut consumed = 0;
    for id in needs {
        let mut tx = db.pool().begin().await?;
        let target = store::select_in(&mut tx, scope, "comment", "legacy", Some(*id), None, 1)
            .await?
            .pop();
        if let Some(need) = target
            && import_legacy_need_in(&mut tx, need).await?
        {
            tx.commit().await?;
            consumed += 1;
        }
    }
    Ok(consumed)
}

async fn import_legacy_need_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    need: current::Need,
) -> sqlx::Result<bool> {
    let Some(observation) = observe_production_in(tx, &need).await? else {
        return Ok(false);
    };
    let target = Target { need, observation };
    if reuse::find_in(tx, &target).await?.is_some() {
        return Ok(false);
    }
    let Target { need, observation } = target;
    if observation.speaker.is_none() && observation.source_ref != need.source {
        return Ok(false);
    }
    let Some(legacy) = comment_legacy::find_in(
        tx,
        need.domain,
        need.work,
        &need.key,
        comment_legacy::Current {
            source: need.source,
            raw: &observation.raw,
            cleaned: &observation.cleaned,
            speaker: observation.speaker.as_deref(),
            confirmed_parent: observation.parent_key.as_deref(),
            parent_text: observation
                .parent
                .as_ref()
                .map(|parent| parent.text.as_str()),
            parent_source: observation.readable_parent_source,
            is_reply: observation.is_reply,
        },
    )
    .await?
    else {
        return Ok(false);
    };
    if legacy.detail != need.detail["legacy"] {
        return Ok(false);
    }
    let (Some(result), Some(result_ref), Some(invocation_ref)) = (
        legacy.result,
        legacy.accepted,
        legacy.detail["invocation_ref"]
            .as_str()
            .and_then(|value| value.parse::<Uuid>().ok()),
    ) else {
        return Ok(false);
    };
    let binding_ref: Option<Uuid> = sqlx::query_scalar(
        "SELECT binding_ref FROM insights_research_binding
         WHERE need_ref=$1 AND producer_kind='comment_understanding' AND method=$2
           AND input_fingerprint=$3 AND disposition='existing'
           AND supplier_request_ref=$4 AND accepted_result_ref=$4",
    )
    .bind(need.id)
    .bind(CONTRACT)
    .bind(&legacy.input_fingerprint)
    .bind(result_ref)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(binding_ref) = binding_ref else {
        return Ok(false);
    };
    let unit = store::start_in(
        tx,
        need.domain,
        need.work,
        "comment",
        "legacy",
        CONTRACT,
        &legacy.input_fingerprint,
    )
    .await?;
    store::register_in(tx, unit, &need, 1).await?;
    store::finish_target_in(
        tx,
        unit,
        need.id,
        &TargetResult::from_comment(result),
        Some(store::LegacyReceipt {
            binding_ref,
            result_ref,
            invocation_ref,
        }),
    )
    .await?;
    store::finish_unit_in(tx, unit, None).await?;
    reader_assets::publish_in(tx, need.id).await?;
    Ok(true)
}

async fn plan_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    scope: Scope<'_>,
    stage: Stage,
    origin: &str,
) -> sqlx::Result<Vec<packet::Unit>> {
    let mut targets = Vec::new();
    let mut cursor = None;
    while targets.len() < PAGE_SIZE as usize {
        let needs = store::select_in(
            tx,
            scope,
            stage.key(),
            origin,
            None,
            cursor,
            PAGE_SIZE - targets.len() as i64,
        )
        .await?;
        if needs.is_empty() {
            break;
        }
        for need in needs {
            cursor = Some(need.id);
            let observation = if origin == "synthetic" {
                current::observe_in(tx, &need).await?
            } else {
                observe_production_in(tx, &need).await?
            };
            let Some(observation) = observation else {
                continue;
            };
            let target = Target { need, observation };
            if target.ready(stage) && plan_target_in(tx, &target, stage, origin).await? {
                targets.push(target);
            }
        }
    }
    Ok(packet::split(stage, targets))
}

async fn plan_target_in(
    conn: &mut sqlx::PgConnection,
    target: &Target,
    stage: Stage,
    origin: &str,
) -> sqlx::Result<bool> {
    if origin == "synthetic" {
        return Ok(true);
    }
    let review = reuse::find_in(conn, target).await?;
    Ok(match stage {
        Stage::Comment => review.is_none(),
        Stage::Discovery => review.is_some_and(|review| review.outcome == "signals"),
    })
}

async fn register_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    unit: &packet::Unit,
    origin: &str,
) -> sqlx::Result<Uuid> {
    let first = &unit.targets[0].need;
    let stage = unit.request.stage;
    let id = store::start_in(
        tx,
        first.domain,
        first.work,
        stage.key(),
        origin,
        stage.method(),
        &unit.fingerprint,
    )
    .await?;
    for (position, target) in unit.targets.iter().enumerate() {
        store::register_in(tx, id, &target.need, position as i32 + 1).await?;
        if !unit.fits {
            store::finish_target_in(
                tx,
                id,
                target.need.id,
                &TargetResult::withheld("input_over_limit"),
                None,
            )
            .await?;
        }
    }
    if unit.fits && origin == "pending" {
        store::mark_planned_in(tx, id).await?;
    }
    Ok(id)
}

fn outcome(result: &Value) -> &'static str {
    if result["outcome"] == "needs_context" {
        "needs_context"
    } else {
        "accepted"
    }
}

#[cfg(test)]
pub(super) use packet::Request;
#[cfg(test)]
pub(super) use replay::{Reply, tick_with_transport};

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "channel_b/production_tests.rs"]
mod production_tests;
