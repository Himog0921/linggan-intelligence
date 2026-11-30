//! The domain's problem catalog as the model is shown it.
//!
//! G2 shows the whole catalog. A domain past the ceiling is refused rather than truncated: a
//! truncated catalog would make the model create duplicates of what it could not see.
use super::{
    consolidation_window::ProblemSpan,
    contract::{CatalogEntry, catalog_alias},
};
use crate::ai_foundation::store::FoundationError;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

/// Most live Problems a research unit is shown. Raised from 200 on 2026-11-30, from measured
/// provider usage and the configured model limit, not from a quality evaluation:
///
/// - 224 real `comment_understanding` calls (2026-11-20..30, catalogs of 0–200) fit
///   `input_tokens ≈ 2,743 + 52.8 × catalog_size` (R² 0.974); at 200 entries the largest call
///   used 13,974 input tokens, and the largest non-catalog remainder was about 4,600 tokens.
/// - The request guard counts with `transport::estimate_input_tokens`, which is conservative:
///   the live ADHD catalog (207 entries) estimates at 101.5 tokens per entry on average and
///   128 at p95, about 1.9× the provider count.
/// - The bound model configuration allows 64,000 input tokens. Pessimistically, 300 entries at
///   the p95 estimate plus a 12,000-token remainder (about 1.4× the measured largest) is 50,400,
///   leaving about 20% headroom. 400 would leave about 1%, so it is not used.
///
/// Whether matching quality holds at 300 entries has not been measured. Lower this again, or
/// move to the recall mode of the plan's G4, when sampled matching degrades.
pub const CATALOG_FULL_MAX: usize = 300;

#[derive(Debug, Clone)]
pub struct CatalogProblem {
    pub problem_ref: Uuid,
    pub label: String,
    pub actor: Option<String>,
    pub goal: String,
    pub barrier: String,
    pub context: Option<String>,
}

/// Live Problems of the domain, candidate and formal alike, oldest first, so a new Problem only
/// ever appends and the prompt prefix stays stable between units.
pub async fn read_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<Vec<CatalogProblem>, FoundationError> {
    let rows = sqlx::query("SELECT d.problem_ref,d.label,d.actor,d.goal,d.barrier,d.context FROM linggan_comment_problem_definition d JOIN linggan_comment_problem_resolution r ON r.problem_ref=d.problem_ref AND r.current_ref=d.problem_ref WHERE d.domain_ref=$1 AND d.origin_invocation_ref IS NOT NULL
        AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=d.problem_ref)
        ORDER BY d.created_at,d.problem_ref")
        .bind(domain)
        .fetch_all(&mut **tx)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(CatalogProblem {
                problem_ref: row.try_get("problem_ref")?,
                label: row.try_get("label")?,
                actor: row.try_get("actor")?,
                goal: row.try_get("goal")?,
                barrier: row.try_get("barrier")?,
                context: row.try_get("context")?,
            })
        })
        .collect()
}

/// Number of live Problems [`read_in`] would show, without reading their text.
pub async fn count_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
) -> Result<usize, FoundationError> {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_comment_problem_definition d JOIN linggan_comment_problem_resolution r ON r.problem_ref=d.problem_ref AND r.current_ref=d.problem_ref WHERE d.domain_ref=$1 AND d.origin_invocation_ref IS NOT NULL
        AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source x WHERE x.problem_ref=d.problem_ref)")
        .bind(domain)
        .fetch_one(&mut **tx)
        .await?;
    Ok(count as usize)
}

/// The live Problems [`read_in`] would show that fall inside any of `spans`, in catalog order.
pub(crate) async fn read_spans_in(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    spans: &[ProblemSpan],
) -> Result<Vec<CatalogProblem>, FoundationError> {
    let first: Vec<Uuid> = spans.iter().map(|span| span.first).collect();
    let last: Vec<Uuid> = spans.iter().map(|span| span.last).collect();
    let refs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT d.problem_ref FROM linggan_comment_problem_definition d
         WHERE d.domain_ref=$1 AND EXISTS (
           SELECT 1 FROM unnest($2::uuid[],$3::uuid[]) span(first_ref,last_ref)
           JOIN linggan_comment_problem_definition f ON f.problem_ref=span.first_ref AND f.domain_ref=$1
           JOIN linggan_comment_problem_definition l ON l.problem_ref=span.last_ref AND l.domain_ref=$1
           WHERE (d.created_at,d.problem_ref)>=(f.created_at,f.problem_ref)
             AND (d.created_at,d.problem_ref)<=(l.created_at,l.problem_ref))",
    )
    .bind(domain)
    .bind(&first)
    .bind(&last)
    .fetch_all(&mut **tx)
    .await?;
    let refs: std::collections::HashSet<Uuid> = refs.into_iter().collect();
    Ok(read_in(tx, domain)
        .await?
        .into_iter()
        .filter(|problem| refs.contains(&problem.problem_ref))
        .collect())
}

pub fn entries(problems: &[CatalogProblem]) -> Vec<CatalogEntry> {
    problems
        .iter()
        .enumerate()
        .map(|(index, problem)| CatalogEntry {
            alias: catalog_alias(index),
            label: problem.label.clone(),
            actor: problem.actor.clone(),
            goal: problem.goal.clone(),
            barrier: problem.barrier.clone(),
            context: problem.context.clone(),
        })
        .collect()
}
