-- Appended to facts.sql. $6 literal query; $7 voice; $8 study filter;
-- $9 received-before; $10 work-after; $11 external-id-after; $12 page size plus one; $13 signal kind;
-- $14 sort (received_desc | like_desc); $15 minimum known likes; $16 post usage (all | used | unused);
-- $17 like-count-after (NULL with a cursor means the page continues inside the unknown-likes tail);
-- $18 rows to skip for a numbered page (0 with a cursor); $19 optional Problem filter.
, signal_kinds AS MATERIALIZED (
    SELECT original.content_public_ref,original.comment_external_id,
           array_agg(DISTINCT label.kind ORDER BY label.kind) AS kinds
    FROM success
    JOIN linggan_comment_research_result result USING(request_ref)
    JOIN linggan_material_comment original ON original.material_ref=success.source_ref
    JOIN latest ON latest.material_ref=original.material_ref
    CROSS JOIN LATERAL (
        SELECT signal.value->>'kind' AS kind
        FROM jsonb_array_elements(COALESCE(result.result->'signals','[]'::jsonb)) signal
        UNION ALL
        -- A positive promotion judgment is a directory label even when no research signal was emitted.
        SELECT 'promotion'
        WHERE result.result->>'outcome' = 'no_signal'
          AND CASE
              WHEN result.result ? 'reasonCode' THEN result.result->>'reasonCode' = 'promotion'
              -- Legacy rows have only free-text reasons. Match explicit positive judgments.
              ELSE result.result->>'reason' ~ '^[[:space:]]*(纯[[:space:]]*)?(广告[[:space:]]*[/／、][[:space:]]*)?(引流|导流)(话术|内容)?([[:space:]，。；：、,.;:]|$)'
                OR result.result->>'reason' ~ '[，,][[:space:]]*属于引流[[:space:]]*[/／][[:space:]]*招揽[。.]?[[:space:]]*$'
          END
    ) label
    WHERE latest.observation_role='primary'
      AND NOT EXISTS(SELECT 1 FROM linggan_material_comment_restriction restriction
        WHERE restriction.content_public_ref=original.content_public_ref
          AND restriction.comment_external_id IN (original.comment_external_id,original.parent_comment_external_id))
    GROUP BY original.content_public_ref,original.comment_external_id
), problem_requests AS MATERIALIZED (
    -- The current results that support the Problem the requested one resolves to through active
    -- merge redirects. A Problem of another domain, a V1 definition or one whose defining source
    -- was withdrawn reads the same as one that does not exist: no comment matches.
    SELECT DISTINCT support.request_ref
    FROM linggan_comment_problem_resolution requested
    JOIN linggan_comment_problem_definition definition ON definition.problem_ref = requested.problem_ref
    JOIN linggan_comment_problem_support support ON support.problem_ref = requested.current_ref
    WHERE $19::uuid IS NOT NULL AND requested.problem_ref = $19::uuid
      AND definition.domain_ref = $1 AND definition.origin_invocation_ref IS NOT NULL
      AND support.domain_ref = $1
      AND NOT EXISTS (SELECT 1 FROM linggan_comment_problem_withdrawn_source withdrawn
                      WHERE withdrawn.problem_ref = requested.current_ref)
), /*COMMENT_LIKE_HEADS*/, usage_heads AS MATERIALIZED (
    SELECT DISTINCT ON (event.content_public_ref, event.comment_external_id)
           event.content_public_ref, event.comment_external_id,
           event.action AS usage_action, event.recorded_at AS usage_recorded_at
    FROM linggan_comment_post_usage_event event
    WHERE event.recorded_at <= $2::timestamptz
      AND ($4::uuid IS NULL OR event.content_public_ref = $4)
      AND ($5::text IS NULL OR event.comment_external_id = $5)
    ORDER BY event.content_public_ref, event.comment_external_id,
             event.recorded_at DESC, event.event_ref DESC
), scoped AS MATERIALIZED (
    SELECT qualified.*, COALESCE(signal_kinds.kinds, ARRAY[]::text[]) AS signal_kinds,
           like_heads.like_count, like_heads.like_observed_at,
           usage_heads.usage_action, usage_heads.usage_recorded_at,
           ($6::text IS NULL OR (readable AND research_text ILIKE $6 ESCAPE E'\\')) AS matches_search,
           (readable AND clean_state IN ('direct', 'context')) AS is_displayable
    FROM qualified
    LEFT JOIN signal_kinds USING (content_public_ref, comment_external_id)
    LEFT JOIN like_heads USING (content_public_ref, comment_external_id)
    LEFT JOIN usage_heads USING (content_public_ref, comment_external_id)
    WHERE ($7 = 'all' OR voice_role = $7 OR ($7 = 'reader_and_unknown' AND voice_role <> 'creator'))
      AND ($13::text IS NULL OR $13::text = ANY(COALESCE(signal_kinds.kinds, ARRAY[]::text[])))
      AND ($15::bigint IS NULL OR like_heads.like_count >= $15::bigint)
      AND ($19::uuid IS NULL OR qualified.effective_request_ref IN (SELECT request_ref FROM problem_requests))
      AND CASE $16::text
          WHEN 'all' THEN true
          WHEN 'used' THEN usage_heads.usage_action = 'marked'
          WHEN 'unused' THEN usage_heads.usage_action IS DISTINCT FROM 'marked'
          ELSE false
      END
      AND CASE $8
          WHEN 'all' THEN true
          WHEN 'never_studied' THEN latest_request_ref IS NULL
          WHEN 'in_progress' THEN in_progress
          WHEN 'studied' THEN effective_request_ref IS NOT NULL
          WHEN 'needs_context' THEN latest_state = 'needs_context'
          WHEN 'failed' THEN latest_state = 'failed'
          ELSE false
      END
), page AS MATERIALIZED (
    -- received_desc keeps the original order. like_desc orders by the known count with unknown
    -- counts last, then by the same received/work/comment tie-break; the keyset mirrors that order.
    SELECT * FROM (
        SELECT scoped.*,
               (created_at < $9::timestamptz
                OR (created_at = $9::timestamptz
                    AND (content_public_ref > $10::uuid
                         OR (content_public_ref = $10::uuid
                             AND comment_external_id COLLATE "C" > $11::text COLLATE "C"))))
                 AS after_received_key
        FROM scoped
        WHERE matches_search AND is_displayable
    ) positioned
    WHERE $9::timestamptz IS NULL
       OR ($14::text = 'received_desc' AND after_received_key)
       OR ($14::text = 'like_desc' AND $17::bigint IS NOT NULL
           AND (like_count IS NULL OR like_count < $17::bigint
                OR (like_count = $17::bigint AND after_received_key)))
       OR ($14::text = 'like_desc' AND $17::bigint IS NULL
           AND like_count IS NULL AND after_received_key)
    ORDER BY CASE WHEN $14::text = 'like_desc' THEN like_count END DESC NULLS LAST,
             created_at DESC, content_public_ref, comment_external_id COLLATE "C"
    LIMIT $12 OFFSET $18::bigint
), totals AS (
    -- Counts cover the whole filter regardless of cursor, offset or page size.
    SELECT count(*) FILTER (WHERE visible) AS displayable,
           count(*) FILTER (WHERE visible AND exclusion_reason IS NULL) AS eligible,
           count(*) FILTER (WHERE visible AND effective_request_ref IS NOT NULL) AS studied,
           count(*) FILTER (WHERE visible AND in_progress) AS in_progress,
           count(*) FILTER (WHERE visible AND latest_state = 'needs_context') AS needs_context,
           count(*) FILTER (WHERE visible AND latest_state = 'failed') AS failed,
           count(*) FILTER (WHERE visible AND voice_role = 'creator') AS creator_voice,
           count(*) FILTER (WHERE visible AND voice_role = 'unknown') AS unknown_identity,
           count(*) FILTER (WHERE matches_search AND readable AND cached_source_ref IS NOT NULL) AS indexed,
           count(*) FILTER (WHERE readable AND cached_source_ref IS NULL) AS pending,
           count(*) FILTER (WHERE matches_search AND readable AND clean_state IN ('dropped', 'anomaly')) AS text_not_researchable,
           count(*) FILTER (WHERE source_restricted) AS source_restricted,
           count(*) FILTER (WHERE NOT source_restricted AND NOT readable) AS body_unavailable
    FROM (SELECT scoped.*, matches_search AND is_displayable AS visible FROM scoped) counts
)
SELECT jsonb_build_object(
    -- Every row of the current filter the page draws from, ignoring the cursor position.
    'totalCount', totals.displayable,
    'currentSource', (SELECT jsonb_build_object(
        'commentKey', jsonb_build_object('workRef', content_public_ref, 'commentExternalId', comment_external_id),
        'sourceRef', material_ref,
        'sourceState', CASE WHEN source_restricted THEN 'restricted' WHEN readable THEN 'known' ELSE 'unknown' END,
        'displayState', CASE
            WHEN source_restricted THEN 'restricted'
            WHEN NOT readable THEN 'body_unavailable'
            WHEN cached_source_ref IS NULL THEN 'index_pending'
            WHEN clean_state NOT IN ('direct', 'context') THEN 'not_displayable'
            ELSE 'displayable' END,
        'cleanState', CASE WHEN readable THEN clean_state ELSE NULL END,
        'parentCommentKey', CASE WHEN parent_comment_external_id IS NULL THEN NULL
            ELSE jsonb_build_object('workRef', content_public_ref, 'commentExternalId', parent_comment_external_id) END
    ) FROM qualified WHERE $5::text IS NOT NULL),
    'indexCoverage', jsonb_build_object(
        'state', CASE WHEN totals.pending = 0 THEN 'ready' ELSE 'partial' END,
        'indexedCount', totals.indexed,
        'pendingCount', CASE WHEN $6::text IS NOT NULL AND totals.pending > 0 THEN NULL ELSE totals.pending END,
        'asOf', $2::text
    ),
    'summary', jsonb_build_object(
        'displayableCommentCount', totals.displayable,
        'eligibleCommentCount', totals.eligible,
        'studiedCommentCount', totals.studied,
        'inProgressCommentCount', totals.in_progress,
        'needsContextCount', totals.needs_context,
        'failedCount', totals.failed,
        'creatorVoiceCount', totals.creator_voice,
        'unknownIdentityCount', totals.unknown_identity,
        'textNotResearchableCount', totals.text_not_researchable,
        'sourceRestrictedCount', CASE WHEN $6::text IS NULL THEN totals.source_restricted END,
        'bodyUnavailableCount', CASE WHEN $6::text IS NULL THEN totals.body_unavailable END
    ),
    'rows', COALESCE((SELECT jsonb_agg(jsonb_build_object(
        'position', jsonb_build_object(
            'receivedAt', to_char(page.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
            'workRef', page.content_public_ref, 'commentExternalId', page.comment_external_id,
            'likeCount', page.like_count
        ),
        'item', jsonb_build_object(
            'commentKey', jsonb_build_object('workRef', page.content_public_ref, 'commentExternalId', page.comment_external_id),
            'sourceRef', page.material_ref, 'commentText', raw.body_text,
            'observationRole', page.observation_role,
            'researchText', page.research_text, 'voiceRole', page.voice_role,
            'cleanState', page.clean_state, 'cleanReasons', page.clean_reasons, 'sourceState', 'known',
            'studyEligibility', jsonb_build_object('eligible', page.exclusion_reason IS NULL,
                'reasons', CASE WHEN page.exclusion_reason IS NULL THEN '[]'::jsonb ELSE jsonb_build_array(page.exclusion_reason) END),
            'latestStudy', CASE WHEN page.latest_request_ref IS NULL THEN NULL ELSE jsonb_build_object(
                'requestRef', page.latest_request_ref, 'state', page.latest_state,
                'createdAt', to_char(page.latest_created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                'finishedAt', to_char(page.latest_finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                'inputComparison', CASE WHEN NOT page.latest_raw_same THEN 'changed' ELSE 'unknown' END,
                'sourceState', page.latest_source_state
            ) END,
            'effectiveStudy', CASE WHEN page.effective_request_ref IS NULL THEN NULL ELSE jsonb_build_object(
                'requestRef', page.effective_request_ref, 'state', page.effective_state,
                'createdAt', to_char(page.effective_created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                'finishedAt', to_char(page.effective_finished_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
                'inputComparison', CASE WHEN NOT page.effective_raw_same THEN 'changed' ELSE 'unknown' END,
                'sourceState', page.effective_source_state
            ) END,
            'effectiveState', CASE
                WHEN page.effective_request_ref IS NULL THEN 'none'
                WHEN NOT page.effective_raw_same THEN 'source_changed'
                WHEN page.exclusion_reason IS NOT NULL OR page.effective_source_state <> 'known' THEN 'source_unavailable'
                ELSE 'recorded'
            END,
            'signalKinds', to_jsonb(page.signal_kinds),
            'observedAt', to_char(linggan_material_observed_at(page.observed_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
            'receivedAt', to_char(page.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
            'authorDisplayName', page.author_display_name, 'authorExternalId', page.author_external_id,
            'parentCommentKey', CASE WHEN page.parent_comment_external_id IS NULL THEN NULL
                ELSE jsonb_build_object('workRef', page.content_public_ref, 'commentExternalId', page.parent_comment_external_id) END,
            'likeCount', page.like_count,
            'likeCountAsOf', CASE WHEN page.like_count IS NULL THEN NULL
                ELSE to_char(linggan_material_observed_at(page.like_observed_at) AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') END,
            'publishedAt', NULL,
            'postUsage', jsonb_build_object(
                'state', CASE WHEN page.usage_action = 'marked' THEN 'used' ELSE 'unused' END,
                'markedAt', CASE WHEN page.usage_action = 'marked'
                    THEN to_char(page.usage_recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') END
            )
        )
    ) ORDER BY CASE WHEN $14::text = 'like_desc' THEN page.like_count END DESC NULLS LAST,
               page.created_at DESC, page.content_public_ref, page.comment_external_id COLLATE "C")
      FROM page JOIN linggan_material_comment raw ON raw.material_ref = page.material_ref), '[]'::jsonb)
) FROM totals;
