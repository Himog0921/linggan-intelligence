-- Multi-source pool candidates (own_hit, external_hit, manual_seed) for weekly selection.
-- comment_problem candidates continue to be loaded via candidates.sql with full source_signature
-- verification and live-voice checks.
WITH verified_pool AS MATERIALIZED (
    SELECT snapshot_ref
    FROM linggan_topic_pool_candidate_generation
    WHERE domain_ref = $1
      AND computed_at >= ($2::date::timestamp AT TIME ZONE 'Asia/Shanghai')
      AND computed_at BETWEEN $3::timestamptz - make_interval(mins => $5) AND $3::timestamptz
), cooldown_terms AS (
    SELECT p.source_kind,
           p.source_ref,
           p.week + CASE WHEN EXISTS (
               SELECT 1 FROM linggan_opportunity_v2_correction_state c
               WHERE c.pick_ref = p.pick_ref AND c.active AND c.correction_reason = 'recently_done'
           ) THEN GREATEST($4::integer, $6::integer) ELSE $4::integer END AS until
    FROM linggan_opportunity_v2_pick_state p
    WHERE p.domain_ref = $1
      AND p.source_kind IN ('own_hit', 'external_hit')
      AND NOT p.is_returned
      AND p.week < $2::date
      AND p.week > $2::date - GREATEST($4::integer, $6::integer)
), cooldown AS (
    SELECT source_kind, source_ref, max(until) AS until
    FROM cooldown_terms
    WHERE until > $2::date
    GROUP BY source_kind, source_ref
)
SELECT c.source_kind,
       c.source_ref,
       c.snapshot_ref,
       c.bucket_rank,
       c.eligible,
       c.ineligible_reason,
       to_char(cd.until, 'YYYY-MM-DD') AS ineligible_until,
       c.metrics
FROM linggan_topic_pool_candidate c
JOIN verified_pool USING (snapshot_ref)
LEFT JOIN cooldown cd USING (source_kind, source_ref)
WHERE c.domain_ref = $1
  AND c.source_kind IN ('own_hit', 'external_hit', 'manual_seed')
  AND (
      CASE c.source_kind
          WHEN 'own_hit' THEN
              EXISTS (
                  SELECT 1
                  FROM linggan_ops_publication pub
                  LEFT JOIN linggan_ops_account acc ON acc.account_ref = pub.account_ref
                  WHERE pub.publication_ref = c.source_ref
                    AND coalesce(pub.native_business_domain_ref, acc.domain_ref) = $1
                    AND pub.merged_into_ref IS NULL
                    AND pub.missing_since_batch_ref IS NULL
                    AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
                    AND (acc.account_ref IS NULL OR acc.ledger_state IN ('in_ledger', 'native_active'))
              )
          WHEN 'external_hit' THEN
              NOT EXISTS (
                  SELECT 1
                  FROM collection_material_retirement ret
                  WHERE ret.content_public_ref = c.source_ref
                    AND NOT EXISTS (
                        SELECT 1 FROM linggan_material_content_detail d
                        WHERE d.content_public_ref = c.source_ref
                          AND d.created_at > ret.decided_at
                    )
              )
          WHEN 'manual_seed' THEN
              NOT EXISTS (
                  SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal w
                  WHERE w.seed_ref = c.source_ref
              )
              AND (
                  c.metrics->>'priorityWeek' = $2
                  OR (
                      c.metrics->>'priorityWeek' IS NULL
                      AND NOT EXISTS (
                          SELECT 1
                          FROM linggan_opportunity_v2_pick_state prev
                          WHERE prev.domain_ref = $1
                            AND prev.source_kind = 'manual_seed'
                            AND prev.source_ref = c.source_ref
                            AND NOT prev.is_returned
                            AND prev.week < $2::date
                      )
                  )
              )
          ELSE false
      END
  )
ORDER BY CASE c.source_kind
             WHEN 'manual_seed' THEN 0
             WHEN 'own_hit' THEN 1
             WHEN 'external_hit' THEN 2
             ELSE 3
         END,
         c.bucket_rank NULLS LAST,
         c.source_ref
