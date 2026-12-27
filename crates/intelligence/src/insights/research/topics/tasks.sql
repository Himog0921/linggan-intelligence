-- First select structured tasks from active operating scopes. Resolve their
-- actual fragment proofs in the reader before counts or fields are returned.
WITH candidates AS MATERIALIZED (
    SELECT DISTINCT insights_reading_task_topic(o.domain_ref, r.payload) AS topic_ref,
           r.revision_ref, r.origin, r.actor_ref, p.profile_ref, p.domain_ref,
           concat_ws(' ',r.payload->>'reader',r.payload->>'scene',
                r.payload->>'decision',r.payload->>'answer_scope') AS search_text
    FROM insights_research_object o
    JOIN insights_research_revision r USING(object_ref)
    JOIN insights_research_event ev ON ev.after_ref=r.revision_ref AND ev.domain_ref=o.domain_ref
         AND ev.event_kind IN ('revision_accepted','projection_rechecked')
    JOIN insights_note_semantic_profile p ON p.profile_ref=ev.profile_ref AND p.domain_ref=o.domain_ref
         AND p.visible AND p.source_kind='external_material'
    JOIN insights_semantic_evaluation e USING(evaluation_ref)
    JOIN insights_external_scope s ON s.domain_ref=p.domain_ref AND s.content_public_ref=p.subject_ref AND s.role='primary'
    JOIN LATERAL (
        SELECT purpose,read_enabled FROM insights_research_policy_revision policy
        WHERE policy.domain_ref=o.domain_ref ORDER BY revision DESC LIMIT 1
    ) policy ON policy.purpose='operating' AND policy.read_enabled
    WHERE o.kind='task' AND o.domain_ref=ANY($1) AND e.computed_at<=scope_001_now()
      AND r.state IN ('ready','partial','stale')
      AND r.payload ?& ARRAY['reader','scene','decision','answer_scope']
      AND (r.schema_version='insights-reader-task.v1' OR EXISTS(
           SELECT FROM insights_research_brief_item b
           WHERE b.profile_ref=p.profile_ref AND b.slot='task' AND b.revision_ref=r.revision_ref))
      AND NOT EXISTS(SELECT FROM insights_research_revision newer
                     WHERE newer.object_ref=r.object_ref AND newer.revision>r.revision)
), page AS (
    SELECT topic_ref FROM candidates
    LEFT JOIN insights_topic_bookmark b USING(topic_ref)
    WHERE topic_ref IS NOT NULL AND ($2::uuid[] IS NULL OR topic_ref=ANY($2))
        AND ($3::uuid IS NULL OR profile_ref=$3)
        AND (NOT $4 OR b.member_ref=$5)
        AND ($6::uuid IS NULL OR topic_ref>$6)
    GROUP BY topic_ref
    ORDER BY max((SELECT count(*) FROM unnest($8::text[]) terms(term)
        WHERE strpos(search_text,term)>0)) DESC,topic_ref LIMIT $7
)
SELECT c.*, b.member_ref IS NOT NULL AS bookmarked
FROM candidates c JOIN page USING(topic_ref)
LEFT JOIN insights_topic_bookmark b ON b.topic_ref=c.topic_ref AND b.member_ref=$5
ORDER BY topic_ref, c.revision_ref, c.profile_ref
