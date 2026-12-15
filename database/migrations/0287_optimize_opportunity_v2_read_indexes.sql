-- WP-3A: Eliminate O(N) correlated SubPlans in opportunity v2 reads and add missing lookup indexes.
--
-- Root causes fixed:
-- 1) linggan_creation_revision had no index on (document->>'ideaRef'), causing pick_state's
--    publication lookup to scan revisions per pick.
-- 2) linggan_opportunity_v2_available_queue placed EXISTS(linggan_opportunity_v2_current_problem)
--    and NOT EXISTS(linggan_comment_problem_withdrawn_source) inside a CASE expression, which
--    prevents PostgreSQL from decorrelating the subqueries and re-executed both views once per
--    queued row (76x on ADHD -> ~5-6s on weeks/current).
-- 3) Rewriting available_queue as four mutually exclusive UNION ALL branches (and checking active
--    picks directly against linggan_opportunity_v2_decision instead of pick_state) lets PostgreSQL
--    plan hash semi-joins/anti-joins in O(1) view evaluations.

CREATE INDEX IF NOT EXISTS linggan_creation_revision_idea_ref_idx
    ON linggan_creation_revision ((document->>'ideaRef'))
    WHERE document ? 'ideaRef';

CREATE INDEX IF NOT EXISTS linggan_creation_publication_link_revision_idx
    ON linggan_creation_publication_link (revision_ref);

CREATE INDEX IF NOT EXISTS linggan_opportunity_v2_decision_source_week_idx
    ON linggan_opportunity_v2_decision (domain_ref, source_kind, source_ref, week)
    WHERE result IN ('picked', 'backfilled');

CREATE OR REPLACE VIEW linggan_opportunity_v2_available_queue AS
WITH active_picks AS (
    SELECT p.domain_ref,
           p.week,
           p.source_kind,
           p.problem_ref,
           p.source_ref
    FROM linggan_opportunity_v2_decision p
    WHERE p.result IN ('picked', 'backfilled')
      AND NOT (
          p.result = 'backfilled'
          AND EXISTS (
              SELECT 1
              FROM linggan_opportunity_v2_backfill_lineage l
              JOIN linggan_opportunity_v2_decision u
                ON u.related_decision_ref = l.correction_ref
              WHERE u.result = 'undone'
                AND l.pick_ref = p.decision_ref
          )
      )
), candidates AS (
    -- Branch 1: comment_problem
    SELECT q.domain_ref,
           q.week,
           q.problem_ref,
           r.current_ref,
           q.decision_ref,
           q.rank_position,
           q.source_kind,
           q.source_ref
    FROM linggan_opportunity_v2_decision q
    JOIN linggan_comment_problem_resolution r
      ON r.problem_ref = q.problem_ref
    WHERE q.result = 'queued'
      AND q.source_kind = 'comment_problem'
      AND (
          q.week <> date_trunc('week', statement_timestamp() AT TIME ZONE 'Asia/Shanghai')::date
          OR EXISTS (
              SELECT 1
              FROM linggan_opportunity_v2_current_problem eligible
              WHERE eligible.domain_ref = q.domain_ref
                AND eligible.problem_ref = r.current_ref
          )
      )
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_comment_problem_withdrawn_source w
          WHERE w.problem_ref = q.problem_ref
      )
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_comment_problem_withdrawn_source w
          WHERE w.problem_ref = r.current_ref
      )
      AND NOT EXISTS (
          SELECT 1
          FROM active_picks p
          JOIN linggan_comment_problem_resolution prior
            ON prior.problem_ref = p.problem_ref
          WHERE p.domain_ref = q.domain_ref
            AND p.week = q.week
            AND p.source_kind = 'comment_problem'
            AND prior.current_ref = r.current_ref
      )

    UNION ALL

    -- Branch 2: own_hit
    SELECT q.domain_ref,
           q.week,
           q.problem_ref,
           q.source_ref AS current_ref,
           q.decision_ref,
           q.rank_position,
           q.source_kind,
           q.source_ref
    FROM linggan_opportunity_v2_decision q
    WHERE q.result = 'queued'
      AND q.source_kind = 'own_hit'
      AND EXISTS (
          SELECT 1
          FROM linggan_ops_publication pub
          LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
          WHERE pub.publication_ref = q.source_ref
            AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = q.domain_ref
            AND pub.merged_into_ref IS NULL
            AND pub.missing_since_batch_ref IS NULL
            AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
            AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
      )
      AND NOT EXISTS (
          SELECT 1
          FROM active_picks p
          WHERE p.domain_ref = q.domain_ref
            AND p.week = q.week
            AND p.source_kind = 'own_hit'
            AND p.source_ref = q.source_ref
      )

    UNION ALL

    -- Branch 3: external_hit
    SELECT q.domain_ref,
           q.week,
           q.problem_ref,
           q.source_ref AS current_ref,
           q.decision_ref,
           q.rank_position,
           q.source_kind,
           q.source_ref
    FROM linggan_opportunity_v2_decision q
    WHERE q.result = 'queued'
      AND q.source_kind = 'external_hit'
      AND NOT EXISTS (
          SELECT 1
          FROM collection_material_retirement ret
          WHERE ret.content_public_ref = q.source_ref
            AND NOT EXISTS (
                SELECT 1
                FROM linggan_material_content_detail d
                WHERE d.content_public_ref = q.source_ref
                  AND d.created_at > ret.decided_at
            )
      )
      AND NOT EXISTS (
          SELECT 1
          FROM active_picks p
          WHERE p.domain_ref = q.domain_ref
            AND p.week = q.week
            AND p.source_kind = 'external_hit'
            AND p.source_ref = q.source_ref
      )

    UNION ALL

    -- Branch 4: manual_seed
    SELECT q.domain_ref,
           q.week,
           q.problem_ref,
           q.source_ref AS current_ref,
           q.decision_ref,
           q.rank_position,
           q.source_kind,
           q.source_ref
    FROM linggan_opportunity_v2_decision q
    WHERE q.result = 'queued'
      AND q.source_kind = 'manual_seed'
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_topic_pool_manual_seed_withdrawal w
          WHERE w.seed_ref = q.source_ref
      )
      AND NOT EXISTS (
          SELECT 1
          FROM active_picks p
          WHERE p.domain_ref = q.domain_ref
            AND p.week = q.week
            AND p.source_kind = 'manual_seed'
            AND p.source_ref = q.source_ref
      )
)
SELECT DISTINCT ON (c.domain_ref, c.week, c.source_kind, c.current_ref)
       c.domain_ref,
       c.week,
       c.problem_ref,
       c.current_ref,
       c.decision_ref,
       c.rank_position,
       c.source_kind,
       c.source_ref
FROM candidates c
ORDER BY c.domain_ref, c.week, c.source_kind, c.current_ref, c.rank_position, c.decision_ref;
