//! Detect which Problems' stored metrics no longer match the current inputs. It writes only
//! change marks, never metric rows. Time alone can change a metric (period rollover, the
//! creator window), so the executor runs this check periodically and queues only the affected
//! cards; the bounded card batches then recompute and publish those Problems.
use super::{
    MetricCalculationError, calculate, creator_density, definitions, inputs, periods, problem_scope,
};
use crate::opportunity::CommenterDigest;
use linggan_storage_postgres::Database;
use serde::Serialize;
use sqlx::Row;
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MetricChangeReport {
    pub problems_queued: usize,
    pub problems_unchanged: usize,
}

type StoredKey = (Uuid, i32);

#[derive(Default)]
struct Stored {
    periods: BTreeMap<StoredKey, (i64, Option<String>, Option<String>)>,
    creators: BTreeMap<StoredKey, (i64, Option<String>, Option<String>)>,
}

fn matches(
    stored: Option<&(i64, Option<String>, Option<String>)>,
    fingerprint: &str,
    rows: usize,
) -> bool {
    match stored {
        None => rows == 0,
        Some((count, min, max)) => {
            usize::try_from(*count).ok() == Some(rows)
                && (rows == 0
                    || (min.as_deref() == Some(fingerprint) && max.as_deref() == Some(fingerprint)))
        }
    }
}

async fn stored(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    domain: Uuid,
    taxonomy_version: i64,
) -> Result<Stored, MetricCalculationError> {
    let mut result = Stored::default();
    for (table, target) in [
        ("linggan_opportunity_problem_metric_period", 0),
        ("linggan_opportunity_creator_problem_density", 1),
    ] {
        let rows = sqlx::query(sqlx::AssertSqlSafe(format!(
            "SELECT metric.problem_ref,metric.metric_def_version,count(*) AS rows,\
             min(metric.input_fingerprint) AS min_fingerprint,max(metric.input_fingerprint) AS max_fingerprint \
             FROM {table} metric JOIN linggan_opportunity_problem problem USING(problem_ref) \
             WHERE problem.domain_ref=$1 AND metric.taxonomy_version=$2 \
             GROUP BY metric.problem_ref,metric.metric_def_version"
        )))
        .bind(domain)
        .bind(taxonomy_version)
        .fetch_all(&mut **tx)
        .await?;
        let map = if target == 0 {
            &mut result.periods
        } else {
            &mut result.creators
        };
        for row in rows {
            map.insert(
                (
                    row.try_get("problem_ref")?,
                    row.try_get("metric_def_version")?,
                ),
                (
                    row.try_get("rows")?,
                    row.try_get("min_fingerprint")?,
                    row.try_get("max_fingerprint")?,
                ),
            );
        }
    }
    Ok(result)
}

/// Queue every Problem of `domain` whose current and shadow metrics would change at `as_of`.
pub async fn queue_metric_changes(
    database: &Database,
    domain: Uuid,
    as_of: &str,
    digest: &CommenterDigest,
) -> Result<MetricChangeReport, MetricCalculationError> {
    let mut tx = database.pool().begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ")
        .execute(&mut *tx)
        .await?;
    let definitions = definitions(&mut tx, as_of).await?;
    super::super::mentions::verify_digest_key(&mut tx, digest, true).await?;
    let Some((problems, taxonomy_version)) = problem_scope(&mut tx, domain, as_of).await? else {
        tx.commit().await?;
        return Ok(MetricChangeReport {
            problems_queued: 0,
            problems_unchanged: 0,
        });
    };
    let stored = stored(&mut tx, domain, taxonomy_version).await?;
    let mut changed = BTreeSet::new();
    for definition in &definitions {
        let periods = periods(&mut tx, as_of, definition).await?;
        let inputs =
            inputs::read_inputs(&mut tx, domain, as_of, definition, taxonomy_version, digest)
                .await?;
        let cohorts = creator_density::cohorts(&inputs);
        let domain_fingerprint =
            calculate::domain_fingerprint(taxonomy_version, definition, &periods, &inputs)?;
        let output_periods = definition
            .params
            .series_periods
            .checked_add(definition.params.baseline_periods)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(MetricCalculationError::CountOverflow)?;
        let expected_rows = inputs
            .denominators
            .len()
            .checked_mul(output_periods)
            .ok_or(MetricCalculationError::CountOverflow)?;
        for &problem in &problems {
            let fingerprint = calculate::fingerprint(&domain_fingerprint, problem, &inputs)?;
            let key = (problem, definition.version);
            if !matches(stored.periods.get(&key), &fingerprint, expected_rows)
                || !matches(stored.creators.get(&key), &fingerprint, cohorts.len())
            {
                changed.insert(problem);
            }
        }
    }
    let changed: Vec<Uuid> = changed.into_iter().collect();
    // Marks use the existing debounce marker; an already queued window keeps its start.
    sqlx::query(
        "SELECT linggan_opportunity_card_mark_changed(problem_ref) \
         FROM unnest($1::uuid[]) AS changed(problem_ref) ORDER BY problem_ref",
    )
    .bind(&changed)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(MetricChangeReport {
        problems_queued: changed.len(),
        problems_unchanged: problems.len() - changed.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn stored_metrics_match_only_one_complete_fingerprint() {
        let one = |n: i64, a: &str, b: &str| (n, Some(a.to_owned()), Some(b.to_owned()));
        assert!(matches(Some(&one(3, "f", "f")), "f", 3));
        assert!(!matches(Some(&one(2, "f", "f")), "f", 3));
        assert!(!matches(Some(&one(3, "e", "f")), "f", 3));
        assert!(!matches(Some(&one(3, "g", "g")), "f", 3));
        assert!(matches(None, "f", 0));
        assert!(!matches(None, "f", 1));
    }
}
