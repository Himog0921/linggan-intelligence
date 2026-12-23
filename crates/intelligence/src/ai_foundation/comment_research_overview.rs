//! Current source catalog and independently qualified research, never retired read tables.
use super::{comment_understanding, store::FoundationError};
use crate::{comment_cleaning::CLEANER_VERSION, comment_study_catalog};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sqlx::Row;
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};
use uuid::Uuid;

/// The overview lists at most this many of the newest current research signals.
const RECENT_SIGNAL_LIMIT: usize = 5;
const KNOWLEDGE_PREVIEW_LIMIT: usize = 3;

#[derive(Debug, Clone, Copy, Default)]
pub struct OverviewTiming {
    pub catalog_ms: f64,
    pub series_ms: f64,
    pub problems_ms: f64,
    pub total_ms: f64,
}

pub async fn read(db: &Database, domain: Uuid) -> Result<Value, FoundationError> {
    read_with_timing(db, domain).await.map(|(value, _)| value)
}

pub async fn read_with_timing(
    db: &Database,
    domain: Uuid,
) -> Result<(Value, OverviewTiming), FoundationError> {
    if domain.is_nil() {
        return Err(FoundationError::Invalid);
    }
    let started = Instant::now();
    let mut tx = db.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL statement_timeout='15s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL jit=off").execute(&mut *tx).await?;
    // The current catalog and saved results share one domain-wide join and aggregate.
    sqlx::query("SET LOCAL work_mem = '16MB'")
        .execute(&mut *tx)
        .await?;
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
    let catalog_started = Instant::now();
    let query = format!(
        "{} {} {}",
        comment_study_catalog::facts_sql(),
        include_str!("comment_research_overview/catalog_counts.sql"),
        include_str!("comment_research_overview/effective_results.sql")
    )
    .replace("/*TARGET_SOURCE_SQL*/", comment_understanding::SOURCE_SQL);
    let rows = sqlx::query(sqlx::AssertSqlSafe(query))
        .persistent(false)
        .bind(domain)
        .bind(&as_of)
        .bind(CLEANER_VERSION)
        .bind(Option::<Uuid>::None)
        .bind(Option::<String>::None)
        .fetch_all(&mut *tx)
        .await?;
    let first = rows.first().ok_or(FoundationError::Invalid)?;
    let counts: Value = first.try_get("counts")?;
    let breakdown: Value = first.try_get("research_breakdown")?;
    let mut succeeded = 0;
    let mut no_signal = 0;
    let mut signal_count = 0;
    let mut solution_count = 0;
    let mut experience_count = 0;
    let mut solution_works = HashSet::new();
    let mut experience_works = HashSet::new();
    let mut solutions = Vec::new();
    let mut experiences = Vec::new();
    let mut title_cache: HashMap<(Uuid, String), String> = HashMap::new();
    // (acceptedAt, requestRef, ordinal, signal); the newest five are kept after the loop.
    let mut recent: Vec<(String, Uuid, usize, Value)> = Vec::new();
    for row in rows {
        let Some(request) = row.try_get::<Option<Uuid>, _>("request_ref")? else {
            continue;
        };
        let Ok(source) = comment_understanding::eligible_text(&row)? else {
            continue;
        };
        let work_ref: Uuid = row.try_get("work_ref")?;
        let comment_external_id: String = row.try_get("comment_external_id")?;
        let cutoff: String = row.try_get("cutoff")?;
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
                  "commentKey":{"workRef":work_ref,"commentExternalId":comment_external_id}}),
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
            if start >= end || end > source.raw.chars().count() {
                return Err(FoundationError::Invalid);
            }
            let preview = if kind == "solution" {
                solution_count += 1;
                solution_works.insert(work_ref);
                &mut solutions
            } else {
                experience_count += 1;
                experience_works.insert(work_ref);
                &mut experiences
            };
            if preview.len() >= KNOWLEDGE_PREVIEW_LIMIT {
                continue;
            }
            // Only returned examples need a title at their original knowledge cutoff.
            if work_title.is_none() {
                let cache_key = (work_ref, cutoff.clone());
                let resolved = if let Some(cached) = title_cache.get(&cache_key) {
                    cached.clone()
                } else {
                    let fetched =
                        comment_understanding::work_title_at(&mut tx, work_ref, &cutoff).await?;
                    title_cache.insert(cache_key, fetched.clone());
                    fetched
                };
                work_title = Some(resolved);
            }
            let quote: String = source.raw.chars().skip(start).take(end - start).collect();
            preview.push(json!({"requestRef":request,"commentKey":{"workRef":work_ref,"commentExternalId":comment_external_id},"quote":quote,"proposition":signal["proposition"],"workTitle":work_title}));
        }
    }
    // Newest accepted first; the UTC text form sorts in time order.
    recent.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
    let recent_signals: Vec<Value> = recent
        .into_iter()
        .take(RECENT_SIGNAL_LIMIT)
        .map(|(_, _, _, item)| item)
        .collect();
    let catalog_ms = catalog_started.elapsed().as_secs_f64() * 1000.0;
    let series_started = Instant::now();
    let series: Value = sqlx::query_scalar(include_str!(
        "comment_research_overview/observation_series.sql"
    ))
    .bind(domain)
    .bind(&as_of)
    .fetch_one(&mut *tx)
    .await?;
    let series_ms = series_started.elapsed().as_secs_f64() * 1000.0;
    let problems_started = Instant::now();
    // Overview only needs problem counts and top-3 summary cards; opening a problem
    // loads its full evidence and redirect history on demand from `/problems/{id}`.
    let (formal, candidates, yesterday, problem_preview): (i64, i64, i64, Value) = sqlx::query_as(
        "WITH eligible AS MATERIALIZED (
           SELECT p.domain_ref, p.problem_ref, p.label, p.state, p.author_count,
                  p.comment_count, p.work_count, p.last_researched_at,
                  p.actor, p.goal, p.barrier, p.context, d.created_at
           FROM linggan_comment_problem_current p
           JOIN linggan_comment_problem_definition d USING(problem_ref)
           WHERE p.domain_ref=$1 AND d.origin_invocation_ref IS NOT NULL
             AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=p.problem_ref)
         ), top_formal AS (
           SELECT jsonb_build_object(
                    'domainRef', domain_ref,
                    'problemRef', problem_ref,
                    'label', label,
                    'state', state,
                    'authorCount', author_count,
                    'commentCount', comment_count,
                    'workCount', work_count,
                    'lastResearchedAt', last_researched_at,
                    'actor', actor,
                    'goal', goal,
                    'barrier', barrier,
                    'context', context,
                    'redirectedFrom', NULL,
                    'evidence', '[]'::jsonb,
                    'history', '[]'::jsonb
                  ) AS item,
                  author_count, last_researched_at, problem_ref
           FROM eligible
           WHERE state='formal'
           ORDER BY author_count DESC, last_researched_at DESC NULLS LAST, problem_ref
           LIMIT 3
         )
         SELECT (SELECT count(*) FROM eligible WHERE state='formal'),
                (SELECT count(*) FROM eligible WHERE state='candidate'),
                (SELECT count(*) FROM eligible
                 WHERE state='formal'
                   AND (created_at AT TIME ZONE 'Asia/Shanghai')::date
                     = ($2::timestamptz AT TIME ZONE 'Asia/Shanghai')::date - 1),
                COALESCE((SELECT jsonb_agg(item ORDER BY author_count DESC, last_researched_at DESC NULLS LAST, problem_ref) FROM top_formal), '[]'::jsonb)",
    )
    .bind(domain)
    .bind(&as_of)
    .fetch_one(&mut *tx)
    .await?;
    let problems_ms = problems_started.elapsed().as_secs_f64() * 1000.0;
    let problem_count = formal as usize;
    let candidate_count = candidates as usize;
    tx.commit().await?;
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let timing = OverviewTiming {
        catalog_ms,
        series_ms,
        problems_ms,
        total_ms,
    };
    Ok((
        json!({"contract":"comment-research.overview.v1","domainRef":domain,"asOf":as_of,"corpusSummary":counts,"indexCoverage":{"indexedCount":counts["indexedCount"],"pendingCount":counts["pendingCount"]},"researchSummary":{"studiedCommentCount":counts["studiedCommentCount"],"succeededCommentCount":succeeded,"noSignalCommentCount":no_signal,"currentSignalCount":signal_count},"knowledgeSummary":{"problemCount":problem_count,"pendingCandidateCount":candidate_count,"solutionSignalCount":solution_count,"experienceSignalCount":experience_count,"solutionWorkCount":solution_works.len(),"experienceWorkCount":experience_works.len(),"solutionPreview":solutions,"experiencePreview":experiences,"problemPreview":problem_preview},"researchBreakdown":breakdown,"recentSignals":recent_signals,"yesterdayNewProblemCount":yesterday,"observationSeries":series}),
        timing,
    ))
}
