-- Choose the latest successful request before checking whether its source body is still current.
, current_results AS MATERIALIZED (
    SELECT DISTINCT ON (r.work_ref, original.comment_external_id)
           r.work_ref, original.comment_external_id, r.request_ref, r.created_at,
           r.source_ref, r.domain_ref, r.knowledge_cutoff AS cutoff,
           CASE WHEN r.observation_role = 'primary' THEN 'primary' ELSE 'reference' END AS observation_role,
           result.result, result.created_at AS accepted_at, original.body_text
    FROM linggan_comment_research_request r
    JOIN linggan_comment_research_result result USING (request_ref)
    JOIN linggan_material_comment original ON original.material_ref = r.source_ref
    WHERE r.method_version = 'comment-understanding.v1' AND r.domain_ref = $1
      AND result.result IS NOT NULL AND result.created_at <= $2::timestamptz
    ORDER BY r.work_ref, original.comment_external_id, r.created_at DESC, r.request_ref DESC
), qualified_results AS MATERIALIZED (
    SELECT current.*, q.author_display_name
    FROM current_results current
    JOIN qualified q ON q.content_public_ref = current.work_ref
                    AND q.comment_external_id = current.comment_external_id
    JOIN linggan_material_comment head ON head.material_ref = q.material_ref
    WHERE q.exclusion_reason IS NULL AND current.body_text IS NOT DISTINCT FROM head.body_text
), sources AS (
    SELECT source_input.request_ref, source_input.result, source_input.created_at,
           to_char(source_input.accepted_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS accepted_at,
           source_input.author_display_name, source_input.work_ref,
           to_char(source_input.cutoff AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS cutoff,
           source.comment_external_id, source.body_text, source.body_state,
           source.author_external_id, source.work_author_external_id, source.source_restricted
    FROM qualified_results source_input
    CROSS JOIN LATERAL (/*TARGET_SOURCE_SQL*/) source
)
SELECT catalog_counts.*, sources.*
FROM catalog_counts LEFT JOIN sources ON true
ORDER BY sources.created_at DESC, sources.request_ref DESC
