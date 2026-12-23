-- Group frozen Core identities once so each candidate does not rescan all windows.
repeated_cores AS MATERIALIZED (
    SELECT r.domain_ref, w.work_ref, w.input_refs#>>'{coverage,coreRef}' AS core_ref
    FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref)
    WHERE w.input_refs->>'methodVersion'=$2
    GROUP BY 1,2,3 HAVING count(*)>1
), full_domains AS (
    SELECT r.domain_ref FROM linggan_topic_research_run r
    JOIN linggan_topic_research_window w USING(run_ref)
    JOIN linggan_topic_research_stage s USING(window_ref)
    JOIN linggan_ai_batch_item i USING(item_ref)
    JOIN linggan_ai_batch b USING(batch_ref)
    JOIN linggan_ai_batch_item_control c USING(item_ref)
    WHERE b.kind='automatic' AND c.state IN ('pending','running')
      AND i.input_ref->>'collectionRunRef' IS NOT DISTINCT FROM $4::uuid::text
    GROUP BY r.domain_ref HAVING count(DISTINCT s.item_ref)>=8
)
SELECT r.domain_ref, w.work_ref, w.window_ref,
       (w.input_refs#>>'{coverage,coreRef}')::uuid AS core_ref,
       md5('topic-auto-retry:'||w.window_ref::text)::uuid AS command_ref
FROM linggan_topic_research_window w
JOIN linggan_topic_research_run r USING(run_ref)
JOIN linggan_topic_research_automation a ON a.domain_ref=r.domain_ref AND a.enabled
JOIN observation_domain d ON d.domain_ref=r.domain_ref AND d.status='active'
JOIN linggan_topic_research_stage s ON s.window_ref=w.window_ref AND s.stage_number=0
JOIN linggan_ai_batch_item i USING(item_ref)
JOIN linggan_ai_batch b USING(batch_ref)
JOIN linggan_ai_batch_item_control control USING(item_ref)
JOIN linggan_topic_research_window_outcome c ON c.window_ref=w.window_ref AND c.item_ref=s.item_ref
LEFT JOIN reentry ON reentry.item_ref=s.item_ref
LEFT JOIN linggan_topic_research_stage_result receipt ON receipt.item_ref=s.item_ref
LEFT JOIN linggan_model_invocation invocation ON invocation.invocation_ref=c.invocation_ref
JOIN LATERAL (
    SELECT request_ref FROM linggan_content_understanding_saved_core
    WHERE work_ref=w.work_ref AND result IS NOT NULL
    ORDER BY created_at DESC,request_ref DESC LIMIT 1
) current_core ON current_core.request_ref::text=w.input_refs#>>'{coverage,coreRef}'
WHERE r.domain_ref NOT IN (SELECT domain_ref FROM full_domains)
 AND EXISTS(SELECT 1 FROM insights_research_usage allowed WHERE allowed.domain_ref=r.domain_ref AND allowed.content_public_ref=w.work_ref AND allowed.role='primary')
  AND ($1::uuid IS NULL OR w.window_ref=$1)
  AND ($3::uuid IS NULL OR w.window_ref>$3)
  AND i.input_ref->>'collectionRunRef' IS NOT DISTINCT FROM $4::uuid::text
  AND ($5::uuid IS NULL OR (r.domain_ref=$5 AND w.work_ref=ANY($6::uuid[])))
  AND w.input_refs->>'inputContract'='topic-map.core-source.v1'
  AND w.input_refs->>'methodVersion'=$2
  AND w.input_refs->>'executionMode'='single_pass'
  -- Definition reassessment still owns its own recovery.
  AND NOT (w.input_refs ? 'definitionReassessment')
  AND b.kind='automatic'
  AND (
      reentry.item_ref IS NOT NULL OR
      (c.state='failed' AND invocation.dispatch_state='started' AND (
        (c.failure_code IN ('ai_output_invalid','topic_assignment_unit_invalid')
         AND c.invocation_ref=receipt.invocation_ref AND receipt.failure_code=c.failure_code
         AND invocation.state='failed' AND invocation.failure_code=c.failure_code)
        OR (c.failure_code IN ('topic_assignment_source_invalid','topic_assignment_source_missing')
         AND EXISTS(SELECT 1 FROM linggan_topic_assignment_window_failure failure
             WHERE failure.window_ref=w.window_ref AND failure.invocation_ref=c.invocation_ref
               AND failure.failure_code=c.failure_code)
         AND (invocation.state='succeeded'
              OR (invocation.state='failed' AND invocation.failure_code='topic_assignment_source_invalid')))))
      OR
      (c.state='skipped' AND c.failure_code='ai_input_limit_before_dispatch'
       AND control.attempt_count=0 AND c.invocation_ref IS NULL AND receipt.item_ref IS NULL
       AND w.input_refs->>'singlePassPacketVersion' IS NULL)
  )
  AND c.finished_at<=scope_001_now()-interval '1 minute'
  AND NOT EXISTS (
      SELECT 1 FROM linggan_ai_control WHERE scope_key IN
          ('global','executor','task:topic_research') AND NOT enabled
  )
  -- Only the latest attempt may recover a genuine catalog race. Invalid output still
  -- has the original one-retry ceiling, regardless of other attempts for this Core.
  AND (reentry.item_ref IS NOT NULL AND NOT EXISTS (
      SELECT FROM linggan_topic_research_window newer
      JOIN linggan_topic_research_run newer_run USING(run_ref)
      WHERE newer_run.domain_ref=r.domain_ref AND newer.work_ref=w.work_ref
        AND newer.input_refs#>>'{coverage,coreRef}'=w.input_refs#>>'{coverage,coreRef}'
        AND (newer.created_at,newer.window_ref)>(w.created_at,w.window_ref)
  ) OR NOT EXISTS (
      SELECT 1 FROM repeated_cores other
      WHERE other.domain_ref=r.domain_ref AND other.work_ref=w.work_ref
        AND other.core_ref=w.input_refs#>>'{coverage,coreRef}'
  ))
ORDER BY w.window_ref
LIMIT 4
