-- Extend the shared synthetic catalog with V2 research and a repeatable 37-card input.
CREATE TEMP TABLE v2_refresh_seed ON COMMIT DROP AS
SELECT problem_no, comment_id, likes,
       md5('v2-definition:' || problem_no)::uuid AS definition_ref,
       md5('v2-problem:' || problem_no)::uuid AS problem_ref,
       md5('v2-request:' || comment_id)::uuid AS request_ref
FROM (
    VALUES (1, 'c-work-0-201', 10), (1, 'c-work-0-202', 50), (1, 'c-work-1-201', 30)
    UNION ALL
    SELECT problem_no, 'c-work-0-' || (300 + problem_no * 3 + voice_no), voice_no
    FROM generate_series(2, 37) AS problem_no CROSS JOIN generate_series(0, 2) AS voice_no
    UNION ALL
    SELECT 3, 'c-work-0-' || extra, 0 FROM generate_series(501, 505) AS extra
) AS voices(problem_no, comment_id, likes);

-- These upstream synthetic records stand in for successful calls. New migration and all
-- projection and refresh writes still exercise normal PostgreSQL constraints and triggers.
SET LOCAL session_replication_role = replica;
UPDATE linggan_material_comment c SET body_text = 'Synthetic parent voice', body_state = 'KNOWN',
    author_external_id = CASE c.comment_external_id
                              WHEN 'c-work-0-202' THEN 'commenter-work-0-201'
                              WHEN 'c-work-0-505' THEN 'commenter-work-0-309'
                              ELSE c.author_external_id END
FROM v2_refresh_seed s WHERE c.comment_external_id = s.comment_id;
INSERT INTO linggan_model_entry(model_ref, connection_version_ref, model_id, origin)
VALUES (md5('v2-model')::uuid, md5('v2-connection')::uuid, 'synthetic-v2-model', 'manual');
INSERT INTO linggan_model_invocation(
    invocation_ref, connection_version_ref, model_ref, operation, request_hash, state,
    reserved_tokens, charged_tokens, task_key, task_config_ref, budget_day, usage_state, dispatch_state, finished_at
)
SELECT md5('v2-invocation')::uuid, md5('v2-connection')::uuid, md5('v2-model')::uuid,
       'analyze', repeat('a', 64), 'succeeded', 1, 1, 'comment_understanding',
       current_config_ref, '2026-11-09', 'unknown_reserved', 'started', '2026-11-09T00:00:00Z'
FROM linggan_ai_task_setting WHERE task_key = 'comment_understanding';

INSERT INTO linggan_comment_research_request(
    request_ref, command_ref, domain_ref, work_ref, source_ref, observation_role, knowledge_cutoff,
    input_hash, input_fingerprint, task_config_ref, batch_ref, method_version, created_at
)
SELECT s.request_ref, gen_random_uuid(), '00000000-0000-4000-8000-000000000001',
       c.content_public_ref, c.material_ref, 'primary', '2026-11-09T00:00:00Z', repeat('b',64), repeat('c',64),
       config.current_config_ref, gen_random_uuid(), 'comment-understanding.v1', '2026-11-09T00:00:00Z'
FROM v2_refresh_seed s JOIN linggan_material_comment c ON c.comment_external_id = s.comment_id
CROSS JOIN linggan_ai_task_setting config WHERE config.task_key = 'comment_understanding';

INSERT INTO linggan_comment_problem_definition(
    definition_ref, problem_ref, domain_ref, label, goal, barrier, source_request_ref,
    source_signal_ordinal, origin_invocation_ref, created_at
)
SELECT DISTINCT ON (problem_no) definition_ref, problem_ref, '00000000-0000-4000-8000-000000000001',
       'Synthetic problem ' || problem_no, 'Goal', 'Barrier', request_ref, 0,
       md5('v2-invocation')::uuid, '2026-11-09T00:00:00Z'
FROM v2_refresh_seed ORDER BY problem_no, comment_id;

SET LOCAL session_replication_role = origin;
INSERT INTO linggan_comment_research_result (request_ref, invocation_ref, result, created_at)
SELECT request_ref, md5('v2-invocation')::uuid, '{}', '2026-11-09T00:00:00Z'
FROM v2_refresh_seed WHERE comment_id <> 'c-work-0-505';

INSERT INTO linggan_comment_problem_membership (
    request_ref, signal_ordinal, definition_ref, origin_invocation_ref, created_at
)
SELECT request_ref, 0, definition_ref, md5('v2-invocation')::uuid, '2026-11-09T00:00:00Z'
FROM v2_refresh_seed WHERE comment_id <> 'c-work-0-505';

INSERT INTO linggan_comment_clean_cache (
    source_ref, cleaner_version, raw_sha256, research_text, clean_state, clean_reasons, created_at
)
SELECT c.material_ref, 'comment-clean.v2', repeat('a', 64), c.body_text, 'direct', '[]', '2026-11-09T00:00:00Z'
FROM v2_refresh_seed s JOIN linggan_material_comment c ON c.comment_external_id = s.comment_id;

INSERT INTO linggan_material_comment_engagement (
    material_ref, like_count, like_count_state, parser_version, created_at
)
SELECT c.material_ref, s.likes, 'KNOWN', 'comment-like.v1', '2026-11-09T00:00:00Z'
FROM v2_refresh_seed s JOIN linggan_material_comment c ON c.comment_external_id = s.comment_id
ON CONFLICT (material_ref) DO NOTHING;

INSERT INTO linggan_material_comment_platform_time (
    content_public_ref, comment_external_id, published_at, precision, source_package_ref,
    protocol_version, created_at, source_kind
)
SELECT c.content_public_ref, c.comment_external_id,
       CASE c.comment_external_id WHEN 'c-work-0-201' THEN '2026-10-01T00:00:00Z'::timestamptz
                                 WHEN 'c-work-0-309' THEN '2026-10-01T00:00:00Z'::timestamptz
                                 WHEN 'c-work-0-505' THEN '2026-10-11T00:01:45Z'::timestamptz
                                 WHEN 'c-work-1-201' THEN '2026-11-05T00:00:00Z'::timestamptz
                                 ELSE '2026-10-10T16:00:00Z'::timestamptz END,
       CASE WHEN c.comment_external_id = 'c-work-0-312' THEN 'day' ELSE 'millisecond' END,
       c.package_ref, 1, '2026-11-09T00:00:00Z',
       CASE WHEN c.comment_external_id = 'c-work-0-312' THEN 'display_full_date' ELSE 'epoch' END
FROM linggan_material_comment c
WHERE c.comment_external_id IN (
    'c-work-0-201', 'c-work-1-201', 'c-work-0-312', 'c-work-0-313', 'c-work-0-309', 'c-work-0-505'
);

-- Force one projected v1 problem to use a different ID from the comment research identity.
INSERT INTO linggan_opportunity_problem (problem_ref, source_ref, source_definition_ref, domain_ref, label)
SELECT md5('different-v1-id')::uuid, problem_ref, definition_ref, domain_ref, label
FROM linggan_comment_problem_definition WHERE problem_ref = md5('v2-problem:1')::uuid;
