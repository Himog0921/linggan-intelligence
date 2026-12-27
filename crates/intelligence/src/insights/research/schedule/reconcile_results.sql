INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref,target_key)
SELECT DISTINCT CASE WHEN n.lane='A' THEN 'reconcile' ELSE 'comment_result' END,
       b.item_ref::text,concat(o.state,':',o.failure_code,':',o.invocation_ref),
       $1,$2,$3,CASE WHEN n.lane='B' THEN n.target_key ELSE '' END
FROM insights_research_need n
JOIN insights_research_binding b USING(need_ref)
JOIN linggan_ai_research_item_outcome o ON o.item_ref=b.item_ref
WHERE n.profile_ref=$3 AND n.state IN ('joined','queued','running')
  AND o.state NOT IN ('pending','running')
ON CONFLICT DO NOTHING
