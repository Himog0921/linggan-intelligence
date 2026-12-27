SELECT p.profile_ref,p.subject_ref,
       (live.role IS NOT NULL AND p.visible) AS visible,live.role,
       tracked.material_bases,tracked.last_changed,tracked.has_comments
FROM insights_note_semantic_profile p
LEFT JOIN insights_external_scope live ON live.domain_ref=p.domain_ref AND live.content_public_ref=p.subject_ref
CROSS JOIN LATERAL (
   SELECT array_agg(DISTINCT n.input_basis) FILTER(WHERE n.lane='A') AS material_bases,
          max(updated_at)::text AS last_changed,bool_or(n.lane='B') AS has_comments
   FROM insights_research_need n
   WHERE n.profile_ref=p.profile_ref
     AND n.state NOT IN ('superseded','cancelled','blocked')
) tracked
WHERE p.domain_ref=$1 AND p.source_kind='external_material'
  AND ($2::uuid IS NULL OR p.subject_ref>$2)
  AND tracked.last_changed IS NOT NULL
ORDER BY p.subject_ref LIMIT $3
