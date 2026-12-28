SELECT p.profile_ref,p.subject_ref AS work_ref,coverage.component_count,
 EXISTS (SELECT FROM insights_research_change c
     WHERE c.domain_ref=p.domain_ref AND c.work_ref=p.subject_ref
       AND ((c.source_kind='profile' AND starts_with(c.event_version,'d3-history.v1:'))
         OR (c.source_kind='history_work' AND starts_with(c.event_version,'history-work.v1:')))) AS registered
FROM insights_note_semantic_profile p
JOIN insights_external_scope x ON x.domain_ref=p.domain_ref AND x.content_public_ref=p.subject_ref
JOIN insights_semantic_evaluation f USING(evaluation_ref)
JOIN insights_research_active_scope a ON a.domain_ref=p.domain_ref AND a.purpose='operating'
CROSS JOIN LATERAL (
 SELECT count(DISTINCT n.question_key) AS component_count
 FROM insights_research_need n JOIN insights_research_demand d USING(need_ref)
 WHERE n.profile_ref=p.profile_ref AND n.domain_ref=p.domain_ref AND n.policy_revision=a.policy_revision
   AND n.lane='A' AND n.question_key IN ('conclusion','construction')
   AND n.state NOT IN ('cancelled','superseded')
   AND d.source_kind='auto' AND d.state='active'
) coverage
WHERE p.domain_ref=$1 AND p.visible AND p.source_kind='external_material'
  AND x.role='primary' AND f.facts->'channel_a_auto'='true'::jsonb
  AND ($2::uuid[] IS NULL OR p.profile_ref=ANY($2))
ORDER BY f.computed_at DESC,p.subject_ref;
