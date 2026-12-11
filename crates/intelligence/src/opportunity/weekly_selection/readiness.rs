use super::{SNAPSHOT_MAX_AGE_MINUTES, Selection, week_receipt};
use crate::automation_readiness::{Signal, SignalState, record_transitions_in_period};
use linggan_storage_postgres::Database;
use serde::Serialize;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use uuid::Uuid;

const ALERT_HOUR_SHANGHAI: i32 = 12;
const LOG_INTERVAL: Duration = Duration::from_secs(15 * 60);
const KEY: &str = "opportunity_v2_weekly_selection";
static LAST_DEFERRED_LOG: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum DeferredReason {
    SnapshotMissing,
    ProjectionPending,
    SnapshotStale,
    SourceChanged,
    CandidatesEmpty,
    InvalidRank,
    InputsBusy,
    InputsChanged,
    WeekChanged,
    SelectionFailed,
    SelectionTimedOut,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::opportunity) struct DeferredAttempt {
    pub(super) week: String,
    pub(super) overdue: bool,
    pub(super) reason: DeferredReason,
}

pub(super) struct SelectionClock {
    pub(super) week: String,
    pub(super) as_of: String,
    overdue: bool,
}

impl SelectionClock {
    pub(super) async fn read(
        tx: &mut Transaction<'_, Postgres>,
        at: Option<&str>,
    ) -> Result<Self, sqlx::Error> {
        let (week, as_of, overdue) = sqlx::query_as(
            "SELECT to_char(date_trunc('week', local.at), 'YYYY-MM-DD'), clock.at::text,
                    local.at >= date_trunc('week', local.at) + make_interval(hours => $2)
             FROM (SELECT coalesce($1::timestamptz, clock_timestamp()) AS at) clock
             CROSS JOIN LATERAL (SELECT clock.at AT TIME ZONE 'Asia/Shanghai' AS at) local",
        )
        .bind(at)
        .bind(ALERT_HOUR_SHANGHAI)
        .fetch_one(&mut **tx)
        .await?;
        Ok(Self {
            week,
            as_of,
            overdue,
        })
    }

    pub(super) fn defer(self, reason: DeferredReason) -> Selection {
        Selection::Deferred(DeferredAttempt {
            week: self.week,
            overdue: self.overdue,
            reason,
        })
    }
}

pub(super) async fn diagnose_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    clock: &SelectionClock,
) -> Result<DeferredReason, sqlx::Error> {
    let status: Option<(bool, bool, bool)> = sqlx::query_as(
        "SELECT projection_pending,
                coalesce(verified_at >= ($2::date::timestamp AT TIME ZONE 'Asia/Shanghai')
                    AND verified_at BETWEEN $3::timestamptz - make_interval(mins => $4) AND $3::timestamptz, false),
                source_signature IS NOT DISTINCT FROM linggan_opportunity_v2_source_signature($1)
         FROM linggan_opportunity_v2_snapshot_validation WHERE domain_ref = $1",
    ).bind(domain).bind(&clock.week).bind(&clock.as_of).bind(SNAPSHOT_MAX_AGE_MINUTES)
        .fetch_optional(&mut **tx).await?;
    Ok(match status {
        None => DeferredReason::SnapshotMissing,
        Some((true, _, _)) => DeferredReason::ProjectionPending,
        Some((false, false, _)) => DeferredReason::SnapshotStale,
        Some((false, true, false)) => DeferredReason::SourceChanged,
        Some((false, true, true)) => DeferredReason::CandidatesEmpty,
    })
}

pub(super) async fn diagnose_pool_snapshot(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    clock: &SelectionClock,
    policy: &crate::opportunity::topic_pool::TopicPoolPolicy,
) -> Result<Option<DeferredReason>, sqlx::Error> {
    let fresh: Option<bool> = sqlx::query_scalar(
        "SELECT computed_at >= ($2::date::timestamp AT TIME ZONE 'Asia/Shanghai')
            AND computed_at BETWEEN $3::timestamptz - make_interval(mins => $4) AND $3::timestamptz
         FROM linggan_topic_pool_candidate_generation
         WHERE domain_ref = $1",
    )
    .bind(domain)
    .bind(&clock.week)
    .bind(&clock.as_of)
    .bind(SNAPSHOT_MAX_AGE_MINUTES)
    .fetch_optional(&mut **tx)
    .await?;
    match fresh {
        Some(true) => Ok(None),
        Some(false) => Ok(Some(DeferredReason::SnapshotStale)),
        None => {
            let has_non_comment_supply: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM linggan_topic_pool_manual_seed ms
                    WHERE ms.domain_ref = $1
                      AND NOT EXISTS (
                          SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal w
                          WHERE w.seed_ref = ms.seed_ref
                      )
                 ) OR ($2 AND EXISTS (
                    SELECT 1 FROM linggan_ops_publication p
                    LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
                    WHERE coalesce(p.native_business_domain_ref, a.domain_ref) = $1
                      AND p.merged_into_ref IS NULL AND p.missing_since_batch_ref IS NULL
                      AND (p.source_system <> 'linggan_native' OR p.native_record_state = 'active')
                      AND (a.account_ref IS NULL OR a.ledger_state IN ('in_ledger', 'native_active'))
                 )) OR ($3 AND EXISTS (
                    SELECT 1 FROM linggan_material_domain_usage u
                    JOIN linggan_material_content_detail d ON d.content_public_ref = u.content_public_ref
                    WHERE u.domain_ref = $1 AND u.role = 'primary' AND u.use_kind = 'domain_research'
                      AND d.like_count_state = 'KNOWN' AND d.like_count >= $4
                 ))",
            )
            .bind(domain)
            .bind(policy.own_hit_pct > 0)
            .bind(policy.external_hit_pct > 0)
            .bind(policy.external_hit_min_likes)
            .fetch_one(&mut **tx)
            .await?;
            Ok(has_non_comment_supply.then_some(DeferredReason::SnapshotMissing))
        }
    }
}

fn signal(week: &str, state: SignalState, summary: &str, evidence: serde_json::Value) -> Signal {
    Signal {
        key: KEY,
        stage: KEY,
        state,
        summary: summary.into(),
        evidence: json!({"week": week, "attempt": evidence}),
        since: None,
    }
}

pub(super) async fn lock_receipt_boundary(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("opportunity_v2_receipt:{domain}:{week}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

fn completed(week: &str) -> Signal {
    signal(week, SignalState::Ok, "本周机会卡名单已生成", json!(null))
}

pub(super) async fn record_completed(db: &Database, week: &str) -> Result<(), sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    record_transitions_in_period(&mut tx, &[completed(week)], KEY, Some("week")).await?;
    tx.commit().await
}

pub(super) async fn record_attempt(
    db: &Database,
    domain: Uuid,
    attempt: &DeferredAttempt,
) -> Result<(), sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    lock_receipt_boundary(&mut tx, domain, &attempt.week).await?;
    let has_receipt = week_receipt(&mut tx, domain, &attempt.week)
        .await?
        .is_some();
    let state = if attempt.overdue {
        SignalState::Alert
    } else {
        SignalState::Warn
    };
    let signal = if has_receipt {
        completed(&attempt.week)
    } else {
        let summary = if attempt.overdue {
            format!("上海周一中午后尚无本周机会卡名单 ({})", attempt.week)
        } else {
            "本周机会卡选择等待重试".into()
        };
        signal(
            &attempt.week,
            state,
            &summary,
            json!({"reason":attempt.reason}),
        )
    };
    let transitions = record_transitions_in_period(&mut tx, &[signal], KEY, Some("week")).await;
    if !has_receipt
        && (admit_deferred_log() || transitions.as_ref().is_ok_and(|rows| !rows.is_empty()))
    {
        eprintln!(
            "{}",
            json!({
                "event":"opportunity_v2_weekly_selection_deferred",
                "week":attempt.week, "reason":attempt.reason, "state":state
            })
        );
    }
    transitions?;
    tx.commit().await
}

pub(super) fn admit_deferred_log() -> bool {
    let Ok(mut last) = LAST_DEFERRED_LOG.lock() else {
        return false;
    };
    let now = Instant::now();
    if last.is_some_and(|last| now.duration_since(last) < LOG_INTERVAL) {
        return false;
    }
    *last = Some(now);
    true
}
