-- Authorize the current operating scope before looking at a material or its uses.
-- Coarse text match only reduces the proof work. A hit must match a live public field.
SELECT m.revision_ref, p.profile_ref, b.object_ref IS NOT NULL AS bookmarked,
       rd.title,rd.original_url,
       related.tasks, related.task_topics
FROM insights_research_revision m
JOIN insights_research_object o ON o.object_ref=m.object_ref AND o.kind='material'
JOIN insights_research_event ev ON ev.after_ref=m.revision_ref AND ev.domain_ref=o.domain_ref
    AND ev.event_kind IN ('revision_accepted','projection_rechecked')
JOIN insights_note_semantic_profile p ON p.profile_ref=ev.profile_ref AND p.domain_ref=o.domain_ref
    AND p.visible AND p.source_kind='external_material'
JOIN insights_semantic_evaluation e ON e.evaluation_ref=p.evaluation_ref AND e.computed_at<=scope_001_now()
JOIN insights_external_scope s ON s.content_public_ref=p.subject_ref AND s.domain_ref=p.domain_ref AND s.role='primary'
JOIN LATERAL (SELECT purpose,read_enabled FROM insights_research_policy_revision pr
              WHERE pr.domain_ref=o.domain_ref ORDER BY revision DESC LIMIT 1) policy
    ON policy.read_enabled AND policy.purpose='operating'
CROSS JOIN LATERAL (
    SELECT coalesce(array_agg(t.revision_ref ORDER BY t.revision_ref),'{}'::uuid[]) AS tasks,
           jsonb_object_agg(t.revision_ref,insights_reading_task_topic(o2.domain_ref,t.payload)) AS task_topics
    FROM insights_research_revision t
    JOIN insights_research_object o2 ON o2.object_ref=t.object_ref
        AND o2.kind='task' AND o2.domain_ref=p.domain_ref
    WHERE t.schema_version='insights-reader-task.v1' AND t.state='ready'
      AND (t.payload->>'material_ref'=m.object_ref::text
           OR EXISTS(SELECT FROM insights_research_dependency edge
                     WHERE edge.revision_ref=t.revision_ref
                       AND m.payload->'source_refs' ? (edge.evidence_ref::text)))
      AND NOT EXISTS(SELECT FROM insights_research_revision n
                     WHERE n.object_ref=t.object_ref AND n.revision>t.revision)
) related
LEFT JOIN insights_reader_bookmark b ON b.object_ref=o.object_ref AND b.member_ref=$1 AND b.removed_at IS NULL
LEFT JOIN LATERAL (SELECT title,original_url FROM insights_reading r WHERE r.profile_ref=p.profile_ref LIMIT 1) rd ON true
WHERE m.schema_version='insights-reader-material.v1' AND m.state IN ('ready','partial')
  AND NOT EXISTS(SELECT FROM insights_research_revision newer
                 WHERE newer.object_ref=m.object_ref AND newer.revision>m.revision)
  AND p.domain_ref=ANY($2) AND ($3::uuid IS NULL OR p.profile_ref=$3)
  AND ($9::uuid[] IS NULL OR EXISTS (
         SELECT FROM insights_research_dependency d
         WHERE d.revision_ref=m.revision_ref AND d.evidence_ref=ANY($9)))
  AND ($4::uuid IS NULL OR m.object_ref=$4)
  AND (NOT $5 OR b.object_ref IS NOT NULL)
  AND ($6::timestamptz IS NULL OR (m.recorded_at,m.revision_ref)<($6::timestamptz,$7::uuid))
  AND ($8::text IS NULL OR strpos(lower(m.payload::text),lower($8))>0 OR strpos(lower(rd.title),lower($8))>0
       OR EXISTS(SELECT FROM insights_research_revision use_case
                 WHERE use_case.revision_ref=ANY(related.tasks)
                   AND strpos(lower(use_case.payload::text),lower($8))>0))
ORDER BY m.recorded_at DESC,m.revision_ref DESC LIMIT 48
