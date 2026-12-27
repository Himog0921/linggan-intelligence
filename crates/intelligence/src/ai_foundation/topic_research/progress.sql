-- One snapshot for the full-domain counts and the most recent runs with observable stages.
WITH observed_stages AS MATERIALIZED (
 SELECT w.run_ref, r.created_at, s.window_ref, s.item_ref, s.stage_number,
        COALESCE(own.state,original.state) AS state,
        CASE WHEN own.window_ref IS NOT NULL THEN own.failure_code ELSE original.failure_code END AS failure_code,
        original.wait_reason
 FROM linggan_topic_research_stage s
 JOIN linggan_topic_research_window w USING(window_ref)
 JOIN linggan_topic_research_run r USING(run_ref)
 JOIN linggan_ai_research_item_outcome original USING(item_ref)
 LEFT JOIN linggan_topic_assignment_unit_window membership USING(window_ref)
 LEFT JOIN linggan_topic_research_window_outcome own ON own.window_ref=membership.window_ref
 WHERE r.domain_ref=$1
), assignments AS (
 SELECT jsonb_build_object(
   'pendingStageCount', count(*) FILTER (WHERE state IN ('pending','running')),
   'succeededStageCount', count(*) FILTER (WHERE state='succeeded'),
   'failedStageCount', count(*) FILTER (WHERE state='failed' OR
      (state='skipped' AND failure_code IS DISTINCT FROM 'topic_assignment_not_required'))
 ) AS counts FROM observed_stages
), eligible AS MATERIALIZED (
 SELECT c.*, b.task_key, b.batch_ref, schedule.next_attempt_at
 FROM observed_stages c
 JOIN linggan_ai_batch_item item USING(item_ref)
 JOIN linggan_ai_batch b USING(batch_ref)
 JOIN linggan_ai_batch_item_control schedule USING(item_ref)
), latest AS MATERIALIZED (
 SELECT DISTINCT run_ref, created_at FROM eligible
 ORDER BY created_at DESC, run_ref DESC LIMIT 30
), details AS (
 SELECT c.run_ref,
        count(DISTINCT w.window_ref) AS windows,
        bool_and(w.input_refs->>'executionMode'='single_pass') AS single_pass,
        count(*) FILTER (WHERE c.state='succeeded') AS succeeded,
        count(*) FILTER (WHERE c.state='failed' OR (c.state='skipped'
            AND c.failure_code IS DISTINCT FROM 'topic_assignment_not_required')) AS failed,
        count(*) FILTER (WHERE c.state IN ('pending','running')) AS pending,
        jsonb_agg(jsonb_build_object(
            'windowRef',w.window_ref, 'workRef',w.work_ref,
            'stageNumber',c.stage_number, 'taskKey',c.task_key,
            'sourceCount',(SELECT count(*) FROM linggan_topic_research_stage same_item
                           WHERE same_item.item_ref=c.item_ref),
            'state',c.state, 'failureCode',c.failure_code,
            'waitReason',c.wait_reason, 'nextAttemptAt',c.next_attempt_at,
            'researchFailure',result.core_json->>'researchFailure',
            'rejectedUnitCount',CASE WHEN w.input_refs->>'executionMode'='single_pass'
                THEN coalesce(jsonb_array_length(result.core_json->'rejectedUnits'),0)
                ELSE 0 END,
            'batchRef',c.batch_ref
        ) ORDER BY w.window_ref,c.stage_number) AS stages
 FROM eligible c
 JOIN latest USING(run_ref)
 JOIN linggan_topic_research_window w USING(window_ref)
 LEFT JOIN linggan_topic_research_result result USING(window_ref)
 GROUP BY c.run_ref
), receipts AS MATERIALIZED (
 SELECT r.work_ref, c.state, r.request_ref, r.created_at, result.research_points IS NOT NULL AS usable
 FROM linggan_topic_work_research_points_request r
 JOIN linggan_ai_research_item_outcome c USING(item_ref)
 LEFT JOIN linggan_topic_work_research_points_result result USING(request_ref)
 WHERE r.domain_ref=$1
), latest_points AS (
 SELECT DISTINCT ON(work_ref) work_ref,state,usable
 FROM receipts ORDER BY work_ref,created_at DESC,request_ref DESC
), points AS (
 SELECT jsonb_build_object(
   'pendingStageCount',count(*) FILTER (WHERE state IN ('pending','running')),
   'succeededStageCount',count(*) FILTER (WHERE usable AND state='succeeded'),
   'failedStageCount',count(*) FILTER (WHERE state IN ('failed','skipped')),
   'completedReceiptCount',(SELECT count(*) FROM receipts WHERE usable)
 ) AS counts FROM latest_points
)
SELECT assignments.counts, points.counts, coalesce((
 SELECT jsonb_agg(jsonb_build_object(
    'runRef',r.run_ref,
    'executionMode',CASE WHEN d.single_pass THEN 'single_pass' ELSE 'legacy_four_stage' END,
    'workRefs',r.work_refs, 'createdAt',r.created_at::text, 'windowCount',d.windows,
    'succeededStageCount',d.succeeded, 'failedStageCount',d.failed,
    'pendingStageCount',d.pending, 'stages',d.stages
 ) ORDER BY r.created_at DESC,r.run_ref DESC)
 FROM details d JOIN linggan_topic_research_run r USING(run_ref)
),'[]'::jsonb)
FROM assignments CROSS JOIN points
