WITH work AS (
 SELECT p.subject_ref,p.domain_ref,e.facts FROM insights_note_semantic_profile p
 JOIN insights_semantic_evaluation e USING(evaluation_ref) WHERE p.profile_ref=$1
), current_comments AS (
 SELECT DISTINCT ON(c.comment_external_id) c.comment_external_id,c.material_ref
 FROM work w JOIN linggan_material_comment c ON c.content_public_ref=w.subject_ref
 JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE nullif(btrim(c.comment_external_id),'') IS NOT NULL
 AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction r WHERE r.content_public_ref=w.subject_ref
     AND r.comment_external_id IN (c.comment_external_id,c.root_comment_external_id,c.parent_comment_external_id))
 ORDER BY c.comment_external_id,linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
          c.created_at DESC,c.material_ref DESC
), targets AS (
 SELECT DISTINCT ON(n.target_key) n.target_key,n.state,t.state AS processed
 FROM insights_research_need n JOIN current_comments c ON c.comment_external_id=n.target_key
 AND c.material_ref::text=n.detail->>'source_ref'
 -- Pausing incremental consumption does not erase accepted reviews from the current policy.
 JOIN insights_research_policy_revision s ON s.domain_ref=n.domain_ref AND s.revision=n.policy_revision
 AND s.read_enabled AND s.purpose='operating'
 AND NOT EXISTS(SELECT FROM insights_research_policy_revision newer
                WHERE newer.domain_ref=s.domain_ref AND newer.revision>s.revision)
 LEFT JOIN LATERAL (
   SELECT t.state FROM insights_comment_b_unit_target t JOIN insights_comment_b_unit u USING(unit_ref)
   WHERE t.need_ref=n.need_ref AND u.stage='comment'
    AND ((u.origin IN ('legacy','codex_session') AND t.source_ref=c.material_ref)
      OR (u.origin='production' AND insights_comment_b_same_source(t.source_ref,c.material_ref)
       AND (t.state NOT IN ('accepted','needs_context') OR EXISTS(
            SELECT FROM insights_research_dispatch_receipt receipt
            WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned'))))
   ORDER BY u.created_at DESC,u.unit_ref DESC LIMIT 1
 ) t ON true
 WHERE n.profile_ref=$1 AND n.lane='B' AND n.state NOT IN ('superseded','cancelled','blocked')
 ORDER BY n.target_key,n.updated_at DESC,n.need_ref DESC
)
SELECT jsonb_build_object(
 'platform_total',w.facts->>'comment_count',
 'collected',(SELECT nullif(count(*),0) FROM current_comments),
 'sampled',w.facts->'sampled_comment_count',
 'input_targets',NULLIF(count(t.target_key),0),
 'reviewed',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE processed IN ('accepted','needs_context')) END,
 'usable',NULL,'recognizable_readers',NULL,'same_topic_support',NULL,
 'waiting_context',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE t.state='waiting' OR processed='needs_context') END,
 'failed',CASE WHEN count(t.target_key)>0 THEN count(*) FILTER(WHERE t.state='failed' OR processed='failed') END
) FROM work w LEFT JOIN targets t ON true GROUP BY w.facts
