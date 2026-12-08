//! A3's once-per-Shanghai-week selection transaction and readiness receipt.
pub(super) mod protection;
mod readiness;
#[cfg(test)]
mod tests;

use crate::{
    automation_readiness::{Signal, SignalState, record_transitions},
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
pub(super) const COOLDOWN_WEEKS: i32 = 4;
const RECENTLY_DONE_COOLDOWN_WEEKS: i32 = 8;
const SNAPSHOT_MAX_AGE_MINUTES: i32 = 90;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Report {
    week: String,
    snapshot_ref: Uuid,
    eligible: usize,
    picked: usize,
    queued: usize,
    ineligible: usize,
    unknown_readouts: usize,
    protection: AutoProtection,
}

#[derive(Debug, PartialEq, Eq)]
enum Selection {
    Deferred(DeferredAttempt),
    Existing(Report),
    Selected(Report),
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum SelectionError {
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

/// Run a bounded selection and report its result through the existing readiness channel.
pub(crate) async fn tick_weekly_selection(database: &Database, timeout: Duration) {
    let outcome = tokio::time::timeout(Duration::from_secs(5) + timeout, async {
        let domain = ADHD_DOMAIN_REF.parse::<Uuid>()?;
        run_selection_attempt(database, domain, None, timeout).await
    })
    .await;
    if !matches!(outcome, Ok(Ok(()))) && readiness::admit_deferred_log() {
        eprintln!("opportunity v2 weekly selection failed or timed out");
    }
}

async fn run_selection_attempt(
    database: &Database,
    domain: Uuid,
    at: Option<&str>,
    timeout: Duration,
) -> Result<(), SelectionError> {
    let selection =
        tokio::time::timeout(timeout, select_week(database, domain, at, MIN_EXPLORATION)).await;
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
    record_transitions(
        database,
        &[Signal {
            key: "opportunity_v2_auto_protection",
            stage: "opportunity_weekly_selection",
            state,
            summary: summary.into(),
            evidence: json!({"week":report.week,"protection":report.protection}),
            since: None,
        }],
        "opportunity_v2_weekly_selection",
    )
    .await?;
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

async fn week_receipt(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT report FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date",
    ).bind(domain).bind(week).fetch_optional(&mut **tx).await
}

async fn select_week(
    db: &Database,
    domain: Uuid,
    at: Option<&str>,
    quota: i32,
) -> Result<Selection, SelectionError> {
    let mut tx = db.pool().begin().await?;
    let original = SelectionClock::read(&mut tx, at).await?;
    let week = &original.week;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("opportunity_v2_week:{domain}:{week}"))
        .execute(&mut *tx)
        .await?;
    if let Some(report) = week_receipt(&mut tx, domain, week).await? {
        tx.commit().await?;
        return Ok(Selection::Existing(serde_json::from_value(report)?));
    }

    let clock = SelectionClock::read(&mut tx, at).await?;
    if *week != clock.week {
        return Ok(clock.defer(DeferredReason::WeekChanged));
    }

    let candidates = load_candidates(&mut tx, domain, week, &clock.as_of).await?;
    let Some(first) = candidates.first() else {
        let reason = readiness::diagnose_snapshot(&mut tx, domain, &clock).await?;
        return Ok(clock.defer(reason));
    };
    if candidates
        .iter()
        .any(|card| card.has_live_voice && card.rank_position.is_none())
    {
        return Ok(clock.defer(DeferredReason::InvalidRank));
    }
    let report = persist_choices(
        &mut tx,
        domain,
        clock.week.clone(),
        &clock.as_of,
        quota,
        first.snapshot_ref,
        &candidates,
    )
    .await?;
    // Readiness takes the same barrier while confirming the week has no committed result.
    readiness::lock_receipt_boundary(&mut tx, domain, week).await?;
    if !freeze_selection_inputs(&mut tx, domain).await? {
        tx.rollback().await?;
        return Ok(clock.defer(DeferredReason::InputsBusy));
    }
    let checked = SelectionClock::read(&mut tx, at).await?;
    let changed = if checked.week != report.week {
        Some(DeferredReason::WeekChanged)
    } else if load_candidates(&mut tx, domain, &report.week, &checked.as_of).await? != candidates {
        Some(DeferredReason::InputsChanged)
    } else {
        None
    };
    if let Some(reason) = changed {
        tx.rollback().await?;
        return Ok(checked.defer(reason));
    }
    tx.commit().await?;
    Ok(Selection::Selected(report))
}

/// Keep A2 and source writers free during selection. Hold these locks only over
/// the final recheck and commit. Under contention the scheduler tries again.
async fn freeze_selection_inputs(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<bool, sqlx::Error> {
    let locked = async {
        // A correction or undo can change eligibility. Fence the same domain
        // lock used by the command ledger through the final recheck.
        if !sqlx::query_scalar::<_, bool>(
            "SELECT pg_try_advisory_xact_lock(hashtextextended($1,0))",
        )
        .bind(super::v2_commands::domain_lock_key(domain))
        .fetch_one(&mut **tx)
        .await?
        {
            return Ok(false);
        }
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
        // Fence explicit withdrawals and research changes through commit. Hot observation
        // tables are read at the final recheck using ordinary MVCC, without a writer lock.
        sqlx::query(
            "LOCK TABLE linggan_material_comment_restriction,
                        linggan_comment_problem_definition,
                        linggan_comment_problem_membership,
                        linggan_comment_problem_redirect,
                        linggan_comment_problem_redirect_revocation,
                        linggan_comment_research_result IN SHARE MODE NOWAIT",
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

async fn load_candidates(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
) -> Result<Vec<Candidate>, sqlx::Error> {
    sqlx::query_as(include_str!("weekly_selection/candidates.sql"))
        .bind(domain)
        .bind(week)
        .bind(as_of)
        .bind(COOLDOWN_WEEKS * 7)
        .bind(SNAPSHOT_MAX_AGE_MINUTES)
        .bind(RECENTLY_DONE_COOLDOWN_WEEKS * 7)
        .fetch_all(&mut **tx)
        .await
}

struct Decision<'a> {
    result: &'static str,
    matched_rule: &'static str,
    reason: Option<&'static str>,
    until: Option<&'a str>,
}

fn classify<'a>(has_live: bool, until: Option<&'a str>, quota: i32, picked: usize) -> Decision<'a> {
    if !has_live {
        Decision {
            result: "ineligible",
            matched_rule: "no_live_voice",
            reason: Some("no_live_voice"),
            until: None,
        }
    } else if until.is_some() {
        Decision {
            result: "cooling_down",
            matched_rule: "cooling_down",
            reason: Some("cooling_down"),
            until,
        }
    } else if picked < quota as usize {
        Decision {
            result: "picked",
            matched_rule: "eligible_rank_within_quota",
            reason: None,
            until: None,
        }
    } else {
        Decision {
            result: "queued",
            matched_rule: "eligible_rank_over_quota",
            reason: None,
            until: None,
        }
    }
}

async fn persist_choices(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: String,
    as_of: &str,
    quota: i32,
    snapshot_ref: Uuid,
    candidates: &[Candidate],
) -> Result<Report, SelectionError> {
    // C1 supplies real outcomes later. The durable receipt records that data is unavailable.
    let mut report = Report {
        week,
        snapshot_ref,
        eligible: 0,
        picked: 0,
        queued: 0,
        ineligible: 0,
        unknown_readouts: 0,
        protection: protection::evaluate(None, None),
    };
    for candidate in candidates {
        report.unknown_readouts += usize::from(
            candidate.total.is_none()
                || candidate.recent_new.is_none()
                || candidate.works.is_none(),
        );
        let decision = classify(
            candidate.has_live_voice,
            candidate.ineligible_until.as_deref(),
            quota,
            report.picked,
        );
        record_choice(tx, domain, &report, candidate, &decision, quota, as_of).await?;
        match decision.result {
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
    row: &Candidate,
    decision: &Decision<'_>,
    quota: i32,
    as_of: &str,
) -> Result<(), SelectionError> {
    let rank = row.rank_position;
    let picked = decision.result == "picked";
    let idea = if let (true, Some(rank)) = (picked, rank) {
        // The label is revocable comment evidence. A5 resolves it at read time.
        let name = format!("机会卡 {} · 第 {} 名", report.week, rank);
        Some(create_idea(tx, domain, name).await?)
    } else {
        None
    };
    let why = rank.map(|position| {
        json!({
            "demand":{"recentNew":row.recent_new,"total":row.total},
            "gap":row.gap,
            "feasible":{"validAngles":null,"anglesPending":true,"draft":"not_generated"},
            "rank":{"position":position,"quota":quota,"inQueue":decision.result=="queued"},
            "backfill":null
        })
    });
    let note = json!({
        "snapshotRef":report.snapshot_ref, "angles":"未接入", "guardrail":"未接入", "hitHandoff":"未接入",
        "eligiblePosition": match decision.result {
            "picked" | "queued" => Some(report.picked + report.queued + 1),
            _ => None,
        }
    }).to_string();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
         (decision_ref,request_ref,domain_ref,problem_ref,week,decided_at,result,pick_status,matched_rule,
          policy_version,actor_type,creation_idea_ref,ineligible_reason,ineligible_until,note,rank_position,works,why_facts)
         VALUES (gen_random_uuid(),$1,$2,$3,$4::date,$5::timestamptz,$6,$7,$8,$9,'system',$10,$11,$12::date,$13,$14,$15,$16)",
    ).bind(Uuid::new_v4()).bind(domain).bind(row.problem_ref)
        .bind(&report.week).bind(as_of).bind(decision.result).bind(picked.then_some("awaiting_claim"))
        .bind(decision.matched_rule).bind(POLICY_VERSION).bind(idea).bind(decision.reason)
        .bind(decision.until).bind(note).bind(rank).bind(row.works).bind(why).execute(&mut **tx).await?;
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
