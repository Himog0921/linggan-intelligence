-- Atomic multi-source candidate pool refresh for a single domain.
-- $1: domain_ref (uuid)
-- $2: as_of (text -> timestamptz)
-- $3: own_hit_min_views (bigint)
-- $4: external_hit_min_likes (bigint)
WITH effective_lens AS MATERIALIZED (
    SELECT l.title_key,
           max(l.value) FILTER (WHERE l.dimension = 'situation') AS situation,
           max(l.value) FILTER (WHERE l.dimension = 'moment') AS moment,
           max(l.value) FILTER (WHERE l.dimension = 'offer') AS offer,
           max(l.value) FILTER (WHERE l.dimension = 'audience') AS audience
    FROM linggan_ops_lens_effective_label l
    JOIN linggan_ops_lens_definition_current cur
      ON cur.kind = 'taxonomy' AND cur.definition_ref = l.taxonomy_ref
    GROUP BY l.title_key
), own_hit_base AS (
    SELECT p.publication_ref AS source_ref,
           nullif(btrim(
               CASE WHEN edit.field_overrides ? 'title' THEN edit.field_overrides->>'title'
                    ELSE adopted.title END
           ), '') AS resolved_title,
           lv.view_count AS views,
           CASE WHEN ctr.report_sequence IS NOT NULL THEN round((ctr.rate_bps::numeric / 100.0), 2)::double precision
                ELSE p.cover_click_rate END AS cover_click_rate,
           CASE WHEN edit.field_overrides ? 'likes' THEN (edit.field_overrides->>'likes')::bigint
                ELSE adopted.like_count END AS likes,
           CASE WHEN edit.field_overrides ? 'collects' THEN (edit.field_overrides->>'collects')::bigint
                ELSE adopted.collect_count END AS collects,
           CASE WHEN edit.field_overrides ? 'comments' THEN (edit.field_overrides->>'comments')::bigint
                ELSE adopted.comment_count END AS comments,
           coalesce(p.published_at, (p.native_published_on::timestamp AT TIME ZONE 'Asia/Shanghai')) AS published_at,
           a.account_name,
           p.publication_url,
           p.platform
    FROM linggan_ops_publication p
    LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
    LEFT JOIN linggan_ops_publication_operator_current edit ON edit.publication_ref = p.publication_ref
    LEFT JOIN LATERAL (
        SELECT r.report_kind, r.view_count
        FROM linggan_ops_view_report r
        WHERE r.publication_ref = p.publication_ref
        ORDER BY r.report_sequence DESC
        LIMIT 1
    ) lv ON true
    LEFT JOIN LATERAL (
        SELECT c.report_sequence, c.rate_bps
        FROM linggan_ops_cover_click_rate_report c
        WHERE c.publication_ref = p.publication_ref
        ORDER BY c.report_sequence DESC
        LIMIT 1
    ) ctr ON true
    -- Canonical field adoption semantics (0164 / ops_ledger/read/publications.rs):
    -- take the single latest adoption decision scoped to native_version; never fall back to registration columns.
    LEFT JOIN LATERAL (
        SELECT
            (SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_text END
               FROM linggan_ops_publication_field_adoption f
              WHERE f.publication_ref = p.publication_ref AND f.field_name = 'title'
                AND (f.publication_version IS NOT DISTINCT FROM p.native_version OR f.source_kind = 'native_registration')
              ORDER BY (f.publication_version IS NOT DISTINCT FROM p.native_version) DESC,
                       f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
              LIMIT 1) AS title,
            (SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_count END
               FROM linggan_ops_publication_field_adoption f
              WHERE f.publication_ref = p.publication_ref AND f.field_name = 'like_count'
                AND f.publication_version IS NOT DISTINCT FROM p.native_version
              ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
              LIMIT 1) AS like_count,
            (SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_count END
               FROM linggan_ops_publication_field_adoption f
              WHERE f.publication_ref = p.publication_ref AND f.field_name = 'collect_count'
                AND f.publication_version IS NOT DISTINCT FROM p.native_version
              ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
              LIMIT 1) AS collect_count,
            (SELECT CASE WHEN f.disposition = 'adopted' THEN f.value_count END
               FROM linggan_ops_publication_field_adoption f
              WHERE f.publication_ref = p.publication_ref AND f.field_name = 'comment_count'
                AND f.publication_version IS NOT DISTINCT FROM p.native_version
              ORDER BY f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
              LIMIT 1) AS comment_count
    ) adopted ON true
    WHERE coalesce(p.native_business_domain_ref, a.domain_ref) = $1
      AND p.merged_into_ref IS NULL
      AND p.missing_since_batch_ref IS NULL
      AND (p.source_system <> 'linggan_native' OR p.native_record_state = 'active')
      AND (a.account_ref IS NULL OR a.ledger_state IN ('in_ledger', 'native_active'))
      AND lv.report_kind = 'value'
      AND lv.view_count >= $3
), own_hit_candidates AS (
    SELECT 'own_hit'::text AS source_kind,
           b.source_ref,
           (row_number() OVER (
               ORDER BY b.views DESC, b.cover_click_rate DESC NULLS LAST,
                        b.published_at DESC NULLS LAST, b.source_ref
           ))::integer AS bucket_rank,
           coalesce(b.resolved_title, '我方爆款作品') AS display_title,
           CASE WHEN lens.title_key IS NOT NULL
                THEN concat_ws(' · ', nullif(lens.situation, ''), nullif(lens.offer, ''))
                ELSE NULL END AS summary,
           true AS eligible,
           NULL::text AS ineligible_reason,
           jsonb_build_object(
               'views', b.views,
               'coverClickRate', b.cover_click_rate,
               'likes', b.likes,
               'collects', b.collects,
               'comments', b.comments,
               'publishedAt', CASE WHEN b.published_at IS NOT NULL
                                   THEN (to_jsonb(b.published_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' END,
               'accountName', b.account_name,
               'publicationUrl', b.publication_url,
               'platform', b.platform,
               'lens', CASE WHEN lens.title_key IS NOT NULL THEN jsonb_build_object(
                   'situation', lens.situation,
                   'moment', lens.moment,
                   'offer', lens.offer,
                   'audience', lens.audience
               ) END
           ) AS metrics
    FROM own_hit_base b
    LEFT JOIN effective_lens lens
      ON b.resolved_title IS NOT NULL
     AND lens.title_key = linggan_ops_lens_title_key(b.resolved_title)
), domain_primary_works AS MATERIALIZED (
    SELECT DISTINCT u.content_public_ref
    FROM linggan_material_domain_usage u
    WHERE u.domain_ref = $1
      AND u.role = 'primary'
      AND u.use_kind = 'domain_research'
), external_hit_base AS (
    SELECT mc.public_ref AS source_ref,
           mc.platform,
           nullif(btrim(detail.title), '') AS detail_title,
           nullif(btrim(detail.body_text), '') AS detail_body,
           CASE WHEN detail.creator_display_name_state = 'KNOWN' THEN detail.creator_display_name END AS creator_name,
           detail.published_at,
           eng.like_count AS likes,
           CASE WHEN eng.comment_count_state = 'KNOWN' THEN eng.comment_count END AS comments,
           CASE WHEN eng.collect_count_state = 'KNOWN' THEN eng.collect_count END AS collects,
           CASE WHEN eng.share_count_state = 'KNOWN' THEN eng.share_count END AS shares,
           cu.result IS NOT NULL AS has_understanding,
           coalesce(cu.result #>> '{card,core,summary,text}', cu.result #>> '{core,summary,text}') AS understanding_summary,
           coalesce(cu.result #>> '{card,core,contentType}', cu.result #>> '{core,contentType}') AS content_type
    FROM domain_primary_works dw
    JOIN linggan_material_content mc ON mc.public_ref = dw.content_public_ref
    JOIN LATERAL (
        SELECT d.material_ref, d.title, d.title_state, d.body_text, d.body_state,
               d.creator_display_name, d.creator_display_name_state,
               d.author_external_id, d.published_at, d.created_at
        FROM linggan_material_content_detail d
        WHERE d.content_public_ref = mc.public_ref
          AND d.created_at <= $2::timestamptz
        ORDER BY d.created_at DESC, d.material_ref DESC
        LIMIT 1
    ) detail ON true
    LEFT JOIN LATERAL (
        SELECT e.like_count, e.like_count_state,
               e.comment_count, e.comment_count_state,
               e.collect_count, e.collect_count_state,
               e.share_count, e.share_count_state
        FROM linggan_material_engagement_observation e
        WHERE e.content_public_ref = mc.public_ref
          AND e.created_at <= $2::timestamptz
        ORDER BY e.created_at DESC, e.package_ref DESC, e.source_lane, e.like_count DESC NULLS LAST
        LIMIT 1
    ) eng ON true
    LEFT JOIN LATERAL (
        SELECT r.result
        FROM linggan_content_understanding_result r
        WHERE r.work_ref = mc.public_ref AND r.result IS NOT NULL
        ORDER BY r.created_at DESC, r.request_ref DESC
        LIMIT 1
    ) cu ON true
    WHERE (detail.title_state = 'KNOWN' OR detail.body_state = 'KNOWN')
      AND NOT EXISTS (
          SELECT 1
          FROM collection_material_retirement ret
          WHERE ret.content_public_ref = mc.public_ref
            AND ret.decided_at >= detail.created_at
      )
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_ops_publication_material_projection pm
          JOIN linggan_ops_publication p ON p.publication_ref = pm.publication_ref
          LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
          WHERE pm.content_public_ref = mc.public_ref
            AND coalesce(p.native_business_domain_ref, a.domain_ref) = $1
      )
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_ops_publication p
          LEFT JOIN linggan_ops_account a ON a.account_ref = p.account_ref
          WHERE coalesce(p.native_business_domain_ref, a.domain_ref) = $1
            AND p.platform = mc.platform
            AND p.platform_content_id IS NOT NULL
            AND p.platform_content_id = mc.content_external_id
      )
      AND NOT EXISTS (
          SELECT 1
          FROM linggan_ops_account a
          WHERE a.domain_ref = $1
            AND a.platform = mc.platform
            AND a.platform_user_id IS NOT NULL
            AND detail.author_external_id IS NOT NULL
            AND a.platform_user_id = detail.author_external_id
      )
      AND eng.like_count_state = 'KNOWN'
      AND eng.like_count IS NOT NULL
      AND (
          eng.like_count >= $4
          OR (
              eng.like_count >= 100
              AND eng.comment_count_state = 'KNOWN'
              AND eng.comment_count IS NOT NULL
              AND (eng.comment_count::double precision / eng.like_count::double precision) >= 0.15
          )
      )
), external_hit_candidates AS (
    SELECT 'external_hit'::text AS source_kind,
           b.source_ref,
           (row_number() OVER (
               ORDER BY b.likes DESC, b.comments DESC NULLS LAST, b.has_understanding DESC, b.source_ref
           ))::integer AS bucket_rank,
           coalesce(b.detail_title, nullif(left(b.detail_body, 80), ''), '外部爆款作品') AS display_title,
           b.understanding_summary AS summary,
           true AS eligible,
           NULL::text AS ineligible_reason,
           jsonb_build_object(
               'likes', b.likes,
               'comments', b.comments,
               'collects', b.collects,
               'shares', b.shares,
               'commentToLikeRatio', CASE WHEN b.comments IS NOT NULL AND b.likes > 0
                                          THEN round((b.comments::numeric / b.likes::numeric), 4)::double precision END,
               'creatorName', b.creator_name,
               'publishedAt', CASE WHEN b.published_at IS NOT NULL
                                   THEN (to_jsonb(b.published_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' END,
               'platform', b.platform,
               'hasUnderstanding', b.has_understanding,
               'understandingSummary', b.understanding_summary,
               'contentType', b.content_type
           ) AS metrics
    FROM external_hit_base b
), live_comment_voices AS (
    SELECT problem_ref, bool_or(readable_ref IS NOT NULL AND NOT tombstone) AS has_live_voice
    FROM linggan_opportunity_v2_snapshot_voice
    WHERE domain_ref = $1
    GROUP BY problem_ref
), comment_problem_candidates AS (
    SELECT 'comment_problem'::text AS source_kind,
           s.problem_ref AS source_ref,
           s.rank_position AS bucket_rank,
           NULL::text AS display_title,
           NULL::text AS summary,
           coalesce(lv.has_live_voice, false) AS eligible,
           CASE WHEN coalesce(lv.has_live_voice, false) THEN NULL ELSE 'no_live_voice' END AS ineligible_reason,
           jsonb_build_object(
               'total', s.total,
               'recentNew', s.recent_new,
               'works', s.works,
               'kind', s.kind,
               'externalCount', s.external_count,
               'externalTopLikes', s.external_top_likes,
               'ownCount', s.own_count,
               'ownTopReads', s.own_top_reads
           ) AS metrics
    FROM linggan_opportunity_v2_snapshot s
    JOIN linggan_opportunity_v2_current_problem cur USING (problem_ref, domain_ref)
    LEFT JOIN live_comment_voices lv USING (problem_ref)
    WHERE s.domain_ref = $1
), manual_seed_candidates AS (
    SELECT 'manual_seed'::text AS source_kind,
           ms.seed_ref AS source_ref,
           (row_number() OVER (
               ORDER BY ms.priority_week NULLS LAST, ms.created_at, ms.seed_ref
           ))::integer AS bucket_rank,
           ms.title AS display_title,
           ms.angle AS summary,
           true AS eligible,
           NULL::text AS ineligible_reason,
           jsonb_build_object(
               'angle', ms.angle,
               'referenceUrl', ms.reference_url,
               'note', ms.note,
               'priorityWeek', to_char(ms.priority_week, 'YYYY-MM-DD'),
               'createdByName', m.display_name,
               'createdAt', (to_jsonb(ms.created_at AT TIME ZONE 'UTC') #>> '{}') || 'Z'
           ) AS metrics
    FROM linggan_topic_pool_manual_seed ms
    JOIN linggan_ops_member m ON m.member_ref = ms.created_by_member_ref
    WHERE ms.domain_ref = $1
      AND NOT EXISTS (
          SELECT 1 FROM linggan_topic_pool_manual_seed_withdrawal w
          WHERE w.seed_ref = ms.seed_ref
      )
), desired AS MATERIALIZED (
    SELECT * FROM own_hit_candidates
    UNION ALL
    SELECT * FROM external_hit_candidates
    UNION ALL
    SELECT * FROM comment_problem_candidates
    UNION ALL
    SELECT * FROM manual_seed_candidates
), counts AS MATERIALIZED (
    SELECT jsonb_build_object(
        'ownHit', count(*) FILTER (WHERE source_kind = 'own_hit' AND eligible),
        'externalHit', count(*) FILTER (WHERE source_kind = 'external_hit' AND eligible),
        'commentProblem', count(*) FILTER (WHERE source_kind = 'comment_problem' AND eligible),
        'manualSeed', count(*) FILTER (WHERE source_kind = 'manual_seed' AND eligible),
        'total', count(*)
    ) AS summary
    FROM desired
), generation AS MATERIALIZED (
    SELECT left(encode(sha256(convert_to(
        coalesce((SELECT jsonb_agg(
            jsonb_build_array(source_kind, source_ref, bucket_rank, display_title, summary, eligible, ineligible_reason, metrics)
            ORDER BY source_kind, source_ref
        ) FROM desired), '[]'::jsonb)::text,
        'UTF8'
    )), 'hex'), 32)::uuid AS snapshot_ref
), different AS MATERIALIZED (
    SELECT NOT EXISTS (
        SELECT 1 FROM linggan_topic_pool_candidate_generation g CROSS JOIN generation gen
        WHERE g.domain_ref = $1 AND g.snapshot_ref = gen.snapshot_ref
    ) AS changed
), removed AS (
    DELETE FROM linggan_topic_pool_candidate c
    WHERE c.domain_ref = $1
      AND (SELECT changed FROM different)
      AND NOT EXISTS (
          SELECT 1 FROM desired d
          WHERE d.source_kind = c.source_kind AND d.source_ref = c.source_ref
      )
), upserted AS (
    INSERT INTO linggan_topic_pool_candidate (
        domain_ref, source_kind, source_ref, snapshot_ref, computed_at,
        bucket_rank, display_title, summary, eligible, ineligible_reason, metrics
    )
    SELECT $1, d.source_kind, d.source_ref, (SELECT snapshot_ref FROM generation), $2::timestamptz,
           d.bucket_rank, d.display_title, d.summary, d.eligible, d.ineligible_reason, d.metrics
    FROM desired d
    WHERE (SELECT changed FROM different)
    ON CONFLICT (domain_ref, source_kind, source_ref) DO UPDATE SET
        snapshot_ref = EXCLUDED.snapshot_ref,
        computed_at = EXCLUDED.computed_at,
        bucket_rank = EXCLUDED.bucket_rank,
        display_title = EXCLUDED.display_title,
        summary = EXCLUDED.summary,
        eligible = EXCLUDED.eligible,
        ineligible_reason = EXCLUDED.ineligible_reason,
        metrics = EXCLUDED.metrics
), published AS (
    INSERT INTO linggan_topic_pool_candidate_generation (domain_ref, snapshot_ref, computed_at, counts)
    SELECT $1, g.snapshot_ref, $2::timestamptz, c.summary
    FROM generation g CROSS JOIN counts c
    ON CONFLICT (domain_ref) DO UPDATE SET
        snapshot_ref = EXCLUDED.snapshot_ref,
        computed_at = EXCLUDED.computed_at,
        counts = EXCLUDED.counts
)
SELECT (SELECT changed FROM different) AS changed,
       (SELECT snapshot_ref FROM generation) AS snapshot_ref,
       (SELECT summary FROM counts) AS counts
