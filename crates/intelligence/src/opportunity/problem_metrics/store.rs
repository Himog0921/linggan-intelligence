//! Atomically persist one versioned result set and skip unchanged input sets.
use super::{MetricCalculationError, calculate::ProblemMetrics};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

fn count(value: u64) -> Result<i32, MetricCalculationError> {
    i32::try_from(value).map_err(|_| MetricCalculationError::CountOverflow)
}

pub(super) async fn unchanged(
    tx: &mut Transaction<'_, Postgres>,
    problem: Uuid,
    taxonomy_version: i64,
    metric_version: i32,
    as_of: &str,
    fingerprint: &str,
    expected_rows: usize,
) -> Result<bool, MetricCalculationError> {
    let previous: Option<(String, i64)> = sqlx::query_as(
        "SELECT min(input_fingerprint), count(*) FROM linggan_opportunity_problem_metric_period
         WHERE problem_ref=$1 AND taxonomy_version=$2 AND metric_def_version=$3
         HAVING min(input_fingerprint)=max(input_fingerprint)",
    )
    .bind(problem)
    .bind(taxonomy_version)
    .bind(metric_version)
    .fetch_optional(&mut **tx)
    .await?;
    if previous.as_ref().is_some_and(|(previous, rows)| {
        previous == fingerprint && usize::try_from(*rows).ok() == Some(expected_rows)
    }) {
        sqlx::query(
            "UPDATE linggan_opportunity_problem_metric_period SET computed_as_of=$4::timestamptz
                     WHERE problem_ref=$1 AND taxonomy_version=$2 AND metric_def_version=$3",
        )
        .bind(problem)
        .bind(taxonomy_version)
        .bind(metric_version)
        .bind(as_of)
        .execute(&mut **tx)
        .await?;
        return Ok(true);
    }
    Ok(false)
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    metrics: &ProblemMetrics,
    taxonomy_version: i64,
    metric_version: i32,
    as_of: &str,
) -> Result<(), MetricCalculationError> {
    sqlx::query(
        "DELETE FROM linggan_opportunity_problem_metric_period
                 WHERE problem_ref=$1 AND taxonomy_version=$2 AND metric_def_version=$3",
    )
    .bind(metrics.problem)
    .bind(taxonomy_version)
    .bind(metric_version)
    .execute(&mut **tx)
    .await?;
    // One statement per Problem keeps the batch's write phase short; values are unchanged.
    let mut period_start = Vec::with_capacity(metrics.rows.len());
    let mut protocol_version = Vec::with_capacity(metrics.rows.len());
    let (mut k, mut n, mut baseline_k, mut baseline_n, mut mentioners_total) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut ci_low, mut ci_high) = (Vec::new(), Vec::new());
    let (mut empty_reason, mut no_baseline, mut tier) = (Vec::new(), Vec::new(), Vec::new());
    for row in &metrics.rows {
        period_start.push(row.period_start.clone());
        protocol_version.push(row.protocol_version);
        k.push(count(row.k)?);
        n.push(count(row.n)?);
        ci_low.push(row.ci_low);
        ci_high.push(row.ci_high);
        empty_reason.push(row.empty_reason);
        baseline_k.push(count(row.baseline_k)?);
        baseline_n.push(count(row.baseline_n)?);
        no_baseline.push(row.no_baseline);
        mentioners_total.push(count(row.mentioners_total)?);
        tier.push(row.tier);
    }
    sqlx::query(
        "INSERT INTO linggan_opportunity_problem_metric_period(
         problem_ref, period_start, taxonomy_version, metric_def_version, protocol_version,
         k, n, ci_low, ci_high, empty_reason, baseline_k, baseline_n, no_baseline, mentioners_total,
         evidence_tier, input_fingerprint, computed_as_of)
         SELECT $1, row.period_start::date, $2, $3, row.protocol_version, row.k, row.n,
                row.ci_low, row.ci_high, row.empty_reason, row.baseline_k, row.baseline_n,
                row.no_baseline, row.mentioners_total, row.tier, $4, $5::timestamptz
         FROM unnest($6::text[], $7::int[], $8::int[], $9::int[], $10::float8[], $11::float8[],
                     $12::text[], $13::int[], $14::int[], $15::bool[], $16::int[], $17::text[])
           WITH ORDINALITY AS row(period_start, protocol_version, k, n, ci_low, ci_high,
                empty_reason, baseline_k, baseline_n, no_baseline, mentioners_total, tier, ordinal)
         ORDER BY row.ordinal",
    )
    .bind(metrics.problem)
    .bind(taxonomy_version)
    .bind(metric_version)
    .bind(&metrics.fingerprint)
    .bind(as_of)
    .bind(&period_start)
    .bind(&protocol_version)
    .bind(&k)
    .bind(&n)
    .bind(&ci_low)
    .bind(&ci_high)
    .bind(&empty_reason)
    .bind(&baseline_k)
    .bind(&baseline_n)
    .bind(&no_baseline)
    .bind(&mentioners_total)
    .bind(&tier)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
