-- Reader-led tasks are published independently of the original work brief.
-- Admit only the latest version attached to this exact primary profile. The
-- normal graph still checks the visibility of every cited source and fragment.
WITH RECURSIVE reader_tasks AS (
    SELECT DISTINCT r.revision_ref
    FROM insights_research_event ev
    JOIN insights_research_revision r ON r.revision_ref=ev.after_ref
    JOIN insights_research_object o ON o.object_ref=r.object_ref AND o.domain_ref=ev.domain_ref
    JOIN insights_note_semantic_profile p ON p.profile_ref=ev.profile_ref AND p.domain_ref=o.domain_ref
    JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref
    WHERE ev.profile_ref=$1 AND ev.event_kind IN ('revision_accepted','projection_rechecked')
      AND p.visible AND p.source_kind='external_material' AND s.role='primary'
      AND o.kind='task' AND r.schema_version='insights-reader-task.v1' AND r.state IN ('ready','partial')
      AND NOT EXISTS(SELECT FROM insights_research_revision newer
                     WHERE newer.object_ref=r.object_ref AND newer.revision>r.revision)
), selected AS (
    SELECT revision_ref FROM reader_tasks
    UNION
    SELECT unnest($2::uuid[]) AS revision_ref
    UNION
    SELECT revision_ref FROM insights_research_brief_item WHERE profile_ref=$1
    UNION
    SELECT proposal.revision_ref FROM insights_research_brief_item task
    JOIN insights_research_object task_object ON task_object.object_ref=task.object_ref
    JOIN insights_research_revision proposal ON proposal.payload->>'task_ref'=task.object_ref::text
    JOIN insights_research_object proposal_object ON proposal_object.object_ref=proposal.object_ref
        AND proposal_object.domain_ref=task_object.domain_ref AND proposal_object.kind='proposal'
    WHERE task.profile_ref=$1 AND task.slot='task'
      AND NOT EXISTS(SELECT FROM insights_research_revision newer
          WHERE newer.object_ref=proposal.object_ref AND newer.revision>proposal.revision)
), reachable(revision_ref) AS (
    SELECT revision_ref FROM selected
    UNION
    SELECT d.upstream_revision_ref FROM reachable r
    JOIN insights_research_dependency d USING(revision_ref)
    WHERE d.upstream_revision_ref IS NOT NULL
)
SELECT r.revision_ref,r.object_ref,o.domain_ref,o.kind,r.previous_revision_ref,
       r.state,r.reason_code,r.payload,to_char(r.recorded_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS recorded_at,
       CASE WHEN EXISTS(SELECT FROM reader_tasks a WHERE a.revision_ref=r.revision_ref)
            THEN 'task' ELSE i.slot END AS slot,i.ordinal,policy.purpose,coalesce(policy.read_enabled,false) AS policy_enabled,profile_scope.role AS profile_role,
       CASE WHEN EXISTS(SELECT FROM insights_research_brief_item active
                WHERE active.profile_ref=$1 AND active.revision_ref=r.revision_ref) THEN true
            WHEN o.kind IN ('proposal','material','judgment') OR r.schema_version='insights-reader-task.v1' THEN NOT EXISTS(
                SELECT FROM insights_research_revision current
                WHERE current.object_ref=r.object_ref AND current.revision>r.revision)
            ELSE profile_scope.role IS NOT NULL
       END AS is_current,
       prior.payload AS previous_payload,
       (SELECT coalesce(jsonb_agg(DISTINCT d.evidence_ref) FILTER (WHERE d.evidence_ref IS NOT NULL),'[]')
        FROM insights_research_dependency d WHERE d.revision_ref=prior.revision_ref) AS previous_evidence,
       coalesce((SELECT jsonb_agg(jsonb_build_object('fragment_key',d.fragment_key,
                  'group_key',d.group_key,'role',d.role,'use_kind',d.use_kind,
                  'evidence_ref',d.evidence_ref,'upstream_revision_ref',d.upstream_revision_ref)
                  ORDER BY d.fragment_key,d.group_key,d.edge_ref)
            FROM insights_research_dependency d WHERE d.revision_ref=r.revision_ref),'[]') AS dependencies
FROM reachable
JOIN insights_research_revision r USING(revision_ref)
JOIN insights_research_object o USING(object_ref)
LEFT JOIN insights_research_brief_item i ON i.profile_ref=$1 AND i.revision_ref=r.revision_ref
LEFT JOIN insights_research_revision prior ON prior.revision_ref=r.previous_revision_ref
LEFT JOIN LATERAL (
    SELECT purpose,read_enabled FROM insights_research_policy_revision p
    WHERE p.domain_ref=o.domain_ref ORDER BY revision DESC LIMIT 1
) policy ON true
LEFT JOIN LATERAL (
    SELECT min(s.role) AS role FROM insights_research_brief_item active
    JOIN insights_note_semantic_profile p USING(profile_ref)
    JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref
    WHERE active.revision_ref=r.revision_ref AND p.visible AND p.source_kind='external_material'
      AND p.evaluation_ref IS NOT NULL AND p.domain_ref=o.domain_ref
) profile_scope ON true
ORDER BY i.slot,i.ordinal,r.object_ref
