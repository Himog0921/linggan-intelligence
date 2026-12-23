WITH cutoff AS (
 SELECT statement_timestamp() - interval '24 hours' AS recent_since
), active_domains AS MATERIALIZED (
 SELECT a.domain_ref
 FROM linggan_topic_research_automation a JOIN observation_domain d USING(domain_ref)
 WHERE a.enabled AND d.status='active'
 AND NOT EXISTS(SELECT 1 FROM linggan_ai_control c WHERE c.scope_key IN('global','executor','task:topic_research') AND NOT c.enabled)
 AND NOT EXISTS(SELECT 1 FROM linggan_ai_task_setting s JOIN linggan_ai_task_config cfg ON cfg.task_config_ref=s.current_config_ref WHERE s.task_key='topic_research' AND cfg.budget_mode='unconfigured')
), pending_windows AS MATERIALIZED (
 SELECT DISTINCT r.domain_ref,w.window_ref,s.item_ref,w.input_refs->>'semanticRequestRef' AS semantic_ref
 FROM active_domains d JOIN linggan_topic_research_run r USING(domain_ref)
 JOIN linggan_topic_research_window w USING(run_ref)
 JOIN linggan_topic_research_stage s USING(window_ref)
 JOIN linggan_ai_batch_item i USING(item_ref) JOIN linggan_ai_batch b USING(batch_ref)
 JOIN linggan_ai_batch_item_control c USING(item_ref)
 WHERE b.kind='automatic' AND c.state IN('pending','running')
), pending AS (
 SELECT w.domain_ref,count(DISTINCT w.item_ref) AS total,
        count(DISTINCT w.window_ref) FILTER(WHERE p.accepted_at >= cutoff.recent_since) AS recent,
        count(DISTINCT w.window_ref) FILTER(WHERE w.semantic_ref IS NOT NULL
                         AND (p.accepted_at >= cutoff.recent_since) IS NOT TRUE) AS historical
 FROM pending_windows w CROSS JOIN cutoff
 LEFT JOIN linggan_comment_research_request q ON q.request_ref=w.semantic_ref::uuid
 LEFT JOIN linggan_material_comment m ON m.material_ref=q.source_ref
 LEFT JOIN linggan_material_comment_first_admission f USING(content_public_ref,comment_external_id)
 LEFT JOIN linggan_runtime_capture_package p ON p.package_ref=f.first_package_ref
 GROUP BY w.domain_ref
), latest AS (
 SELECT DISTINCT ON(r.domain_ref,r.work_ref,m.comment_external_id)
 r.domain_ref,r.request_ref,result.result,
 COALESCE(p.accepted_at >= cutoff.recent_since,false) AS recent,
 COALESCE(pending.recent,0) AS pending_recent,COALESCE(pending.historical,0) AS pending_historical
 FROM active_domains d JOIN linggan_comment_research_request r USING(domain_ref)
 JOIN linggan_comment_research_result result USING(request_ref)
 JOIN linggan_material_comment m ON m.material_ref=r.source_ref
 LEFT JOIN linggan_material_comment_first_admission f USING(content_public_ref,comment_external_id)
 LEFT JOIN linggan_runtime_capture_package p ON p.package_ref=f.first_package_ref
 LEFT JOIN pending ON pending.domain_ref=r.domain_ref
 CROSS JOIN cutoff
 WHERE result.result IS NOT NULL AND r.method_version='comment-understanding.v1'
 AND COALESCE(pending.total,0)<8
 AND EXISTS(SELECT 1 FROM insights_research_usage u WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=r.work_ref AND u.role='primary')
 ORDER BY r.domain_ref,r.work_ref,m.comment_external_id,r.created_at DESC,r.request_ref DESC
), eligible AS (
 SELECT * FROM latest WHERE jsonb_array_length(result->'signals')>0
), next_domain AS (
 -- Rotate domains before applying the page limit so each can admit history.
 SELECT domain_ref FROM eligible
 GROUP BY domain_ref
 ORDER BY COALESCE(domain_ref>$2::uuid,true) DESC,domain_ref
 LIMIT 1
), ranked AS (
 SELECT domain_ref,request_ref,recent,
        row_number() OVER(PARTITION BY domain_ref,recent ORDER BY
          COALESCE(request_ref > ($1::jsonb->domain_ref::text->>CASE
           WHEN recent THEN 'recent' ELSE 'historical' END)::uuid,true) DESC,
          request_ref) + CASE WHEN recent THEN pending_recent ELSE pending_historical END AS lane_position
 FROM eligible JOIN next_domain USING(domain_ref)
)
SELECT domain_ref,request_ref,recent FROM ranked
-- 1,2,3,5,6,7… for recent and 4,8,12… for history. Pending admissions count
-- toward the same proportions when only one queue slot becomes available.
ORDER BY CASE WHEN recent THEN lane_position+(lane_position-1)/3 ELSE lane_position*4 END,
         domain_ref,request_ref
LIMIT 48
