-- WP-3B: Connect published creation drafts and view reports back to opportunity v2 pick outcomes.
--
-- Adds:
-- 1) linggan_opportunity_v2_pick_publication: active valid XHS publications linked to each
--    opportunity pick (via creation_idea_ref -> linggan_creation_revision ->
--    linggan_creation_publication_link -> linggan_ops_publication -> latest view report).
-- 2) Extends linggan_opportunity_v2_pick_state (preserving columns 1..17, appending published_reads):
--    - Advances status from 'published' to 'hit' when any linked publication is mature (>= 7 days)
--      and has known view_count >= domain policy own_hit_min_views (default 5000).
--    - Advances status from 'published' to 'miss' only when all linked publications are mature AND
--      all have known view_count < threshold (unknown views or unmatured posts stay 'published').

CREATE OR REPLACE VIEW linggan_opportunity_v2_pick_publication AS
SELECT DISTINCT ON (p.domain_ref, p.decision_ref, pub.publication_ref)
       p.decision_ref AS pick_ref,
       p.domain_ref,
       p.week,
       p.source_kind,
       p.source_ref,
       pub.publication_ref,
       coalesce(pub.native_published_on, pub.published_business_date) AS published_on,
       coalesce(pub.published_at, (pub.native_published_on::timestamp AT TIME ZONE 'Asia/Shanghai')) AS published_ts,
       CASE WHEN lv.report_kind = 'value' THEN lv.view_count END AS view_count
FROM linggan_opportunity_v2_decision p
JOIN linggan_creation_revision linked
  ON linked.document ? 'ideaRef'
 AND linked.document->>'ideaRef' = p.creation_idea_ref::text
JOIN linggan_creation_publication_link l
  ON l.revision_ref = linked.revision_ref
 AND l.work_ref = linked.work_ref
JOIN linggan_ops_publication pub
  ON pub.publication_ref = l.publication_ref
JOIN linggan_ops_account account
  ON account.account_ref = pub.account_ref
LEFT JOIN LATERAL (
    SELECT r.report_kind, r.view_count
    FROM linggan_ops_view_report r
    WHERE r.publication_ref = pub.publication_ref
    ORDER BY r.report_sequence DESC
    LIMIT 1
) lv ON true
WHERE p.result IN ('picked', 'backfilled')
  AND p.creation_idea_ref IS NOT NULL
  AND pub.platform = 'xhs'
  AND account.platform = 'xhs'
  AND coalesce(pub.native_business_domain_ref, account.domain_ref) = p.domain_ref
  AND account.ledger_state IN ('in_ledger', 'native_active')
  AND pub.account_ref::text = linked.document->>'accountRef'
  AND pub.merged_into_ref IS NULL
  AND pub.missing_since_batch_ref IS NULL
  AND (pub.source_system <> 'linggan_native' OR pub.native_record_state = 'active')
  AND NOT EXISTS (
      SELECT 1 FROM linggan_creation_publication_unlink u
      WHERE u.link_ref = l.link_ref
  )
ORDER BY p.domain_ref, p.decision_ref, pub.publication_ref, l.linked_at DESC, l.link_ref DESC;

CREATE OR REPLACE VIEW linggan_opportunity_v2_pick_state AS
SELECT p.decision_ref AS pick_ref,
       p.domain_ref,
       p.problem_ref,
       p.week,
       p.creation_idea_ref,
       p.result = 'backfilled' AS backfill,
       p.related_decision_ref AS backfill_correction_ref,
       claim.actor_member_ref AS owner_ref,
       member.display_name AS owner_name,
       correction.decision_ref AS correction_ref,
       correction.correction_reason,
       correction.pick_status = 'withdrawn' AS correction_withdrew,
       publication.is_published,
       CASE
           WHEN returned.is_returned OR forced.is_withdrawn
             OR correction.pick_status = 'withdrawn' THEN 'withdrawn'
           WHEN publication.has_hit THEN 'hit'
           WHEN publication.all_mature_known THEN 'miss'
           WHEN publication.is_published THEN 'published'
           WHEN claim.actor_member_ref IS NOT NULL THEN 'writing'
           ELSE 'awaiting_claim'
       END AS status,
       returned.is_returned,
       p.source_kind,
       p.source_ref,
       publication.published_reads
FROM linggan_opportunity_v2_decision p
LEFT JOIN LATERAL (
    SELECT pol.own_hit_min_views
    FROM linggan_topic_pool_policy pol
    WHERE pol.domain_ref = p.domain_ref
    ORDER BY pol.version DESC
    LIMIT 1
) dom_policy ON true
LEFT JOIN LATERAL (
    SELECT c.actor_member_ref
    FROM linggan_opportunity_v2_decision c
    WHERE c.pick_ref = p.decision_ref AND c.result = 'claimed'
    ORDER BY c.decided_at, c.decision_ref
    LIMIT 1
) claim ON true
LEFT JOIN linggan_ops_member member ON member.member_ref = claim.actor_member_ref
LEFT JOIN LATERAL (
    SELECT c.decision_ref, c.correction_reason, c.pick_status
    FROM linggan_opportunity_v2_active_correction c
    WHERE c.pick_ref = p.decision_ref
    ORDER BY c.decided_at DESC, c.decision_ref DESC
    LIMIT 1
) correction ON true
CROSS JOIN LATERAL (
    SELECT count(*) > 0 AS is_published,
           coalesce(
               bool_or(
                   pp.published_ts <= statement_timestamp() - interval '7 days'
                   AND pp.view_count IS NOT NULL
                   AND pp.view_count >= coalesce(dom_policy.own_hit_min_views, 5000)
               ),
               false
           ) AS has_hit,
           count(*) > 0
               AND coalesce(
                   bool_and(
                       pp.published_ts <= statement_timestamp() - interval '7 days'
                       AND pp.view_count IS NOT NULL
                   ),
                   false
               ) AS all_mature_known,
           max(pp.view_count) AS published_reads
    FROM linggan_opportunity_v2_pick_publication pp
    WHERE pp.domain_ref = p.domain_ref
      AND pp.pick_ref = p.decision_ref
) publication
CROSS JOIN LATERAL (
    SELECT EXISTS (
        SELECT 1
        FROM linggan_opportunity_v2_backfill_lineage l
        JOIN linggan_opportunity_v2_decision u ON u.related_decision_ref = l.correction_ref
        WHERE u.result = 'undone' AND p.result = 'backfilled' AND l.pick_ref = p.decision_ref
    ) AS is_returned
) returned
CROSS JOIN LATERAL (
    SELECT EXISTS (
        SELECT 1
        FROM linggan_opportunity_v2_decision w
        WHERE w.result = 'withdrawn' AND w.pick_ref = p.decision_ref
    ) AS is_withdrawn
) forced
WHERE p.result IN ('picked', 'backfilled');
