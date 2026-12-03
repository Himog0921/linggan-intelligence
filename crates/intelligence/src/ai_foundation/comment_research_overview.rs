//! Current source catalog and independently qualified research, never retired read tables.
use super::{comment_understanding, store::FoundationError};
use crate::{comment_cleaning::CLEANER_VERSION, comment_study_catalog};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use std::collections::HashSet;
use uuid::Uuid;

/// The overview lists at most this many of the newest current research signals.
const RECENT_SIGNAL_LIMIT: usize = 5;
const KNOWLEDGE_PREVIEW_LIMIT: usize = 3;

pub async fn read(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    if domain.is_nil() {
        return Err(FoundationError::Invalid);
    }
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='15s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM observation_domain WHERE domain_ref=$1)")
            .bind(domain)
            .fetch_one(&mut *tx)
            .await?;
    if !exists {
        return Err(FoundationError::NotFound);
    }
    let as_of: String = sqlx::query_scalar(
        "SELECT to_char(scope_001_now() AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')",
    )
    .fetch_one(&mut *tx)
    .await?;
    let query = format!(
        "{} {}",
        comment_study_catalog::facts_sql(),
        include_str!("comment_research_overview/catalog_counts.sql")
    );
    let (counts, breakdown): (Value, Value) = sqlx::query_as(sqlx::AssertSqlSafe(query))
        .bind(domain)
        .bind(&as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .fetch_one(&mut *tx)
        .await?;
    let query = format!(
        "{} {}",
        comment_study_catalog::facts_sql(),
        include_str!("comment_research_overview/effective_results.sql")
    );
    let rows = sqlx::query(sqlx::AssertSqlSafe(query))
        .bind(domain)
        .bind(&as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .fetch_all(&mut *tx)
        .await?;
    let mut succeeded = 0;
    let mut no_signal = 0;
    let mut signal_count = 0;
    let mut solution_count = 0;
    let mut experience_count = 0;
    let mut solution_works = HashSet::new();
    let mut experience_works = HashSet::new();
    let mut solutions = Vec::new();
    let mut experiences = Vec::new();
    // (acceptedAt, requestRef, ordinal, signal); the newest five are kept after the loop.
    let mut recent: Vec<(String, Uuid, usize, Value)> = Vec::new();
    for row in rows {
        let request: Uuid = row.get("request_ref");
        let (source, cutoff, _) =
            match comment_understanding::current_source_target_in(&mut tx, request).await {
                Ok(v) => v,
                Err(FoundationError::AdmissionDenied(_)) => continue,
                Err(e) => return Err(e),
            };
        let mut work_title = None;
        let output: Value = row.get("result");
        let signals = output["signals"]
            .as_array()
            .ok_or(FoundationError::Invalid)?;
        succeeded += 1;
        if output["outcome"] == "no_signal" {
            no_signal += 1;
        }
        signal_count += signals.len();
        let accepted_at: String = row.get("accepted_at");
        let author: Option<String> = row.get("author_display_name");
        for (ordinal, signal) in signals.iter().enumerate() {
            let kind = signal["kind"].as_str().ok_or(FoundationError::Invalid)?;
            recent.push((
                accepted_at.clone(),
                request,
                ordinal,
                json!({"requestRef":request,"proposition":signal["proposition"],"kind":kind,
                  "authorDisplayName":author,"acceptedAt":accepted_at,
                  "commentKey":{"workRef":source.work_ref,"commentExternalId":source.comment_external_id}}),
            ));
            if !["solution", "experience"].contains(&kind) {
                continue;
            }
            let start = signal["evidenceSpan"]["start"]
                .as_u64()
                .ok_or(FoundationError::Invalid)? as usize;
            let end = signal["evidenceSpan"]["end"]
                .as_u64()
                .ok_or(FoundationError::Invalid)? as usize;
            if start >= end || end > source.raw_text.chars().count() {
                return Err(FoundationError::Invalid);
            }
            let preview = if kind == "solution" {
                solution_count += 1;
                solution_works.insert(source.work_ref);
                &mut solutions
            } else {
                experience_count += 1;
                experience_works.insert(source.work_ref);
                &mut experiences
            };
            if preview.len() >= KNOWLEDGE_PREVIEW_LIMIT {
                continue;
            }
            // Only returned examples need a title at their original knowledge cutoff.
            if work_title.is_none() {
                work_title = Some(
                    comment_understanding::work_title_at(&mut tx, source.work_ref, &cutoff).await?,
                );
            }
            let quote: String = source
                .raw_text
                .chars()
                .skip(start)
                .take(end - start)
                .collect();
            preview.push(json!({"requestRef":request,"commentKey":{"workRef":source.work_ref,"commentExternalId":source.comment_external_id},"quote":quote,"proposition":signal["proposition"],"workTitle":work_title}));
        }
    }
    // Newest accepted first; the UTC text form sorts in time order.
    recent.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    let recent_signals: Vec<Value> = recent
        .into_iter()
        .take(RECENT_SIGNAL_LIMIT)
        .map(|(_, _, _, item)| item)
        .collect();
    let series: Value = sqlx::query_scalar(include_str!(
        "comment_research_overview/observation_series.sql"
    ))
    .bind(domain)
    .bind(&as_of)
    .fetch_one(&mut *tx)
    .await?;
    let (problem_count, candidate_count, problem_preview, yesterday) = {
        let (formal, candidates, yesterday): (i64, i64, i64) = sqlx::query_as(
            "SELECT count(*) FILTER(WHERE p.state='formal'),count(*) FILTER(WHERE p.state='candidate'),
                    count(*) FILTER(WHERE p.state='formal' AND (d.created_at AT TIME ZONE 'Asia/Shanghai')::date
                      =($2::timestamptz AT TIME ZONE 'Asia/Shanghai')::date-1)
             FROM linggan_comment_problem_current p JOIN linggan_comment_problem_definition d USING(problem_ref)
             WHERE p.domain_ref=$1 AND d.origin_invocation_ref IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=p.problem_ref)",
        ).bind(domain).bind(&as_of).fetch_one(&mut *tx).await?;
        let top: Vec<Uuid> = sqlx::query_scalar(
            "SELECT p.problem_ref FROM linggan_comment_problem_current p
             JOIN linggan_comment_problem_definition d USING(problem_ref)
             WHERE p.domain_ref=$1 AND p.state='formal' AND d.origin_invocation_ref IS NOT NULL
               AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=p.problem_ref)
             ORDER BY p.author_count DESC,p.last_researched_at DESC NULLS LAST,p.problem_ref LIMIT 3",
        ).bind(domain).fetch_all(&mut *tx).await?;
        let mut preview = Vec::new();
        for problem in top {
            preview.push(comment_understanding::read::problem_in(&mut tx, domain, problem).await?);
        }
        (formal as usize, candidates as usize, preview, yesterday)
    };
    tx.commit().await?;
    Ok(
        json!({"contract":"comment-research.overview.v1","domainRef":domain,"asOf":as_of,"corpusSummary":counts,"indexCoverage":{"indexedCount":counts["indexedCount"],"pendingCount":counts["pendingCount"]},"researchSummary":{"studiedCommentCount":counts["studiedCommentCount"],"succeededCommentCount":succeeded,"noSignalCommentCount":no_signal,"currentSignalCount":signal_count},"knowledgeSummary":{"problemCount":problem_count,"pendingCandidateCount":candidate_count,"solutionSignalCount":solution_count,"experienceSignalCount":experience_count,"solutionWorkCount":solution_works.len(),"experienceWorkCount":experience_works.len(),"solutionPreview":solutions,"experiencePreview":experiences,"problemPreview":problem_preview},"researchBreakdown":breakdown,"recentSignals":recent_signals,"yesterdayNewProblemCount":yesterday,"observationSeries":series}),
    )
}
