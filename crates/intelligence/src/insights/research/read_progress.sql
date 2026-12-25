SELECT DISTINCT ON(d.component_key) d.component_key,d.required,n.state,n.reason,
  to_json(greatest(n.updated_at,s.started_at,s.finished_at)) AS updated_at,
  s.state AS supplier_state,s.failure_code AS supplier_failure
FROM insights_research_demand d
JOIN insights_research_need n USING(need_ref)
JOIN insights_note_semantic_profile p
  ON p.profile_ref=n.profile_ref AND p.subject_ref=n.work_ref AND p.domain_ref=n.domain_ref
JOIN insights_research_active_scope scope
  ON scope.domain_ref=n.domain_ref AND scope.policy_revision=n.policy_revision
LEFT JOIN LATERAL (
  SELECT ctl.state,ctl.failure_code,ctl.started_at,ctl.finished_at
  FROM insights_research_binding b
  JOIN linggan_ai_batch_item i ON i.item_ref=b.item_ref AND i.batch_ref=b.batch_ref
  JOIN linggan_ai_batch_item_control ctl ON ctl.item_ref=i.item_ref
  WHERE b.need_ref=n.need_ref AND b.producer_kind IN ('core','deep')
    AND b.disposition IN ('shared','produced')
  ORDER BY CASE ctl.state WHEN 'running' THEN 0 WHEN 'pending' THEN 1 ELSE 2 END,
    b.created_at DESC,b.binding_ref DESC LIMIT 1
) s ON n.state IN ('joined','queued','running')
WHERE d.request_ref=$1 AND d.source_ref=$1 AND d.source_kind='member' AND d.state='active'
  AND n.profile_ref=$2 AND n.domain_ref=$3 AND n.lane='A' AND n.target_key=n.work_ref::text
  AND d.component_key=n.question_key AND d.component_key=ANY($4)
  AND n.state NOT IN ('superseded','cancelled')
ORDER BY d.component_key,n.updated_at DESC,n.need_ref DESC
