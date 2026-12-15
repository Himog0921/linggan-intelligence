//! Published outcome feedback, 4-week rolling hit-rate performance, per-source ROI breakdown,
//! and AutoProtection evaluation inputs for the unified topic pool.

use super::weekly_selection::protection::{
    self, AutoProtection, MaturePublications, WeekEvaluation, Window,
};
use serde_json::{Value, json};
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

#[cfg(test)]
mod postgres_tests;

const MATURITY_DAYS: i32 = 7;

#[derive(Debug, Clone, Default)]
pub(super) struct SourceOutcome {
    pub hits: i64,
    pub published: i64,
    pub pending_maturity: i64,
}

impl SourceOutcome {
    fn to_json(&self, include_pending: bool) -> Value {
        let (hits, published, hit_rate) = if self.published > 0 {
            (
                json!(self.hits),
                json!(self.published),
                json!((self.hits as f64) / (self.published as f64)),
            )
        } else {
            (Value::Null, Value::Null, Value::Null)
        };
        if include_pending {
            let pending = if self.pending_maturity > 0 || self.published > 0 {
                json!(self.pending_maturity)
            } else {
                Value::Null
            };
            json!({
                "hits": hits,
                "published": published,
                "hitRate": hit_rate,
                "pendingMaturity": pending,
            })
        } else {
            json!({
                "hits": hits,
                "published": published,
                "hitRate": hit_rate,
            })
        }
    }
}

// Directly derive live (non-returned, non-withdrawn) picks from linggan_opportunity_v2_decision
// to avoid scanning linggan_opportunity_v2_pick_state across all historical picks.
const OPPORTUNITY_WINDOW_SQL: &str = "
WITH linked_pubs AS (
    SELECT DISTINCT ON (pp.publication_ref)
           pp.publication_ref,
           pp.source_kind,
           pp.published_on,
           pp.published_ts,
           pp.view_count
    FROM linggan_opportunity_v2_pick_publication pp
    JOIN linggan_opportunity_v2_decision p ON p.decision_ref = pp.pick_ref
    WHERE pp.domain_ref = $1
      AND pp.published_on BETWEEN $2::date AND $3::date
      AND NOT (
          p.result = 'backfilled'
          AND EXISTS (
              SELECT 1
              FROM linggan_opportunity_v2_backfill_lineage l
              JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref = l.correction_ref
              WHERE u.result = 'undone' AND l.pick_ref = p.decision_ref
          )
      )
      AND NOT EXISTS (
          SELECT 1 FROM linggan_opportunity_v2_decision w
          WHERE w.result = 'withdrawn' AND w.pick_ref = p.decision_ref
      )
      AND NOT EXISTS (
          SELECT 1 FROM linggan_opportunity_v2_active_correction c
          WHERE c.pick_ref = p.decision_ref AND c.pick_status = 'withdrawn'
      )
    ORDER BY pp.publication_ref, pp.week DESC, pp.pick_ref DESC
)
SELECT source_kind,
       count(*) FILTER (
           WHERE published_ts <= $4::timestamptz - make_interval(days => $6)
             AND view_count IS NOT NULL
       )::bigint AS mature_published,
       count(*) FILTER (
           WHERE published_ts <= $4::timestamptz - make_interval(days => $6)
             AND view_count IS NOT NULL
             AND view_count >= $5
       )::bigint AS mature_hits,
       count(*) FILTER (
           WHERE published_ts > $4::timestamptz - make_interval(days => $6)
              OR view_count IS NULL
       )::bigint AS pending_maturity
FROM linked_pubs
GROUP BY source_kind";

const OTHER_SOURCES_WINDOW_SQL: &str = "
WITH pool_publications AS (
    SELECT DISTINCT pp.publication_ref
    FROM linggan_opportunity_v2_pick_publication pp
), domain_pubs AS (
    SELECT pub.publication_ref,
           coalesce(pub.native_published_on, pub.published_business_date) AS published_on,
           coalesce(pub.published_at, (pub.native_published_on::timestamp AT TIME ZONE 'Asia/Shanghai')) AS published_ts,
           CASE WHEN lv.report_kind = 'value' THEN lv.view_count END AS view_count
    FROM linggan_ops_publication pub
    LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
    LEFT JOIN LATERAL (
        SELECT r.report_kind, r.view_count
        FROM linggan_ops_view_report r
        WHERE r.publication_ref = pub.publication_ref
        ORDER BY r.report_sequence DESC
        LIMIT 1
    ) lv ON true
    WHERE pub.platform = 'xhs'
      AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = $1
      AND (acc.account_ref IS NULL OR (acc.platform = 'xhs' AND acc.ledger_state IN ('in_ledger', 'native_active')))
      AND pub.merged_into_ref IS NULL
      AND pub.missing_since_batch_ref IS NULL
      AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
      AND coalesce(pub.native_published_on, pub.published_business_date) BETWEEN $2::date AND $3::date
      AND NOT EXISTS (
          SELECT 1 FROM pool_publications pp WHERE pp.publication_ref = pub.publication_ref
      )
)
SELECT count(*) FILTER (
           WHERE published_ts <= $4::timestamptz - make_interval(days => $6)
             AND view_count IS NOT NULL
       )::bigint AS mature_published,
       count(*) FILTER (
           WHERE published_ts <= $4::timestamptz - make_interval(days => $6)
             AND view_count IS NOT NULL
             AND view_count >= $5
       )::bigint AS mature_hits
FROM domain_pubs";

const LIFETIME_PUBLISHED_SQL: &str = "
SELECT count(DISTINCT pp.publication_ref)::bigint
FROM linggan_opportunity_v2_pick_publication pp
JOIN linggan_opportunity_v2_decision p ON p.decision_ref = pp.pick_ref
WHERE pp.domain_ref = $1
  AND NOT (
      p.result = 'backfilled'
      AND EXISTS (
          SELECT 1
          FROM linggan_opportunity_v2_backfill_lineage l
          JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref = l.correction_ref
          WHERE u.result = 'undone' AND l.pick_ref = p.decision_ref
      )
  )
  AND NOT EXISTS (
      SELECT 1 FROM linggan_opportunity_v2_decision w
      WHERE w.result = 'withdrawn' AND w.pick_ref = p.decision_ref
  )
  AND NOT EXISTS (
      SELECT 1 FROM linggan_opportunity_v2_active_correction c
      WHERE c.pick_ref = p.decision_ref AND c.pick_status = 'withdrawn'
  )
  AND pp.published_ts <= $2::timestamptz - make_interval(days => $3)
  AND pp.view_count IS NOT NULL";

const WEEKLY_OUTCOMES_SQL: &str = "
WITH last_four AS (
    SELECT ($2::date - (7 * i))::date AS week
    FROM generate_series(3, 0, -1) AS series(i)
), week_picks AS (
    SELECT p.decision_ref AS pick_ref,
           p.week,
           p.result = 'picked' AND p.matched_rule IN ('manual_seed_current','manual_seed_extra') AS added_after_draw,
           (
               EXISTS (
                   SELECT 1 FROM linggan_opportunity_v2_decision w
                   WHERE w.result = 'withdrawn' AND w.pick_ref = p.decision_ref
               )
               OR EXISTS (
                   SELECT 1 FROM linggan_opportunity_v2_active_correction c
                   WHERE c.pick_ref = p.decision_ref AND c.pick_status = 'withdrawn'
               )
           ) AS is_withdrawn,
           count(pp.publication_ref) > 0 AS is_published,
           coalesce(
               bool_or(
                   pp.published_ts <= $3::timestamptz - make_interval(days => $5)
                   AND pp.view_count IS NOT NULL
                   AND pp.view_count >= $4
               ),
               false
           ) AS has_hit,
           count(pp.publication_ref) > 0
               AND coalesce(
                   bool_and(
                       pp.published_ts <= $3::timestamptz - make_interval(days => $5)
                       AND pp.view_count IS NOT NULL
                   ),
                   false
               ) AS all_mature_known
    FROM linggan_opportunity_v2_decision p
    LEFT JOIN linggan_opportunity_v2_pick_publication pp
      ON pp.domain_ref = p.domain_ref AND pp.pick_ref = p.decision_ref
    WHERE p.domain_ref = $1
      AND p.result IN ('picked', 'backfilled')
      AND p.week BETWEEN ($2::date - 21) AND $2::date
      AND NOT (
          p.result = 'backfilled'
          AND EXISTS (
              SELECT 1
              FROM linggan_opportunity_v2_backfill_lineage l
              JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref = l.correction_ref
              WHERE u.result = 'undone' AND l.pick_ref = p.decision_ref
          )
      )
    GROUP BY p.decision_ref, p.week, p.result, p.matched_rule
)
SELECT coalesce(
    jsonb_agg(
        jsonb_build_object(
            'week', to_char(w.week, 'YYYY-MM-DD'),
            'weekLabel', '第 ' || extract(week FROM w.week)::int || ' 周',
            'picked', CASE WHEN jsonb_typeof(receipt.report->'picked') = 'number'
                           THEN (receipt.report->>'picked')::int + stats.added END,
            'hit', CASE WHEN receipt.week IS NULL THEN NULL
                        WHEN stats.hit_count > 0 OR stats.miss_count > 0
                          OR ((w.week + 6) <= (($3::timestamptz AT TIME ZONE 'Asia/Shanghai')::date - $5)
                              AND stats.pending_published = 0)
                        THEN to_jsonb(stats.hit_count) END,
            'publishedMiss', CASE WHEN receipt.week IS NULL THEN NULL
                                  WHEN stats.hit_count > 0 OR stats.miss_count > 0
                                    OR ((w.week + 6) <= (($3::timestamptz AT TIME ZONE 'Asia/Shanghai')::date - $5)
                                        AND stats.pending_published = 0)
                                  THEN to_jsonb(stats.miss_count) END,
            'withdrawnUnpublished', CASE WHEN receipt.week IS NULL THEN NULL
                                         WHEN stats.withdrawn_unpub > 0
                                           OR (w.week + 6) <= (($3::timestamptz AT TIME ZONE 'Asia/Shanghai')::date - $5)
                                         THEN to_jsonb(stats.withdrawn_unpub) END
        )
        ORDER BY w.week
    ),
    '[]'::jsonb
)
FROM last_four w
LEFT JOIN linggan_opportunity_v2_selection_week receipt
  ON receipt.domain_ref = $1 AND receipt.week = w.week
LEFT JOIN LATERAL (
    SELECT count(*) FILTER (WHERE wp.added_after_draw) AS added,
           count(*) FILTER (WHERE NOT wp.is_withdrawn AND wp.has_hit)::bigint AS hit_count,
           count(*) FILTER (WHERE NOT wp.is_withdrawn AND NOT wp.has_hit AND wp.all_mature_known)::bigint AS miss_count,
           count(*) FILTER (WHERE NOT wp.is_withdrawn AND wp.is_published AND NOT wp.has_hit AND NOT wp.all_mature_known)::bigint AS pending_published,
           count(*) FILTER (WHERE wp.is_withdrawn AND NOT wp.is_published)::bigint AS withdrawn_unpub
    FROM week_picks wp
    WHERE wp.week = w.week
) stats ON true";

struct WindowSummary {
    total: SourceOutcome,
    own_hit: SourceOutcome,
    external_hit: SourceOutcome,
    comment_problem: SourceOutcome,
    manual_seed: SourceOutcome,
    other_sources: SourceOutcome,
}

async fn load_window_summary(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    window_start: &str,
    window_end: &str,
    as_of: &str,
    hit_threshold: i64,
) -> Result<WindowSummary, sqlx::Error> {
    let rows = sqlx::query(OPPORTUNITY_WINDOW_SQL)
        .bind(domain)
        .bind(window_start)
        .bind(window_end)
        .bind(as_of)
        .bind(hit_threshold)
        .bind(MATURITY_DAYS)
        .fetch_all(&mut **tx)
        .await?;

    let mut summary = WindowSummary {
        total: SourceOutcome::default(),
        own_hit: SourceOutcome::default(),
        external_hit: SourceOutcome::default(),
        comment_problem: SourceOutcome::default(),
        manual_seed: SourceOutcome::default(),
        other_sources: SourceOutcome::default(),
    };

    for row in rows {
        let kind: String = row.try_get("source_kind")?;
        let outcome = SourceOutcome {
            published: row.try_get("mature_published")?,
            hits: row.try_get("mature_hits")?,
            pending_maturity: row.try_get("pending_maturity")?,
        };
        summary.total.published += outcome.published;
        summary.total.hits += outcome.hits;
        summary.total.pending_maturity += outcome.pending_maturity;
        match kind.as_str() {
            "own_hit" => summary.own_hit = outcome,
            "external_hit" => summary.external_hit = outcome,
            "comment_problem" => summary.comment_problem = outcome,
            "manual_seed" => summary.manual_seed = outcome,
            _ => {}
        }
    }

    let other = sqlx::query(OTHER_SOURCES_WINDOW_SQL)
        .bind(domain)
        .bind(window_start)
        .bind(window_end)
        .bind(as_of)
        .bind(hit_threshold)
        .bind(MATURITY_DAYS)
        .fetch_one(&mut **tx)
        .await?;
    summary.other_sources = SourceOutcome {
        published: other.try_get("mature_published")?,
        hits: other.try_get("mature_hits")?,
        pending_maturity: 0,
    };

    Ok(summary)
}

pub(super) async fn read_performance_json(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    window_start: &str,
    window_end: &str,
    as_of: &str,
    hit_threshold: i64,
) -> Result<Value, sqlx::Error> {
    let summary =
        load_window_summary(tx, domain, window_start, window_end, as_of, hit_threshold).await?;
    let weeks: Value = sqlx::query_scalar(WEEKLY_OUTCOMES_SQL)
        .bind(domain)
        .bind(week)
        .bind(as_of)
        .bind(hit_threshold)
        .bind(MATURITY_DAYS)
        .fetch_one(&mut **tx)
        .await?;

    let mut other = summary.other_sources.to_json(false);
    other["label"] = json!("未关联选题池的运营自选发稿");

    Ok(json!({
        "window": { "start": window_start, "end": window_end },
        "opportunity": summary.total.to_json(true),
        "otherSources": other,
        "bySource": {
            "ownHit": summary.own_hit.to_json(true),
            "externalHit": summary.external_hit.to_json(true),
            "commentProblem": summary.comment_problem.to_json(true),
            "manualSeed": summary.manual_seed.to_json(true),
        },
        "weeks": weeks,
    }))
}

async fn build_week_evaluation(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    window_start: &str,
    window_end: &str,
    as_of: &str,
    hit_threshold: i64,
) -> Result<Option<WeekEvaluation>, sqlx::Error> {
    let lifetime: i64 = sqlx::query_scalar(LIFETIME_PUBLISHED_SQL)
        .bind(domain)
        .bind(as_of)
        .bind(MATURITY_DAYS)
        .fetch_one(&mut **tx)
        .await?;
    if lifetime <= 0 {
        return Ok(None);
    }
    let summary =
        load_window_summary(tx, domain, window_start, window_end, as_of, hit_threshold).await?;
    let window = if summary.total.published > 0 {
        Some(Window {
            opportunity: MaturePublications {
                hits: u32::try_from(summary.total.hits).unwrap_or(u32::MAX),
                published: u32::try_from(summary.total.published).unwrap_or(u32::MAX),
            },
            other_sources: (summary.other_sources.published > 0).then(|| MaturePublications {
                hits: u32::try_from(summary.other_sources.hits).unwrap_or(u32::MAX),
                published: u32::try_from(summary.other_sources.published).unwrap_or(u32::MAX),
            }),
        })
    } else {
        None
    };
    Ok(Some(WeekEvaluation {
        lifetime_published: u32::try_from(lifetime).unwrap_or(u32::MAX),
        window,
    }))
}

/// Evaluate D-076 / Q-53 AutoProtection over the two consecutive rolling 4-week windows
/// immediately preceding `week` (Shanghai Monday YYYY-MM-DD) as of `as_of`.
pub(super) async fn evaluate_weekly_protection(
    tx: &mut Transaction<'_, Postgres>,
    domain: Uuid,
    week: &str,
    as_of: &str,
    hit_threshold: i64,
) -> Result<AutoProtection, sqlx::Error> {
    let (cur_start, cur_end, prev_start, prev_end, prev_as_of): (String, String, String, String, String) =
        sqlx::query_as(
            "SELECT to_char($1::date - 28, 'YYYY-MM-DD'),
                    to_char($1::date - 1,  'YYYY-MM-DD'),
                    to_char($1::date - 35, 'YYYY-MM-DD'),
                    to_char($1::date - 8,  'YYYY-MM-DD'),
                    (to_jsonb(($2::timestamptz - interval '7 days') AT TIME ZONE 'UTC') #>> '{}') || 'Z'",
        )
        .bind(week)
        .bind(as_of)
        .fetch_one(&mut **tx)
        .await?;

    let current =
        build_week_evaluation(tx, domain, &cur_start, &cur_end, as_of, hit_threshold).await?;
    let previous =
        build_week_evaluation(tx, domain, &prev_start, &prev_end, &prev_as_of, hit_threshold)
            .await?;

    Ok(protection::evaluate(current, previous))
}
