//! A3's once-per-Shanghai-week selection transaction and readiness receipt.
mod protection;
#[cfg(test)]
mod tests;

use crate::{
    automation_readiness::{Signal, SignalState, record_transitions},
    comment_study_source::ADHD_DOMAIN_REF,
    content_workbench::{CreateRequest, WorkDocument, WorkbenchError, create_work_as_in},
};
use linggan_storage_postgres::Database;
use protection::AutoProtection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

const POLICY_VERSION: &str = "opportunity-v2-a3.v1";
const MIN_EXPLORATION: i32 = 8;
const COOLDOWN_WEEKS: i32 = 4;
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
    Deferred,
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
}

/// Run one scheduled attempt. When a week is already committed, only alert bookkeeping runs.
pub(crate) async fn tick_weekly_selection(database: &Database) -> Result<(), SelectionError> {
    let domain = ADHD_DOMAIN_REF.parse::<Uuid>()?;
    let result = select_week(database, domain, None, MIN_EXPLORATION).await?;
    let report = match result {
        Selection::Deferred => return Ok(()),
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
        AutoProtection::NotEvaluable { .. } => (SignalState::Unknown, "缺少可判断的发布数据"),
        AutoProtection::NotTriggered => (SignalState::Ok, "自动保护未触发"),
        AutoProtection::Triggered { .. } => (
            SignalState::Alert,
            "机会卡自动保护触发，当前维持最低探索份额",
        ),
    };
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

async fn select_week(
    db: &Database,
    domain: Uuid,
    at: Option<&str>,
    quota: i32,
) -> Result<Selection, SelectionError> {
    let mut tx = db.pool().begin().await?;
    let (week, as_of): (String, String) = sqlx::query_as(
        "SELECT to_char(date_trunc('week', clock.at AT TIME ZONE 'Asia/Shanghai'), 'YYYY-MM-DD'),
                clock.at::text FROM (SELECT coalesce($1::timestamptz, clock_timestamp()) AS at) clock",
    ).bind(at).fetch_one(&mut *tx).await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("opportunity_v2_week:{domain}:{week}"))
        .execute(&mut *tx)
        .await?;
    if let Some(report) = sqlx::query_scalar::<_, Value>(
        "SELECT report FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date",
    ).bind(domain).bind(&week).fetch_optional(&mut *tx).await? {
        tx.commit().await?;
        return Ok(Selection::Existing(serde_json::from_value(report)?));
    }

    // Serialize selection with the start of A2's projection and validation publication.
    // A2 may refresh while A3 waits for the week lock, so check readiness after both locks.
    sqlx::query(
        "SELECT domain_ref FROM linggan_opportunity_v2_snapshot_validation
                 WHERE domain_ref=$1 FOR SHARE",
    )
    .bind(domain)
    .execute(&mut *tx)
    .await?;
    let candidates = sqlx::query(include_str!("weekly_selection/candidates.sql"))
        .bind(domain)
        .bind(&week)
        .bind(&as_of)
        .bind(COOLDOWN_WEEKS * 7)
        .bind(SNAPSHOT_MAX_AGE_MINUTES)
        .fetch_all(&mut *tx)
        .await?;
    let Some(first) = candidates.first() else {
        return Ok(Selection::Deferred);
    };
    let snapshot_ref = first.try_get("snapshot_ref")?;
    for candidate in &candidates {
        if candidate.try_get::<bool, _>("has_live_voice")?
            && candidate
                .try_get::<Option<i32>, _>("rank_position")?
                .is_none()
        {
            return Ok(Selection::Deferred);
        }
    }
    let report = persist_choices(
        &mut tx,
        domain,
        week,
        &as_of,
        quota,
        snapshot_ref,
        candidates,
    )
    .await?;
    tx.commit().await?;
    Ok(Selection::Selected(report))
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
            matched_rule: "snapshot_rank_within_quota",
            reason: None,
            until: None,
        }
    } else {
        Decision {
            result: "queued",
            matched_rule: "snapshot_rank_over_quota",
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
    candidates: Vec<PgRow>,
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
        protection: protection::evaluate(None, None, None),
    };
    for candidate in &candidates {
        let total: Option<i64> = candidate.try_get("total")?;
        let recent: Option<i64> = candidate.try_get("recent_new")?;
        let works: Option<i64> = candidate.try_get("works")?;
        report.unknown_readouts +=
            usize::from(total.is_none() || recent.is_none() || works.is_none());
        let until: Option<String> = candidate.try_get("ineligible_until")?;
        let decision = classify(
            candidate.try_get("has_live_voice")?,
            until.as_deref(),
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
    row: &PgRow,
    decision: &Decision<'_>,
    quota: i32,
    as_of: &str,
) -> Result<(), SelectionError> {
    let rank: Option<i32> = row.try_get("rank_position")?;
    let total: Option<i64> = row.try_get("total")?;
    let recent: Option<i64> = row.try_get("recent_new")?;
    let works: Option<i64> = row.try_get("works")?;
    let gap: Value = row.try_get("gap")?;
    let picked = decision.result == "picked";
    let idea = if picked {
        Some(create_idea(tx, domain, row.try_get("label")?).await?)
    } else {
        None
    };
    let why = rank.map(|position| {
        json!({
            "demand":{"recentNew":recent,"total":total},
            "gap":gap,
            "feasible":{"validAngles":null,"anglesPending":true,"draft":"not_generated"},
            "rank":{"position":position,"quota":quota,"inQueue":decision.result=="queued"},
            "backfill":null
        })
    });
    let note = json!({
        "snapshotRef":report.snapshot_ref, "angles":"未接入", "guardrail":"未接入", "hitHandoff":"未接入"
    }).to_string();
    sqlx::query(
        "INSERT INTO linggan_opportunity_v2_decision
         (decision_ref,request_ref,domain_ref,problem_ref,week,decided_at,result,pick_status,matched_rule,
          policy_version,actor_type,creation_idea_ref,ineligible_reason,ineligible_until,note,rank_position,works,why_facts)
         VALUES (gen_random_uuid(),$1,$2,$3,$4::date,$5::timestamptz,$6,$7,$8,$9,'system',$10,$11,$12::date,$13,$14,$15,$16)",
    ).bind(Uuid::new_v4()).bind(domain).bind(row.try_get::<Uuid,_>("problem_ref")?)
        .bind(&report.week).bind(as_of).bind(decision.result).bind(picked.then_some("awaiting_claim"))
        .bind(decision.matched_rule).bind(POLICY_VERSION).bind(idea).bind(decision.reason)
        .bind(decision.until).bind(note).bind(rank).bind(works).bind(why).execute(&mut **tx).await?;
    Ok(())
}

async fn create_idea(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    problem: String,
) -> Result<Uuid, WorkbenchError> {
    let idea_ref = Uuid::new_v4();
    create_work_as_in(
        tx,
        &CreateRequest {
            request_id: Uuid::new_v4(),
            domain_ref: domain,
            document: WorkDocument {
                idea_ref: Some(idea_ref),
                idea_name: Some(problem),
                ..WorkDocument::default()
            },
        },
        None,
    )
    .await?;
    Ok(idea_ref)
}
