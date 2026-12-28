INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,work_ref,profile_ref,target_key)
SELECT DISTINCT CASE WHEN $5::text IS NULL THEN 'comment_scope' ELSE 'comment_context' END,
       $1::uuid::text,'1',$2,$3,$4,target_key
FROM insights_research_need
WHERE profile_ref=$4 AND lane='B' AND state NOT IN ('superseded','cancelled')
  AND ($5::text IS NULL OR (target_key<>$5 AND (
       (detail->>'parent_key'=$5 AND
        (detail->>'context_requirement'='parent' OR detail->'legacy' IS NOT NULL))
       OR ($6::boolean AND detail->>'root_key'=$5)
  )))
UNION
SELECT 'evidence_context',$1::uuid::text,'1',$2,$3,$4,e.stable_key
FROM insights_research_source_version e
JOIN linggan_material_comment c ON c.material_ref=e.source_ref AND c.content_public_ref=$3
WHERE $5::text IS NOT NULL AND e.source_domain_ref=$2 AND e.content_public_ref=$3 AND e.kind='comment'
  AND e.locator->>'context_version' IS NOT NULL
  AND linggan_material_confirmed_reply_target(c.parent_comment_external_id,
      c.root_comment_external_id,c.parent_identity_source_field)=$5
ON CONFLICT DO NOTHING
