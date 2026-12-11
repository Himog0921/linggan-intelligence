-- Appended to the shared catalog qualification and comment-like CTEs.
formal AS MATERIALIZED (
    SELECT problem_ref FROM linggan_opportunity_v2_current_problem WHERE domain_ref = $1
), source_mentions AS MATERIALIZED (
    SELECT source.*
    FROM linggan_opportunity_v2_mention_source source JOIN formal USING (problem_ref)
    WHERE source.domain_ref = $1
), projected AS MATERIALIZED (
    SELECT * FROM source_mentions WHERE is_current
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
), eligibility AS MATERIALIZED (
    SELECT e.content_ref, e.comment_external_id, e.work_author_external_id,
           coalesce(e.period_anchor_at, e.first_observed_at) AS commented_at,
           platform.precision,
           CASE
               WHEN e.exclusion_reason IS NULL THEN 'eligible'
               WHEN e.exclusion_reason IN ('not_in_domain_primary', 'restricted', 'creator_self') THEN 'excluded'
               -- The shared selector checks time before self-comments. A known self-comment
               -- remains excluded even if its time cannot be recovered.
               WHEN e.exclusion_reason IN ('comment_time_unknown', 'observed_at_unparseable')
                 AND e.commenter_external_id = e.work_author_external_id THEN 'excluded'
               WHEN e.exclusion_reason = 'comment_time_unknown' AND e.first_observed_at IS NOT NULL THEN 'eligible'
               ELSE 'unknown'
           END AS qualification
    FROM linggan_opportunity_comment_eligibility($1, $2::timestamptz, 'Asia/Shanghai', 'comment_published') e
    LEFT JOIN linggan_opportunity_platform_time_at($2::timestamptz) platform
      ON (platform.content_public_ref, platform.comment_external_id) = (e.content_ref, e.comment_external_id)
), readout_coverage AS (
    SELECT form.problem_ref,
           bool_or(e.qualification IS NULL OR e.qualification = 'unknown')
               FILTER (WHERE source.problem_ref IS NOT NULL AND source.excluded_reason IS DISTINCT FROM 'marketing')
               AS qualification_unknown,
           bool_or(source.commenter_hash IS NULL)
               FILTER (WHERE e.qualification = 'eligible' AND source.excluded_reason IS DISTINCT FROM 'marketing')
               AS identity_unknown
    FROM formal form
    LEFT JOIN projected source USING (problem_ref)
    LEFT JOIN eligibility e USING (content_ref, comment_external_id)
    GROUP BY form.problem_ref
), mentions AS MATERIALIZED (
    SELECT source.problem_ref, source.content_ref, source.comment_external_id,
           source.source_material_ref, source.commenter_hash, e.work_author_external_id, e.commented_at,
           e.precision, q.material_ref AS current_material_ref,
           q.exclusion_reason AS source_exclusion, likes.like_count
    FROM projected source
    JOIN eligibility e USING (content_ref, comment_external_id)
    LEFT JOIN qualified q
      ON (q.content_public_ref, q.comment_external_id) = (source.content_ref, source.comment_external_id)
    LEFT JOIN like_heads likes
      ON (likes.content_public_ref, likes.comment_external_id) = (source.content_ref, source.comment_external_id)
    WHERE source.excluded_reason IS DISTINCT FROM 'marketing' AND e.qualification = 'eligible'
), first_mentions AS (
    SELECT problem_ref,
           min(commented_at) FILTER (WHERE precision IS DISTINCT FROM 'day') AS first_exact,
           min((commented_at AT TIME ZONE 'Asia/Shanghai')::date) FILTER (WHERE precision = 'day') AS first_day
    FROM mentions WHERE commenter_hash IS NOT NULL
    GROUP BY problem_ref, commenter_hash
), bounds AS (
    SELECT $2::timestamptz AS as_of, $2::timestamptz - make_interval(secs => $6::integer * 86400) AS cutoff
), people AS (
    SELECT problem_ref, count(*) AS total,
           count(*) FILTER (
               WHERE (first_exact IS NULL OR first_exact >= cutoff)
                 AND (first_day IS NULL OR first_day >= (cutoff AT TIME ZONE 'Asia/Shanghai')::date)
                 AND (first_exact <= as_of OR first_day <= (as_of AT TIME ZONE 'Asia/Shanghai')::date)
           ) AS recent_new
    FROM first_mentions CROSS JOIN bounds GROUP BY problem_ref
), involved AS (
    SELECT problem_ref, count(DISTINCT content_ref) AS works FROM mentions GROUP BY problem_ref
), live_voices AS MATERIALIZED (
    SELECT DISTINCT ON (m.problem_ref, m.content_ref, m.comment_external_id)
           m.problem_ref, m.content_ref, m.comment_external_id, m.source_material_ref,
           m.like_count, m.commented_at
    FROM mentions m
    JOIN linggan_material_comment original ON original.material_ref = m.source_material_ref
    JOIN linggan_material_comment current ON current.material_ref = m.current_material_ref
    WHERE m.source_exclusion IS NULL AND original.body_text = current.body_text
    ORDER BY m.problem_ref, m.content_ref, m.comment_external_id, m.source_material_ref
), prior AS MATERIALIZED (
    SELECT problem_ref, snapshot_ref
    FROM linggan_opportunity_v2_snapshot WHERE domain_ref = $1
), tombstones AS (
    -- Use source provenance so the same tombstones can be rebuilt after dropping the snapshot.
    SELECT DISTINCT ON (s.problem_ref, s.content_ref, s.comment_external_id)
           s.problem_ref, s.source_material_ref, s.content_ref, s.comment_external_id
    FROM source_mentions s
    JOIN linggan_material_comment original ON original.material_ref = s.source_material_ref
    LEFT JOIN linggan_material_comment_current current
      ON (current.content_public_ref, current.comment_external_id) = (s.content_ref, s.comment_external_id)
    WHERE s.excluded_reason IS DISTINCT FROM 'marketing' AND (
        EXISTS (
            SELECT 1 FROM linggan_material_comment_restriction restriction
            WHERE (restriction.content_public_ref, restriction.comment_external_id) =
                  (s.content_ref, s.comment_external_id)
        ) OR (s.is_current AND (current.body_state IS DISTINCT FROM 'KNOWN'
                          OR current.body_text IS DISTINCT FROM original.body_text))
    )
    ORDER BY s.problem_ref, s.content_ref, s.comment_external_id, s.source_material_ref
), ordered_voices AS (
    SELECT problem_ref, source_material_ref AS material_ref, true AS live,
           like_count, commented_at, content_ref, comment_external_id
    FROM live_voices
    UNION ALL
    SELECT t.problem_ref, t.source_material_ref, false, NULL, NULL, t.content_ref, t.comment_external_id
    FROM tombstones t
    WHERE NOT EXISTS (
        SELECT 1 FROM live_voices v
        WHERE (v.problem_ref, v.content_ref, v.comment_external_id)
            = (t.problem_ref, t.content_ref, t.comment_external_id)
    )
), numbered_voices AS (
    SELECT problem_ref, material_ref, live,
           row_number() OVER (PARTITION BY problem_ref ORDER BY live DESC, like_count DESC NULLS LAST,
               commented_at, content_ref, comment_external_id, material_ref) AS position
    FROM ordered_voices
), voices AS (
    SELECT problem_ref, bool_or(live) AS has_live_voice,
           array_agg(material_ref ORDER BY position) AS voice_material_refs
    FROM numbered_voices WHERE position <= $7 GROUP BY problem_ref
), readouts AS MATERIALIZED (
    SELECT problem_ref,
           CASE WHEN NOT (c.qualification_unknown IS TRUE OR c.identity_unknown IS TRUE)
                THEN coalesce(p.total, 0) END AS total,
           CASE WHEN NOT (c.qualification_unknown IS TRUE OR c.identity_unknown IS TRUE)
                THEN coalesce(p.recent_new, 0) END AS recent_new,
           CASE WHEN c.qualification_unknown IS NOT TRUE THEN coalesce(w.works, 0) END AS works
    FROM formal
    JOIN readout_coverage c USING (problem_ref)
    LEFT JOIN people p USING (problem_ref)
    LEFT JOIN involved w USING (problem_ref)
), ranked AS (
    SELECT v.problem_ref, (row_number() OVER (
        ORDER BY r.recent_new DESC NULLS LAST, r.total DESC NULLS LAST, v.problem_ref
    ))::integer AS rank_position
    FROM voices v JOIN readouts r USING (problem_ref) WHERE v.has_live_voice
), desired AS MATERIALIZED (
    SELECT problem_ref, r.rank_position, counts.total, counts.recent_new, counts.works,
           coalesce(v.voice_material_refs, '{}'::uuid[]) AS voice_material_refs
    FROM readouts counts
    LEFT JOIN ranked r USING (problem_ref)
    LEFT JOIN voices v USING (problem_ref)
), comment_page_input AS MATERIALIZED (
    SELECT DISTINCT ON (problem_ref, content_ref, comment_external_id)
           problem_ref, content_ref, comment_external_id, source_material_ref,
           commented_at, CASE WHEN precision IS NOT NULL THEN 'platform'
                              WHEN commented_at IS NOT NULL THEN 'first_observed' END AS time_basis,
           like_count AS likes,
           coalesce(CASE WHEN precision = 'day' THEN (commented_at AT TIME ZONE 'Asia/Shanghai')::date
                       BETWEEN (cutoff AT TIME ZONE 'Asia/Shanghai')::date AND (as_of AT TIME ZONE 'Asia/Shanghai')::date
                   ELSE commented_at BETWEEN cutoff AND as_of END, false) AS is_recent
    FROM mentions CROSS JOIN bounds
    ORDER BY problem_ref, content_ref, comment_external_id, source_material_ref
), comment_page AS MATERIALIZED (
    SELECT * FROM comment_page_input
    UNION ALL
    SELECT t.problem_ref, t.content_ref, t.comment_external_id, t.source_material_ref,
           coalesce(platform.published_at, fact.first_observed_at) AS commented_at,
           CASE WHEN platform.published_at IS NOT NULL THEN 'platform'
                WHEN fact.first_observed_at IS NOT NULL THEN 'first_observed' END,
           NULL::bigint,
           coalesce(CASE WHEN platform.precision = 'day' THEN (platform.published_at AT TIME ZONE 'Asia/Shanghai')::date
                        BETWEEN (cutoff AT TIME ZONE 'Asia/Shanghai')::date AND (as_of AT TIME ZONE 'Asia/Shanghai')::date
                    ELSE coalesce(platform.published_at, fact.first_observed_at) BETWEEN cutoff AND as_of END, false)
    FROM tombstones t CROSS JOIN bounds
    LEFT JOIN linggan_opportunity_platform_time_at($2::timestamptz) platform
      ON (platform.content_public_ref, platform.comment_external_id) = (t.content_ref, t.comment_external_id)
    LEFT JOIN linggan_opportunity_comment_fact_at($2::timestamptz) fact
      ON (fact.content_ref, fact.comment_external_id) = (t.content_ref, t.comment_external_id)
    WHERE NOT EXISTS (
        SELECT 1 FROM comment_page_input l
        WHERE (l.problem_ref, l.content_ref, l.comment_external_id) = (t.problem_ref, t.content_ref, t.comment_external_id)
    )
), work_coverage AS MATERIALIZED (
    SELECT s.problem_ref, s.content_ref,
           bool_or(e.qualification IS NULL OR e.qualification = 'unknown') AS unknown
    FROM projected s LEFT JOIN eligibility e USING (content_ref, comment_external_id)
    WHERE s.excluded_reason IS DISTINCT FROM 'marketing'
    GROUP BY s.problem_ref, s.content_ref
), work_page AS MATERIALIZED (
    SELECT m.problem_ref, m.content_ref, min(m.work_author_external_id) AS creator_id,
           CASE WHEN NOT wc.unknown AND NOT bool_or(m.commenter_hash IS NULL)
                THEN count(DISTINCT m.commenter_hash) END AS mentioners
    FROM mentions m JOIN work_coverage wc USING (problem_ref, content_ref)
    GROUP BY m.problem_ref, m.content_ref, wc.unknown
), display_work_refs AS (
    SELECT content_ref FROM comment_page UNION SELECT content_ref FROM work_page
), display_work_heads AS (
    SELECT refs.content_ref, detail.material_ref, engagement.like_count
    FROM display_work_refs refs
    LEFT JOIN LATERAL (
        SELECT d.material_ref FROM linggan_material_content_detail d
        WHERE d.content_public_ref=refs.content_ref AND d.created_at<=$2::timestamptz
        ORDER BY d.created_at DESC,d.material_ref DESC LIMIT 1
    ) detail ON true
    LEFT JOIN LATERAL (
        SELECT e.like_count FROM linggan_material_engagement_observation e
        WHERE e.content_public_ref=refs.content_ref AND e.created_at<=$2::timestamptz
        ORDER BY e.created_at DESC,e.package_ref DESC,e.source_lane,e.like_count DESC NULLS LAST LIMIT 1
    ) engagement ON true
), generation AS MATERIALIZED (
    -- Versions cover the pageable evidence as well as the aggregate values. Exclude commenter
    -- hashes and raw content from the version input. Normalize timestamps across sessions.
    SELECT left(encode(sha256(convert_to(jsonb_build_array(
        (SELECT jsonb_agg(to_jsonb(d) ORDER BY d.problem_ref) FROM desired d),
        (SELECT jsonb_agg(jsonb_build_array(
            problem_ref, content_ref, comment_external_id, source_material_ref, current_material_ref,
            extract(epoch FROM commented_at), precision, source_exclusion, like_count,
            CASE WHEN precision = 'day' THEN (commented_at AT TIME ZONE 'Asia/Shanghai')::date BETWEEN
                (cutoff AT TIME ZONE 'Asia/Shanghai')::date AND (as_of AT TIME ZONE 'Asia/Shanghai')::date
                ELSE commented_at BETWEEN cutoff AND as_of END
        ) ORDER BY problem_ref, content_ref, comment_external_id, source_material_ref)
         FROM mentions CROSS JOIN bounds),
        (SELECT jsonb_agg(jsonb_build_array(problem_ref, material_ref)
                          ORDER BY problem_ref, position)
         FROM numbered_voices WHERE position <= $7 AND NOT live),
        (SELECT jsonb_agg(jsonb_build_array(problem_ref, content_ref, comment_external_id,
            source_material_ref, extract(epoch FROM commented_at), time_basis, likes, is_recent)
            ORDER BY problem_ref, content_ref, comment_external_id) FROM comment_page),
        (SELECT jsonb_agg(to_jsonb(w) ORDER BY w.problem_ref, w.content_ref) FROM work_page w),
        (SELECT jsonb_agg(to_jsonb(h) ORDER BY h.content_ref) FROM display_work_heads h)
    )::text, 'UTF8')), 'hex'), 32)::uuid AS snapshot_ref
), different AS MATERIALIZED (
    SELECT NOT EXISTS (
        SELECT 1 FROM linggan_opportunity_v2_page_generation pg CROSS JOIN generation g
        WHERE pg.domain_ref = $1 AND pg.snapshot_ref = g.snapshot_ref
    ) OR EXISTS (
        SELECT 1 FROM desired d FULL JOIN prior p USING (problem_ref)
        WHERE p.snapshot_ref IS DISTINCT FROM
            (CASE WHEN d.problem_ref IS NOT NULL THEN (SELECT snapshot_ref FROM generation) END)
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
    SELECT problem_ref, $1, (SELECT snapshot_ref FROM generation), $2::timestamptz, rank_position, total, recent_new, works,
           voice_material_refs
    FROM desired WHERE (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
    ON CONFLICT (problem_ref) DO UPDATE SET
        snapshot_ref = EXCLUDED.snapshot_ref, computed_at = EXCLUDED.computed_at,
        rank_position = EXCLUDED.rank_position, total = EXCLUDED.total, recent_new = EXCLUDED.recent_new,
        works = EXCLUDED.works, voice_material_refs = EXCLUDED.voice_material_refs
), removed_page_comments AS (
    DELETE FROM linggan_opportunity_v2_page_comment p
    WHERE p.domain_ref = $1 AND (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
      AND NOT EXISTS (
        SELECT 1 FROM comment_page c
        WHERE (c.problem_ref, c.content_ref, c.comment_external_id) = (p.problem_ref, p.content_ref, p.comment_external_id)
    )
), replaced_page_comments AS (
    INSERT INTO linggan_opportunity_v2_page_comment
        (domain_ref, problem_ref, content_ref, comment_external_id, source_material_ref,
         snapshot_ref, commented_at, time_basis, likes, is_recent)
    SELECT $1, problem_ref, content_ref, comment_external_id, source_material_ref,
           (SELECT snapshot_ref FROM generation), commented_at, time_basis, likes, is_recent
    FROM comment_page WHERE (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
    ON CONFLICT (problem_ref, content_ref, comment_external_id) DO UPDATE SET
        snapshot_ref=excluded.snapshot_ref, source_material_ref=excluded.source_material_ref,
        commented_at=excluded.commented_at, time_basis=excluded.time_basis,
        likes=excluded.likes, is_recent=excluded.is_recent
), removed_page_works AS (
    DELETE FROM linggan_opportunity_v2_page_work p
    WHERE p.domain_ref = $1 AND (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
      AND NOT EXISTS (SELECT 1 FROM work_page w WHERE (w.problem_ref,w.content_ref)=(p.problem_ref,p.content_ref))
), replaced_page_works AS (
    INSERT INTO linggan_opportunity_v2_page_work
        (domain_ref, problem_ref, content_ref, snapshot_ref, creator_id, mentioners)
    SELECT $1, problem_ref, content_ref, (SELECT snapshot_ref FROM generation), creator_id, mentioners
    FROM work_page WHERE (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
    ON CONFLICT (problem_ref,content_ref) DO UPDATE SET snapshot_ref=excluded.snapshot_ref,
        creator_id=excluded.creator_id, mentioners=excluded.mentioners
), published_page AS (
    INSERT INTO linggan_opportunity_v2_page_generation (domain_ref,snapshot_ref,computed_at)
    SELECT $1,snapshot_ref,$2::timestamptz FROM generation
    WHERE (SELECT changed FROM different) AND (SELECT ready FROM projection_ready)
    ON CONFLICT (domain_ref) DO UPDATE SET snapshot_ref=excluded.snapshot_ref,computed_at=excluded.computed_at
), validated AS (
    INSERT INTO linggan_opportunity_v2_snapshot_validation (
        domain_ref, snapshot_ref, verified_at, source_signature, projection_pending, pending_since
    )
    SELECT $1, g.snapshot_ref, $2::timestamptz, linggan_opportunity_v2_source_signature($1), false, NULL
    FROM generation g CROSS JOIN projection_ready WHERE ready
    ON CONFLICT (domain_ref) DO UPDATE SET snapshot_ref = EXCLUDED.snapshot_ref,
        verified_at = EXCLUDED.verified_at, source_signature = EXCLUDED.source_signature,
        projection_pending = false, pending_since = NULL
)
SELECT ready, changed, (SELECT count(*) FROM desired) FROM different CROSS JOIN projection_ready
