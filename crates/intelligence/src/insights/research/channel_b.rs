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
        let Some(observation) = observe_production_in(&mut tx, &need).await? else {
            continue;
        };
        let target = Target { need, observation };
        if reuse::find_in(&mut tx, &target).await?.is_some() {
            continue;
        }
        let Target { need, observation } = target;
        if observation.speaker.is_none() && observation.source_ref != need.source {
            continue;
        }
        let Some(legacy) = comment_legacy::find_in(
            &mut tx,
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
            continue;
        };
        let (Some(result), Some(result_ref), Some(invocation_ref)) = (
            legacy.result,
            legacy.accepted,
            legacy.detail["invocation_ref"]
                .as_str()
                .and_then(|value| value.parse::<Uuid>().ok()),
        ) else {
            continue;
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
        .fetch_optional(&mut *tx)
        .await?;
        let Some(binding_ref) = binding_ref else {
            continue;
        };
        let unit = store::start_in(
            &mut tx,
            need.domain,
            need.work,
            "comment",
            "legacy",
            CONTRACT,
            &legacy.input_fingerprint,
        )
        .await?;
        store::register_in(&mut tx, unit, &need, 1).await?;
        store::finish_target_in(
            &mut tx,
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
        store::finish_unit_in(&mut tx, unit, None).await?;
        reader_assets::publish_in(&mut tx, need.id).await?;
        tx.commit().await?;
        consumed += 1;
    }
    Ok(consumed)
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
