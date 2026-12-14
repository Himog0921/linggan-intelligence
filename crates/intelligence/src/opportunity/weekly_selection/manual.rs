//! Explicit current-week submissions append a pick without rewriting the weekly receipt.
use super::{SelectionClock, create_idea, lock_week};
use crate::opportunity::topic_pool::{
    ManualSeedInput, ManualSeedRecord, TopicPoolError, create_manual_seed_in,
};
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ManualPlacement {
    Candidate,
    CurrentWeek,
    ExtraSeat,
}

pub async fn submit_manual_seed_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    member: Uuid,
    input: &ManualSeedInput,
) -> Result<(ManualSeedRecord, ManualPlacement), TopicPoolError> {
    let seed = create_manual_seed_in(tx, domain, member, input).await?;
    let Some(week) = seed.priority_week.as_deref() else {
        return Ok((seed, ManualPlacement::Candidate));
    };
    let clock = SelectionClock::read(tx, None).await?;
    if week < clock.week.as_str() {
        return Err(TopicPoolError::ManualSeedWeekClosed);
    }
    if week != clock.week {
        return Ok((seed, ManualPlacement::Candidate));
    }

    lock_week(tx, domain, week).await?;
    let Some((quota, policy)) = sqlx::query_as::<_, (i32, String)>(
        "SELECT quota, policy_version FROM linggan_opportunity_v2_selection_week
         WHERE domain_ref=$1 AND week=$2::date",
    )
    .bind(domain)
    .bind(week)
    .fetch_optional(&mut **tx)
    .await?
    else {
        // The normal draw will include this seed when the week opens.
        return Ok((seed, ManualPlacement::Candidate));
    };

    let (used, extra, rank): (i32, i32, i32) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE p.status <> 'withdrawn')::int,
                count(*) FILTER (WHERE d.matched_rule='manual_seed_extra')::int,
                coalesce(max(d.rank_position),0)+1
         FROM linggan_opportunity_v2_pick_state p
         JOIN linggan_opportunity_v2_decision d ON d.decision_ref=p.pick_ref
         WHERE p.domain_ref=$1 AND p.week=$2::date",
    )
    .bind(domain)
    .bind(week)
    .fetch_one(&mut **tx)
    .await?;
    let (placement, rule, seats) = if used >= quota + extra {
        (
            ManualPlacement::ExtraSeat,
            "manual_seed_extra",
            quota + extra + 1,
        )
    } else {
        (
            ManualPlacement::CurrentWeek,
            "manual_seed_current",
            quota + extra,
        )
    };
    let idea = create_idea(tx, domain, format!("机会卡 {week} · 第 {rank} 名")).await?;
    let facts = json!({
        "demand": {"recentNew":null, "total":null},
        "gap": {"kind":null, "externalCount":null, "externalTopLikes":null, "ownCount":null, "ownTopReads":null},
        "feasible": {"validAngles":null, "anglesPending":false, "draft":"not_generated"},
        "rank": {"position":rank, "quota":seats, "inQueue":false},
        "backfill": null,
        "source": {"kind":"manual_seed", "sourceRef":seed.seed_ref, "bucketRank":null, "fallbackFrom":null,
            "metrics": {"angle":seed.angle, "referenceUrl":seed.reference_url, "note":seed.note,
                        "priorityWeek":week, "createdByName":seed.created_by_name, "createdAt":seed.created_at}}
    });
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
         (decision_ref, request_ref, domain_ref, source_kind, source_ref, week, result, pick_status,
          matched_rule, policy_version, actor_type, actor_member_ref, creation_idea_ref, rank_position, why_facts)
         VALUES (gen_random_uuid(), gen_random_uuid(), $1, 'manual_seed', $2, $3::date, 'picked',
                 'awaiting_claim', $4, $5, 'human', $6, $7, $8, $9)",
    )
    .bind(domain)
    .bind(seed.seed_ref)
    .bind(week)
    .bind(rule)
    .bind(policy)
    .bind(member)
    .bind(idea)
    .bind(rank)
    .bind(facts)
    .execute(&mut **tx)
    .await?;
    Ok((seed, placement))
}
