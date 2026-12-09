WITH active_domains AS MATERIALIZED (
 SELECT a.domain_ref
 FROM linggan_topic_research_automation a JOIN observation_domain d USING(domain_ref)
 WHERE a.enabled AND d.status='active' AND ($1::uuid IS NULL OR a.domain_ref=$1)
   AND NOT EXISTS(SELECT 1 FROM linggan_ai_control c
      WHERE c.scope_key IN('global','executor','task:topic_work_research_points') AND NOT c.enabled)
   AND EXISTS(SELECT 1 FROM linggan_ai_task_setting s
      JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref
      WHERE s.task_key='topic_work_research_points' AND c.budget_mode<>'unconfigured')
), cutover AS (
 SELECT min(created_at) AS created_at FROM linggan_ai_task_config
 WHERE task_key='topic_work_research_points' AND origin='seed'
), pending AS (
 SELECT r.domain_ref,count(*) AS total FROM linggan_topic_work_research_points_request r
 JOIN linggan_ai_batch_item_control c USING(item_ref)
 WHERE c.state IN('pending','running') GROUP BY r.domain_ref
), latest_core AS MATERIALIZED (
 SELECT DISTINCT ON(work_ref) work_ref,request_ref,created_at
 FROM linggan_content_understanding_saved_core
 WHERE result IS NOT NULL AND ($2::uuid[] IS NULL OR work_ref=ANY($2))
 ORDER BY work_ref,created_at DESC,request_ref DESC
)
SELECT a.domain_ref,core.work_ref,core.request_ref AS core_request_ref,revision.revision_ref AS core_revision_ref,
 md5('topic-work-research-points:'||a.domain_ref::text||':'||core.request_ref::text||':'
     ||coalesce(revision.revision_ref::text,'base')||':'||$3)::uuid AS command_ref
FROM active_domains a JOIN linggan_material_domain_usage u USING(domain_ref)
JOIN latest_core core ON core.work_ref=u.content_public_ref
LEFT JOIN pending p ON p.domain_ref=a.domain_ref
LEFT JOIN LATERAL (
 SELECT revision_ref,created_at FROM linggan_content_understanding_core_revision
 WHERE base_request_ref=core.request_ref AND created_at<=statement_timestamp()
 ORDER BY created_at DESC,revision_ref DESC LIMIT 1
) revision ON true
CROSS JOIN cutover
WHERE u.use_kind='domain_research' AND coalesce(p.total,0)<$4
 AND coalesce(revision.created_at,core.created_at)>=cutover.created_at
 AND NOT EXISTS(SELECT 1 FROM linggan_topic_work_research_points_request r
   WHERE r.domain_ref=a.domain_ref AND r.core_request_ref=core.request_ref
     AND r.core_revision_ref IS NOT DISTINCT FROM revision.revision_ref AND r.method_version=$3)
GROUP BY a.domain_ref,core.work_ref,core.request_ref,revision.revision_ref
ORDER BY coalesce((a.domain_ref,core.request_ref)>($5::uuid,$6::uuid),true) DESC,
         a.domain_ref,core.request_ref
LIMIT $4
