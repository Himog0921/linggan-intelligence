//! A3's once-per-Shanghai-week selection transaction and readiness receipt, generalized to
//! multi-source bucketed allocation (own_hit, external_hit, comment_problem, manual_seed).
pub(super) mod manual;
pub(super) mod protection;
mod readiness;
#[cfg(test)]
mod tests;

use super::{
    outcome::evaluate_weekly_protection,
    topic_pool::{BucketCounts, SourceKind, TopicPoolPolicy, active_domains},
};
use crate::{
    automation_readiness::{Signal, SignalState, record_transitions_in_period},
    comment_study_source::ADHD_DOMAIN_REF,
    content_workbench::{CreateRequest, WorkDocument, WorkbenchError, create_work_as_in},
};
use linggan_storage_postgres::Database;
use protection::{AutoProtection, NotEvaluable};
use readiness::{DeferredAttempt, DeferredReason, SelectionClock};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{FromRow, Postgres, Row, Transaction, postgres::PgRow};
use std::time::Duration;
use uuid::Uuid;

pub(super) const POLICY_VERSION: &str = "opportunity-v2-a3.v2";
pub(super) const MIN_EXPLORATION: i32 = 8;
#[cfg(test)]
pub(super) const COOLDOWN_WEEKS: i32 = 4;
const RECENTLY_DONE_COOLDOWN_WEEKS: i32 = 8;
const SNAPSHOT_MAX_AGE_MINUTES: i32 = 90;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BucketSummary {
    pub policy_version_no: i32,
    pub targets: BucketCounts,
    pub direct_picked: BucketCounts,
    pub fallback_picked: BucketCounts,
    pub manual_picked: usize,
    pub shortfalls: BucketCounts,
    pub available: BucketCounts,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Report {
    pub(super) week: String,
    pub(super) snapshot_ref: Uuid,
    pub(super) eligible: usize,
    pub(super) picked: usize,
    pub(super) queued: usize,
    pub(super) ineligible: usize,
    pub(super) unknown_readouts: usize,
    pub(super) protection: AutoProtection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) bucket_summary: Option<BucketSummary>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Selection {
    Deferred(DeferredAttempt),
    Existing(Report),
    Selected(Report),
}

#[derive(Debug, thiserror::Error)]
pub enum SelectionError {
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Creation(#[from] WorkbenchError),
    #[error(transparent)]
    Receipt(#[from] serde_json::Error),
    #[error(transparent)]
    Domain(#[from] uuid::Error),
    #[error("weekly selection timed out")]
    TimedOut,
}

/// Run weekly selection once for a single domain using its current active policy.
/// Returns `Ok(true)` when a new weekly selection was committed or already existed,
/// and `Ok(false)` when deferred (for example, awaiting fresh inputs).
pub async fn select_week_for_domain(
    database: &Database,
    domain: Uuid,
) -> Result<bool, SelectionError> {
    match select_week_with_policy(database, domain, None, None).await? {
        Selection::Selected(_) | Selection::Existing(_) => Ok(true),
        Selection::Deferred(_) => Ok(false),
    }
}

/// Run bounded weekly selection for all active domains.
/// ADHD runs first with its own timeout budget and full readiness reporting;
/// additional active domains run independently afterwards without starving or aborting ADHD.
pub(crate) async fn tick_weekly_selection(database: &Database, timeout: Duration) {
    let Ok(primary_domain) = ADHD_DOMAIN_REF.parse::<Uuid>() else {
        return;
    };
    let primary_outcome = tokio::time::timeout(
        Duration::from_secs(5) + timeout,
        run_selection_attempt(database, primary_domain, None, timeout),
    )
    .await;
    if !matches!(primary_outcome, Ok(Ok(()))) && readiness::admit_deferred_log() {
        eprintln!("opportunity v2 weekly selection failed or timed out");
    }
    let Ok(domains) = active_domains(database).await else {
        return;
    };
    for domain in domains {
        if domain != primary_domain {
            run_secondary_domain_selection(database, domain, timeout).await;
        }
    }
}

async fn run_secondary_domain_selection(database: &Database, domain: Uuid, timeout: Duration) {
    let selection =
        tokio::time::timeout(timeout, select_week_with_policy(database, domain, None, None)).await;
    match selection {
        Ok(Ok(Selection::Selected(report))) => {
            if let Ok(encoded) = serde_json::to_string(&report) {
                eprintln!("opportunity v2 weekly selection (domain={domain}): {encoded}");
            }
            if matches!(report.protection, AutoProtection::Triggered { .. })
                && let Ok(mut tx) = database.pool().begin().await
            {
                let episode_key = format!("{domain}:{}", report.week);
                let written = record_transitions_in_period(
                    &mut tx,
                    &[Signal {
                        key: "opportunity_v2_secondary_auto_protection",
                        stage: "opportunity_weekly_selection",
                        state: SignalState::Alert,
                        summary: "次领域选题池自动保护触发，当前维持最低探索份额".into(),
                        evidence: json!({
                            "episodeKey": episode_key,
                            "domainRef": domain,
                            "week": report.week,
                            "protection": report.protection
                        }),
                        since: None,
                    }],
                    "opportunity_v2_weekly_selection",
                    Some("episodeKey"),
                )
                .await;
                if written.is_ok() {
                    let _ = tx.commit().await;
                }
            }
        }
        Ok(Ok(Selection::Existing(_) | Selection::Deferred(_))) => {}
        Ok(Err(error)) => {
            eprintln!("opportunity v2 weekly selection failed (domain={domain}): {error}");
        }
        Err(_) => {
            eprintln!("opportunity v2 weekly selection timed out (domain={domain})");
        }
    }
}

async fn run_selection_attempt(
    database: &Database,
    domain: Uuid,
    at: Option<&str>,
    timeout: Duration,
) -> Result<(), SelectionError> {
    let selection =
        tokio::time::timeout(timeout, select_week_with_policy(database, domain, at, None)).await;
    let result = match selection {
        Ok(Ok(result)) => result,
        failure => {
            let (reason, error) = match failure {
                Ok(Err(error)) => (DeferredReason::SelectionFailed, error),
                _ => (DeferredReason::SelectionTimedOut, SelectionError::TimedOut),
            };
            if report_failed_attempt(database, domain, at, reason)
                .await
                .is_err()
                && readiness::admit_deferred_log()
            {
                eprintln!(
                    "opportunity v2 weekly selection: readiness record unavailable ({reason:?})"
                );
            }
            return Err(error);
        }
    };
    let report = match result {
        Selection::Deferred(attempt) => {
            readiness::record_attempt(database, domain, &attempt).await?;
            return Ok(());
        }
        Selection::Existing(report) => report,
        Selection::Selected(report) => {
            eprintln!(
                "opportunity v2 weekly selection: {}",
                serde_json::to_string(&report)?
            );
            report
        }
    };
    let (state, summary) = match report.protection {
        AutoProtection::NotEvaluable {
            reason: NotEvaluable::NoPublishedData,
        } => (SignalState::Unknown, "缺少可判断的发布数据"),
        AutoProtection::NotEvaluable {
            reason: NotEvaluable::BelowMinPublished,
        } => (SignalState::Unknown, "累计发布量尚未达到熔断门槛"),
        AutoProtection::WaitingForSecondWeek => (SignalState::Warn, "等待第二周评估"),
        AutoProtection::NotTriggered => (SignalState::Ok, "自动保护未触发"),
        AutoProtection::Triggered { .. } => (
            SignalState::Alert,
            "机会卡自动保护触发，当前维持最低探索份额",
        ),
    };
    readiness::record_completed(database, &report.week).await?;
    let mut tx = database.pool().begin().await?;
    record_transitions_in_period(
        &mut tx,
        &[Signal {
            key: "opportunity_v2_auto_protection",
            stage: "opportunity_weekly_selection",
            state,
            summary: summary.into(),
            evidence: json!({"week":report.week,"protection":report.protection}),
            since: None,
        }],
        "opportunity_v2_weekly_selection",
        Some("week"),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

async fn report_failed_attempt(
    db: &Database,
    domain: Uuid,
    at: Option<&str>,
    reason: DeferredReason,
) -> Result<(), sqlx::Error> {
    let mut tx = db.pool().begin().await?;
    let clock = SelectionClock::read(&mut tx, at).await?;
    tx.commit().await?;
    if let Selection::Deferred(attempt) = clock.defer(reason) {
        readiness::record_attempt(db, domain, &attempt).await?;
    }
    Ok(())
}

async fn lock_week(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("opportunity_v2_week:{domain}:{week}"))
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn week_receipt(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT report FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date",
    )
    .bind(domain)
    .bind(week)
    .fetch_optional(&mut **tx)
    .await
}

#[cfg(test)]
async fn select_week(
    db: &Database,
    domain: Uuid,
    at: Option<&str>,
    quota: i32,
) -> Result<Selection, SelectionError> {
    select_week_with_policy(db, domain, at, Some(quota)).await
}

async fn check_inputs_ready(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    clock: &SelectionClock,
    policy: &TopicPoolPolicy,
    comment_candidates: &[Candidate],
    pool_candidates: &[PoolCandidate],
) -> Result<Option<DeferredReason>, sqlx::Error> {
    if comment_candidates.is_empty() {
        let diag = readiness::diagnose_snapshot(tx, domain, clock).await?;
        let defer_for_comment = matches!(
            diag,
            DeferredReason::ProjectionPending
                | DeferredReason::SnapshotStale
                | DeferredReason::SourceChanged
        );
        if defer_for_comment || pool_candidates.is_empty() {
            return Ok(Some(diag));
        }
    }
    if let Some(pool_reason) = readiness::diagnose_pool_snapshot(tx, domain, clock, policy).await? {
        return Ok(Some(pool_reason));
    }
    if comment_candidates
        .iter()
        .any(|card| card.has_live_voice && card.rank_position.is_none())
        || pool_candidates
            .iter()
            .any(|card| card.eligible && card.bucket_rank.is_none())
    {
        return Ok(Some(DeferredReason::InvalidRank));
    }
    Ok(None)
}

async fn resolve_protection_and_quota(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
    policy: &TopicPoolPolicy,
    quota_override: Option<i32>,
) -> Result<(AutoProtection, i32), sqlx::Error> {
    let protection =
        evaluate_weekly_protection(tx, domain, week, as_of, policy.own_hit_min_views).await?;
    let base_quota = quota_override.unwrap_or(policy.weekly_quota).max(0);
    let quota =
        if quota_override.is_none() && matches!(protection, AutoProtection::Triggered { .. }) {
            base_quota.min(MIN_EXPLORATION)
        } else {
            base_quota
        };
    Ok((protection, quota))
}

pub(super) async fn select_week_with_policy(
    db: &Database,
    domain: Uuid,
    at: Option<&str>,
    quota_override: Option<i32>,
) -> Result<Selection, SelectionError> {
    let mut tx = db.pool().begin().await?;
    let original = SelectionClock::read(&mut tx, at).await?;
    let week = &original.week;
    lock_week(&mut tx, domain, week).await?;
    if let Some(report) = week_receipt(&mut tx, domain, week).await? {
        tx.commit().await?;
        return Ok(Selection::Existing(serde_json::from_value(report)?));
    }

    let clock = SelectionClock::read(&mut tx, at).await?;
    if *week != clock.week {
        return Ok(clock.defer(DeferredReason::WeekChanged));
    }

    let policy = TopicPoolPolicy::load_in(&mut tx, domain).await?;
    let (protection, quota) =
        resolve_protection_and_quota(&mut tx, domain, week, &clock.as_of, &policy, quota_override)
            .await?;
    let cooldown_days = policy.cooldown_weeks * 7;

    let comment_candidates =
        load_candidates_with_cooldown(&mut tx, domain, week, &clock.as_of, cooldown_days).await?;
    let pool_candidates =
        load_pool_candidates(&mut tx, domain, week, &clock.as_of, cooldown_days).await?;

    if let Some(reason) = check_inputs_ready(
        &mut tx,
        domain,
        &clock,
        &policy,
        &comment_candidates,
        &pool_candidates,
    )
    .await?
    {
        return Ok(clock.defer(reason));
    }

    let Some(snapshot_ref) = comment_candidates
        .first()
        .map(|c| c.snapshot_ref)
        .or_else(|| pool_candidates.first().map(|c| c.snapshot_ref))
    else {
        return Ok(clock.defer(DeferredReason::CandidatesEmpty));
    };

    let all_candidates = merge_candidates(&comment_candidates, &pool_candidates);
    let has_comment_validation = !comment_candidates.is_empty();
    let has_pool_generation: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM linggan_topic_pool_candidate_generation WHERE domain_ref=$1)",
    )
    .bind(domain)
    .fetch_one(&mut *tx)
    .await?;

    let report = persist_choices(
        &mut tx,
        domain,
        clock.week.clone(),
        &clock.as_of,
        quota,
        snapshot_ref,
        &policy,
        protection,
        &all_candidates,
    )
    .await?;

    // Readiness takes the same barrier while confirming the week has no committed result.
    readiness::lock_receipt_boundary(&mut tx, domain, week).await?;
    if !freeze_selection_inputs(&mut tx, domain, has_comment_validation, has_pool_generation).await?
    {
        tx.rollback().await?;
        return Ok(clock.defer(DeferredReason::InputsBusy));
    }
    let checked = SelectionClock::read(&mut tx, at).await?;
    let changed = inputs_changed_at_commit(
        &mut tx,
        domain,
        &checked,
        &report.week,
        &policy,
        (protection, quota),
        quota_override,
        &comment_candidates,
        &pool_candidates,
    )
    .await?;
    if let Some(reason) = changed {
        tx.rollback().await?;
        return Ok(checked.defer(reason));
    }
    tx.commit().await?;
    Ok(Selection::Selected(report))
}

#[allow(clippy::too_many_arguments)]
async fn inputs_changed_at_commit(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    checked: &SelectionClock,
    week: &str,
    policy: &TopicPoolPolicy,
    expected_protection_quota: (AutoProtection, i32),
    quota_override: Option<i32>,
    comment_candidates: &[Candidate],
    pool_candidates: &[PoolCandidate],
) -> Result<Option<DeferredReason>, SelectionError> {
    if checked.week != week {
        return Ok(Some(DeferredReason::WeekChanged));
    }
    let cooldown_days = policy.cooldown_weeks * 7;
    let changed = TopicPoolPolicy::load_in(tx, domain).await? != *policy
        || resolve_protection_and_quota(tx, domain, week, &checked.as_of, policy, quota_override)
            .await?
            != expected_protection_quota
        || load_candidates_with_cooldown(tx, domain, week, &checked.as_of, cooldown_days).await?
            != comment_candidates
        || load_pool_candidates(tx, domain, week, &checked.as_of, cooldown_days).await?
            != pool_candidates;
    Ok(changed.then_some(DeferredReason::InputsChanged))
}

/// Keep A2 and source writers free during selection. Hold these locks only over
/// the final recheck and commit. Under contention the scheduler tries again.
async fn freeze_selection_inputs(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    require_comment_validation: bool,
    require_pool_generation: bool,
) -> Result<bool, sqlx::Error> {
    let locked = async {
        // A correction, undo, or policy update can change eligibility or quotas.
        // Fence both domain locks through the final recheck and commit.
        if !sqlx::query_scalar::<_, bool>(
            "SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))",
        )
        .bind(super::v2_commands::domain_lock_key(domain))
        .fetch_one(&mut **tx)
        .await?
        {
            return Ok(false);
        }
        if !sqlx::query_scalar::<_, bool>(
            "SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))",
        )
        .bind(format!("topic_pool_policy:{domain}"))
        .fetch_one(&mut **tx)
        .await?
        {
            return Ok(false);
        }
        if require_comment_validation {
            let validation = sqlx::query_scalar::<_, Uuid>(
                "SELECT domain_ref FROM linggan_opportunity_v2_snapshot_validation
                 WHERE domain_ref=$1 FOR SHARE NOWAIT",
            )
            .bind(domain)
            .fetch_optional(&mut **tx)
            .await?;
            if validation.is_none() {
                return Ok(false);
            }
        }
        if require_pool_generation {
            let generation = sqlx::query_scalar::<_, Uuid>(
                "SELECT domain_ref FROM linggan_topic_pool_candidate_generation
                 WHERE domain_ref=$1 FOR SHARE NOWAIT",
            )
            .bind(domain)
            .fetch_optional(&mut **tx)
            .await?;
            if generation.is_none() {
                return Ok(false);
            }
        }
        // Fence explicit withdrawals, revocations, retirements, and research changes through commit.
        // Hot observation tables are read at the final recheck using ordinary MVCC, without a writer lock.
        sqlx::query(
            "LOCK TABLE linggan_material_comment_restriction,
                        linggan_comment_problem_definition,
                        linggan_comment_problem_membership,
                        linggan_comment_problem_redirect,
                        linggan_comment_problem_redirect_revocation,
                        linggan_comment_research_result,
                        linggan_ops_account,
                        linggan_ops_publication,
                        collection_material_retirement,
                        linggan_topic_pool_manual_seed_withdrawal IN SHARE MODE NOWAIT",
        )
        .execute(&mut **tx)
        .await?;
        Ok(true)
    }
    .await;
    match locked {
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("55P03") => Ok(false),
        result => result,
    }
}

#[derive(PartialEq, Eq)]
struct Candidate {
    problem_ref: Uuid,
    snapshot_ref: Uuid,
    rank_position: Option<i32>,
    total: Option<i64>,
    recent_new: Option<i64>,
    works: Option<i64>,
    ineligible_until: Option<String>,
    has_live_voice: bool,
    gap: Value,
}

impl FromRow<'_, PgRow> for Candidate {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            problem_ref: row.try_get("problem_ref")?,
            snapshot_ref: row.try_get("snapshot_ref")?,
            rank_position: row.try_get("rank_position")?,
            total: row.try_get("total")?,
            recent_new: row.try_get("recent_new")?,
            works: row.try_get("works")?,
            ineligible_until: row.try_get("ineligible_until")?,
            has_live_voice: row.try_get("has_live_voice")?,
            gap: row.try_get("gap")?,
        })
    }
}

#[derive(PartialEq, Eq)]
struct PoolCandidate {
    source_kind: SourceKind,
    source_ref: Uuid,
    snapshot_ref: Uuid,
    bucket_rank: Option<i32>,
    eligible: bool,
    ineligible_reason: Option<String>,
    ineligible_until: Option<String>,
    metrics: Value,
}

impl FromRow<'_, PgRow> for PoolCandidate {
    fn from_row(row: &PgRow) -> Result<Self, sqlx::Error> {
        let kind_str: String = row.try_get("source_kind")?;
        let source_kind = SourceKind::parse(&kind_str).ok_or_else(|| {
            sqlx::Error::Decode(format!("unknown topic pool source_kind: {kind_str}").into())
        })?;
        Ok(Self {
            source_kind,
            source_ref: row.try_get("source_ref")?,
            snapshot_ref: row.try_get("snapshot_ref")?,
            bucket_rank: row.try_get("bucket_rank")?,
            eligible: row.try_get("eligible")?,
            ineligible_reason: row.try_get("ineligible_reason")?,
            ineligible_until: row.try_get("ineligible_until")?,
            metrics: row.try_get("metrics")?,
        })
    }
}

#[cfg(test)]
async fn load_candidates(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
) -> Result<Vec<Candidate>, sqlx::Error> {
    load_candidates_with_cooldown(tx, domain, week, as_of, COOLDOWN_WEEKS * 7).await
}

async fn load_candidates_with_cooldown(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
    cooldown_days: i32,
) -> Result<Vec<Candidate>, sqlx::Error> {
    sqlx::query_as(include_str!("weekly_selection/candidates.sql"))
        .bind(domain)
        .bind(week)
        .bind(as_of)
        .bind(cooldown_days)
        .bind(SNAPSHOT_MAX_AGE_MINUTES)
        .bind(RECENTLY_DONE_COOLDOWN_WEEKS * 7)
        .fetch_all(&mut **tx)
        .await
}

async fn load_pool_candidates(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
    cooldown_days: i32,
) -> Result<Vec<PoolCandidate>, sqlx::Error> {
    sqlx::query_as(include_str!("weekly_selection/pool_candidates.sql"))
        .bind(domain)
        .bind(week)
        .bind(as_of)
        .bind(cooldown_days)
        .bind(SNAPSHOT_MAX_AGE_MINUTES)
        .bind(RECENTLY_DONE_COOLDOWN_WEEKS * 7)
        .fetch_all(&mut **tx)
        .await
}

#[derive(Clone)]
struct UnifiedCandidate {
    source_kind: SourceKind,
    source_ref: Uuid,
    problem_ref: Option<Uuid>,
    bucket_rank: Option<i32>,
    eligible: bool,
    ineligible_reason: Option<String>,
    ineligible_until: Option<String>,
    total: Option<i64>,
    recent_new: Option<i64>,
    works: Option<i64>,
    gap: Value,
    source_metrics: Value,
    unknown_readout: bool,
}

fn merge_candidates(comment: &[Candidate], pool: &[PoolCandidate]) -> Vec<UnifiedCandidate> {
    let mut out = Vec::with_capacity(comment.len() + pool.len());
    for p in pool {
        let gap = match p.source_kind {
            SourceKind::OwnHit => json!({
                "kind": "own_hit_reusable",
                "externalCount": null,
                "externalTopLikes": null,
                "ownCount": null,
                "ownTopReads": p.metrics.get("views").cloned().unwrap_or(Value::Null),
            }),
            SourceKind::ExternalHit => json!({
                "kind": "external_hit_adaptable",
                "externalCount": null,
                "externalTopLikes": p.metrics.get("likes").cloned().unwrap_or(Value::Null),
                "ownCount": null,
                "ownTopReads": null,
            }),
            SourceKind::ManualSeed | SourceKind::CommentProblem => json!({
                "kind": null,
                "externalCount": null,
                "externalTopLikes": null,
                "ownCount": null,
                "ownTopReads": null,
            }),
        };
        out.push(UnifiedCandidate {
            source_kind: p.source_kind,
            source_ref: p.source_ref,
            problem_ref: None,
            bucket_rank: p.bucket_rank,
            eligible: p.eligible,
            ineligible_reason: p.ineligible_reason.clone(),
            ineligible_until: p.ineligible_until.clone(),
            total: None,
            recent_new: None,
            works: None,
            gap,
            source_metrics: p.metrics.clone(),
            unknown_readout: false,
        });
    }
    for c in comment {
        out.push(UnifiedCandidate {
            source_kind: SourceKind::CommentProblem,
            source_ref: c.problem_ref,
            problem_ref: Some(c.problem_ref),
            bucket_rank: c.rank_position,
            eligible: c.has_live_voice,
            ineligible_reason: (!c.has_live_voice).then(|| "no_live_voice".to_string()),
            ineligible_until: c.ineligible_until.clone(),
            total: c.total,
            recent_new: c.recent_new,
            works: c.works,
            gap: c.gap.clone(),
            source_metrics: json!({
                "total": c.total,
                "recentNew": c.recent_new,
                "works": c.works,
                "kind": c.gap.get("kind").cloned().unwrap_or(Value::Null),
            }),
            unknown_readout: c.total.is_none() || c.recent_new.is_none() || c.works.is_none(),
        });
    }
    out
}

struct PlannedChoice {
    candidate_idx: usize,
    result: &'static str,
    matched_rule: &'static str,
    reason: Option<String>,
    until: Option<String>,
    fallback_from: Option<SourceKind>,
    global_rank: Option<i32>,
    eligible_position: Option<usize>,
}

struct PartitionedCandidates {
    manual: Vec<usize>,
    buckets: [Vec<usize>; 3],
    ineligible: Vec<PlannedChoice>,
}

fn partition_candidates(candidates: &[UnifiedCandidate]) -> PartitionedCandidates {
    let mut out = PartitionedCandidates {
        manual: Vec::new(),
        buckets: [Vec::new(), Vec::new(), Vec::new()],
        ineligible: Vec::new(),
    };
    for (idx, c) in candidates.iter().enumerate() {
        if !c.eligible {
            let matched_rule = match c.ineligible_reason.as_deref() {
                Some("below_threshold") => "below_threshold",
                Some("no_readable_material") => "no_readable_material",
                _ => "no_live_voice",
            };
            out.ineligible.push(PlannedChoice {
                candidate_idx: idx,
                result: "ineligible",
                matched_rule,
                reason: c
                    .ineligible_reason
                    .clone()
                    .or_else(|| Some("no_live_voice".into())),
                until: None,
                fallback_from: None,
                global_rank: c.bucket_rank,
                eligible_position: None,
            });
        } else if let Some(until) = &c.ineligible_until {
            out.ineligible.push(PlannedChoice {
                candidate_idx: idx,
                result: "cooling_down",
                matched_rule: "cooling_down",
                reason: Some("cooling_down".into()),
                until: Some(until.clone()),
                fallback_from: None,
                global_rank: c.bucket_rank,
                eligible_position: None,
            });
        } else {
            match c.source_kind {
                SourceKind::ManualSeed => out.manual.push(idx),
                SourceKind::OwnHit => out.buckets[0].push(idx),
                SourceKind::ExternalHit => out.buckets[1].push(idx),
                SourceKind::CommentProblem => out.buckets[2].push(idx),
            }
        }
    }
    out
}

const fn bucket_slot(kind: SourceKind) -> usize {
    match kind {
        SourceKind::OwnHit => 0,
        SourceKind::ExternalHit => 1,
        SourceKind::CommentProblem => 2,
        SourceKind::ManualSeed => 0,
    }
}

fn compare_candidates(candidates: &[UnifiedCandidate], a: usize, b: usize) -> std::cmp::Ordering {
    let ca = &candidates[a];
    let cb = &candidates[b];
    ca.source_kind
        .rank_group()
        .cmp(&cb.source_kind.rank_group())
        .then_with(|| ca.bucket_rank.cmp(&cb.bucket_rank))
        .then_with(|| ca.source_ref.cmp(&cb.source_ref))
}

fn build_planned_choices(
    candidates: &[UnifiedCandidate],
    picked: Vec<(usize, Option<SourceKind>)>,
    queued: Vec<usize>,
    ineligible: Vec<PlannedChoice>,
) -> Vec<PlannedChoice> {
    let mut planned = Vec::with_capacity(candidates.len());
    for (pos, (idx, fallback_from)) in picked.into_iter().enumerate() {
        let rank = i32::try_from(pos + 1).expect("picked count fits i32");
        let matched_rule = if candidates[idx].source_kind == SourceKind::ManualSeed {
            "manual_seed_priority"
        } else if fallback_from.is_some() {
            "bucket_shortfall_fallback"
        } else {
            "eligible_rank_within_quota"
        };
        planned.push(PlannedChoice {
            candidate_idx: idx,
            result: "picked",
            matched_rule,
            reason: None,
            until: None,
            fallback_from,
            global_rank: Some(rank),
            eligible_position: Some(pos + 1),
        });
    }
    let picked_len = planned.len();
    for (qpos, idx) in queued.into_iter().enumerate() {
        let pos = picked_len + qpos + 1;
        planned.push(PlannedChoice {
            candidate_idx: idx,
            result: "queued",
            matched_rule: "eligible_rank_over_quota",
            reason: None,
            until: None,
            fallback_from: None,
            global_rank: Some(i32::try_from(pos).expect("queued count fits i32")),
            eligible_position: Some(pos),
        });
    }
    planned.extend(ineligible);
    planned
}

fn plan_bucketed_selection(
    candidates: &[UnifiedCandidate],
    policy: &TopicPoolPolicy,
    quota: usize,
) -> (Vec<PlannedChoice>, BucketSummary) {
    let parts = partition_candidates(candidates);
    let available = BucketCounts {
        own_hit: parts.buckets[0].len(),
        external_hit: parts.buckets[1].len(),
        comment_problem: parts.buckets[2].len(),
    };

    let manual_take = parts.manual.len().min(quota);
    let mut picked: Vec<(usize, Option<SourceKind>)> =
        parts.manual[..manual_take].iter().map(|&i| (i, None)).collect();
    let targets = policy.bucket_targets(quota.saturating_sub(manual_take));
    let mut cursors = [0usize; 3];
    let mut direct_picked = BucketCounts::default();
    let mut initial_shortfalls = [0usize; 3];

    for kind in [
        SourceKind::OwnHit,
        SourceKind::ExternalHit,
        SourceKind::CommentProblem,
    ] {
        let slot = bucket_slot(kind);
        let target = targets.get(kind);
        let take = target.min(parts.buckets[slot].len());
        picked.extend(parts.buckets[slot][..take].iter().map(|&i| (i, None)));
        cursors[slot] = take;
        direct_picked.set(kind, take);
        initial_shortfalls[slot] = target.saturating_sub(take);
    }

    let mut fallback_picked = BucketCounts::default();
    let mut shortfalls = BucketCounts::default();
    for kind in [
        SourceKind::OwnHit,
        SourceKind::ExternalHit,
        SourceKind::CommentProblem,
    ] {
        let mut need = initial_shortfalls[bucket_slot(kind)];
        for donor in policy.fallback_order {
            if need == 0 || donor == kind {
                continue;
            }
            let dslot = bucket_slot(donor);
            let take = need.min(parts.buckets[dslot].len().saturating_sub(cursors[dslot]));
            for &idx in &parts.buckets[dslot][cursors[dslot]..cursors[dslot] + take] {
                picked.push((idx, Some(kind)));
                fallback_picked.inc(donor);
            }
            cursors[dslot] += take;
            need -= take;
        }
        shortfalls.set(kind, need);
    }

    picked.sort_by(|a, b| compare_candidates(candidates, a.0, b.0));
    let mut queued: Vec<usize> = parts.manual[manual_take..].to_vec();
    for (bucket, cursor) in parts.buckets.iter().zip(cursors) {
        queued.extend_from_slice(&bucket[cursor..]);
    }
    queued.sort_by(|&a, &b| compare_candidates(candidates, a, b));

    let planned = build_planned_choices(candidates, picked, queued, parts.ineligible);
    let summary = BucketSummary {
        policy_version_no: policy.version,
        targets,
        direct_picked,
        fallback_picked,
        manual_picked: manual_take,
        shortfalls,
        available,
    };
    (planned, summary)
}

#[allow(clippy::too_many_arguments)]
async fn persist_choices(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: String,
    as_of: &str,
    quota: i32,
    snapshot_ref: Uuid,
    policy: &TopicPoolPolicy,
    protection: AutoProtection,
    candidates: &[UnifiedCandidate],
) -> Result<Report, SelectionError> {
    let (planned, bucket_summary) =
        plan_bucketed_selection(candidates, policy, usize::try_from(quota).unwrap_or(0));

    let mut report = Report {
        week,
        snapshot_ref,
        eligible: 0,
        picked: 0,
        queued: 0,
        ineligible: 0,
        unknown_readouts: candidates.iter().filter(|c| c.unknown_readout).count(),
        protection,
        bucket_summary: Some(bucket_summary),
    };

    for choice in &planned {
        let candidate = &candidates[choice.candidate_idx];
        record_choice(tx, domain, &report, candidate, choice, quota, as_of).await?;
        match choice.result {
            "picked" => report.picked += 1,
            "queued" => report.queued += 1,
            _ => report.ineligible += 1,
        }
    }
    report.eligible = report.picked + report.queued;
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_selection_week
         (domain_ref, week, snapshot_ref, policy_version, quota, picked_at, report)
         VALUES ($1,$2::date,$3,$4,$5,$6::timestamptz,$7)",
    )
    .bind(domain)
    .bind(&report.week)
    .bind(snapshot_ref)
    .bind(POLICY_VERSION)
    .bind(quota)
    .bind(as_of)
    .bind(serde_json::to_value(&report)?)
    .execute(&mut **tx)
    .await?;
    Ok(report)
}

async fn record_choice(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    report: &Report,
    row: &UnifiedCandidate,
    choice: &PlannedChoice,
    quota: i32,
    as_of: &str,
) -> Result<(), SelectionError> {
    let rank = choice.global_rank;
    let picked = choice.result == "picked";
    let idea = if let (true, Some(rank)) = (picked, rank) {
        // The label may be revocable evidence. A5 resolves it dynamically at read time.
        let name = format!("机会卡 {} · 第 {} 名", report.week, rank);
        Some(create_idea(tx, domain, name).await?)
    } else {
        None
    };
    let angles_pending = row.source_kind == SourceKind::CommentProblem;
    let why = rank.map(|position| {
        json!({
            "demand": { "recentNew": row.recent_new, "total": row.total },
            "gap": row.gap,
            "feasible": { "validAngles": null, "anglesPending": angles_pending, "draft": "not_generated" },
            "rank": { "position": position, "quota": quota, "inQueue": choice.result == "queued" },
            "backfill": null,
            "source": {
                "kind": row.source_kind.as_str(),
                "sourceRef": row.source_ref.to_string(),
                "bucketRank": row.bucket_rank,
                "fallbackFrom": choice.fallback_from.map(SourceKind::as_str),
                "metrics": row.source_metrics,
            }
        })
    });
    let note = json!({
        "snapshotRef": report.snapshot_ref,
        "angles": "未接入",
        "guardrail": "未接入",
        "hitHandoff": "未接入",
        "eligiblePosition": choice.eligible_position,
        "sourceKind": row.source_kind.as_str(),
        "fallbackFrom": choice.fallback_from.map(SourceKind::as_str),
    })
    .to_string();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
         (decision_ref,request_ref,domain_ref,problem_ref,source_kind,source_ref,week,decided_at,
          result,pick_status,matched_rule,policy_version,actor_type,creation_idea_ref,
          ineligible_reason,ineligible_until,note,rank_position,works,why_facts)
         VALUES (gen_random_uuid(),$1,$2,$3,$4,$5,$6::date,$7::timestamptz,$8,$9,$10,$11,'system',
                 $12,$13,$14::date,$15,$16,$17,$18)",
    )
    .bind(Uuid::new_v4())
    .bind(domain)
    .bind(row.problem_ref)
    .bind(row.source_kind.as_str())
    .bind(row.source_ref)
    .bind(&report.week)
    .bind(as_of)
    .bind(choice.result)
    .bind(picked.then_some("awaiting_claim"))
    .bind(choice.matched_rule)
    .bind(POLICY_VERSION)
    .bind(idea)
    .bind(choice.reason.as_deref())
    .bind(choice.until.as_deref())
    .bind(note)
    .bind(rank)
    .bind(row.works)
    .bind(why)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn create_idea(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    name: String,
) -> Result<Uuid, WorkbenchError> {
    let idea_ref = Uuid::new_v4();
    create_work_as_in(
        tx,
        &CreateRequest {
            request_id: Uuid::new_v4(),
            domain_ref: domain,
            document: WorkDocument {
                idea_ref: Some(idea_ref),
                idea_name: Some(name),
                ..WorkDocument::default()
            },
        },
        None,
    )
    .await?;
    Ok(idea_ref)
}
