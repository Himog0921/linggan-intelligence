-- Appended to the shared catalog qualification and comment-like CTEs.
formal AS MATERIALIZED (
    SELECT c.problem_ref FROM linggan_comment_problem_current c
    JOIN linggan_comment_problem_definition definition USING (definition_ref)
    WHERE c.domain_ref = $1 AND c.state = 'formal' AND definition.origin_invocation_ref IS NOT NULL
), projected AS MATERIALIZED (
    SELECT source.*
    FROM linggan_opportunity_v2_mention_source source JOIN formal USING (problem_ref)
    WHERE source.domain_ref = $1
), projection_ready AS MATERIALIZED (
    -- A result can commit between the worker's projection and refresh transactions.
    -- Keep the old generation until every current formal support pair has a projection.
    SELECT NOT EXISTS (
        SELECT 1 FROM linggan_comment_problem_support s JOIN formal USING (problem_ref)
        WHERE s.domain_ref = $1 AND NOT EXISTS (
            SELECT 1 FROM projected p
            WHERE (p.problem_ref, p.content_ref, p.comment_external_id)
                = (s.problem_ref, s.work_ref, s.comment_external_id)
        )
    ) AS ready
), eligible AS MATERIALIZED (
    SELECT content_ref, comment_external_id, coalesce(period_anchor_at, first_observed_at) AS commented_at
    FROM linggan_opportunity_comment_eligibility($1, $2::timestamptz, 'Asia/Shanghai', 'comment_published')
    WHERE exclusion_reason IS NULL
       -- Missing platform time precedes the observed-time and self-comment exclusions in
       -- the shared selector. Preserve those two checks when accepting the fallback.
       OR (exclusion_reason = 'comment_time_unknown' AND first_observed_at IS NOT NULL
           AND (commenter_external_id IS NULL OR commenter_external_id <> work_author_external_id))
), mentions AS MATERIALIZED (
    SELECT source.problem_ref, source.content_ref, source.comment_external_id,
           source.source_material_ref, source.commenter_hash, eligible.commented_at
    FROM projected source
    JOIN eligible USING (content_ref, comment_external_id)
    WHERE source.excluded_reason IS DISTINCT FROM 'marketing'
), first_mentions AS (
    SELECT problem_ref, min(commented_at) AS first_at
    FROM mentions WHERE commenter_hash IS NOT NULL
    GROUP BY problem_ref, commenter_hash
), people AS (
    SELECT problem_ref, count(*) AS total,
           count(*) FILTER (
               WHERE first_at >= $2::timestamptz - make_interval(secs => $6::integer * 86400)
                 AND first_at <= $2::timestamptz
           ) AS recent_new
    FROM first_mentions GROUP BY problem_ref
), involved AS (
    SELECT problem_ref, count(DISTINCT content_ref) AS works FROM mentions GROUP BY problem_ref
), live_voices AS MATERIALIZED (
    SELECT DISTINCT ON (m.problem_ref, m.content_ref, m.comment_external_id)
           m.problem_ref, m.content_ref, m.comment_external_id, m.source_material_ref,
           likes.like_count, m.commented_at
    FROM mentions m
    JOIN qualified q ON (q.content_public_ref, q.comment_external_id) = (m.content_ref, m.comment_external_id)
    JOIN linggan_material_comment original ON original.material_ref = m.source_material_ref
    JOIN linggan_material_comment current ON current.material_ref = q.material_ref
    LEFT JOIN like_heads likes
      ON (likes.content_public_ref, likes.comment_external_id) = (m.content_ref, m.comment_external_id)
    WHERE q.exclusion_reason IS NULL AND original.body_text = current.body_text
    ORDER BY m.problem_ref, m.content_ref, m.comment_external_id, m.source_material_ref
), prior AS MATERIALIZED (
    SELECT problem_ref, rank_position, total, recent_new, works, voice_material_refs
    FROM linggan_opportunity_v2_snapshot WHERE domain_ref = $1
), tombstones AS (
    SELECT DISTINCT ON (resolved.current_ref, voice.content_ref, voice.comment_external_id)
           resolved.current_ref AS problem_ref, voice.stored_ref, voice.ordinal,
           voice.content_ref, voice.comment_external_id
    FROM linggan_opportunity_v2_snapshot_voice voice
    JOIN linggan_comment_problem_resolution resolved ON resolved.problem_ref = voice.problem_ref
    WHERE voice.domain_ref = $1 AND voice.tombstone
    ORDER BY resolved.current_ref, voice.content_ref, voice.comment_external_id, voice.ordinal, voice.stored_ref
), ordered_voices AS (
    SELECT problem_ref, source_material_ref AS material_ref, true AS live,
           like_count, commented_at, 0::bigint AS prior_ordinal, content_ref, comment_external_id
    FROM live_voices
    UNION ALL
    SELECT t.problem_ref, t.stored_ref, false, NULL, NULL, t.ordinal, t.content_ref, t.comment_external_id
    FROM tombstones t
    WHERE NOT EXISTS (
        SELECT 1 FROM live_voices v
        WHERE (v.problem_ref, v.content_ref, v.comment_external_id)
            = (t.problem_ref, t.content_ref, t.comment_external_id)
    )
), numbered_voices AS (
    SELECT problem_ref, material_ref, live,
           row_number() OVER (PARTITION BY problem_ref ORDER BY live DESC, like_count DESC NULLS LAST,
               commented_at, prior_ordinal, content_ref, comment_external_id, material_ref) AS position
    FROM ordered_voices
), voices AS (
    SELECT problem_ref, bool_or(live) AS has_live_voice,
           array_agg(material_ref ORDER BY position) AS voice_material_refs
    FROM numbered_voices WHERE position <= $7 GROUP BY problem_ref
), ranked AS (
    SELECT v.problem_ref, (row_number() OVER (
        ORDER BY p.recent_new DESC NULLS LAST, p.total DESC NULLS LAST, v.problem_ref
    ))::integer AS rank_position
    FROM voices v LEFT JOIN people p USING (problem_ref) WHERE v.has_live_voice
), desired AS MATERIALIZED (
    SELECT problem_ref, r.rank_position, p.total, p.recent_new, w.works,
           coalesce(v.voice_material_refs, '{}'::uuid[]) AS voice_material_refs
    FROM (SELECT problem_ref FROM formal UNION SELECT problem_ref FROM voices) problems
    LEFT JOIN ranked r USING (problem_ref)
    LEFT JOIN people p USING (problem_ref)
    LEFT JOIN involved w USING (problem_ref)
    LEFT JOIN voices v USING (problem_ref)
), different AS MATERIALIZED (
    SELECT EXISTS (
        SELECT 1 FROM desired d FULL JOIN prior p USING (problem_ref)
        WHERE ROW(d.*) IS DISTINCT FROM ROW(p.*)
    ) AS changed
), removed AS (
    DELETE FROM linggan_opportunity_v2_snapshot s
    WHERE s.domain_ref = $1 AND (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
      AND NOT EXISTS (SELECT 1 FROM desired d WHERE d.problem_ref = s.problem_ref)
), replaced AS (
    INSERT INTO linggan_opportunity_v2_snapshot (
        problem_ref, domain_ref, snapshot_ref, computed_at, rank_position, total, recent_new, works,
        voice_material_refs
    )
    SELECT problem_ref, $1, $8, $2::timestamptz, rank_position, total, recent_new, works,
           voice_material_refs
    FROM desired WHERE (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
    ON CONFLICT (problem_ref) DO UPDATE SET
        snapshot_ref = EXCLUDED.snapshot_ref, computed_at = EXCLUDED.computed_at,
        rank_position = EXCLUDED.rank_position, total = EXCLUDED.total, recent_new = EXCLUDED.recent_new,
        works = EXCLUDED.works, voice_material_refs = EXCLUDED.voice_material_refs
)
SELECT ready, changed, (SELECT count(*) FROM desired) FROM different CROSS JOIN projection_ready
