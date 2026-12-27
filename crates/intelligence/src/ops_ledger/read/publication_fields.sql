-- For publication p, choose one decision per field before testing its disposition.
-- A conflict or an explicit absence must never reveal an older adopted value.
SELECT max(value_text) FILTER (WHERE field_name = 'title' AND disposition = 'adopted') AS title,
       max(value_text) FILTER (WHERE field_name = 'body' AND disposition = 'adopted') AS body,
       max(value_count) FILTER (WHERE field_name = 'like_count' AND disposition = 'adopted') AS like_count,
       max(value_count) FILTER (WHERE field_name = 'collect_count' AND disposition = 'adopted') AS collect_count,
       max(value_count) FILTER (WHERE field_name = 'comment_count' AND disposition = 'adopted') AS comment_count,
       coalesce(max(disposition) FILTER (WHERE field_name = 'title'), 'not_provided') AS title_state,
       coalesce(max(disposition) FILTER (WHERE field_name = 'body'), 'not_provided') AS body_state,
       coalesce(max(disposition) FILTER (WHERE field_name = 'like_count'), 'not_provided') AS like_count_state,
       coalesce(max(disposition) FILTER (WHERE field_name = 'collect_count'), 'not_provided') AS collect_count_state,
       coalesce(max(disposition) FILTER (WHERE field_name = 'comment_count'), 'not_provided') AS comment_count_state,
       coalesce(max(disposition) FILTER (WHERE field_name = 'published_at'), 'not_provided') AS published_at_state,
       jsonb_object_agg(field_name,jsonb_build_object(
           'state',CASE WHEN disposition='adopted' AND value_count IS NOT NULL THEN 'KNOWN' ELSE disposition END,
           'value',CASE WHEN disposition='adopted' THEN value_count END, 'channel',source_kind,
           'observed_at',observed_at,'source_ref',adoption_ref
       )) FILTER (WHERE field_name IN ('like_count','collect_count','comment_count')) AS metric_sources
FROM (
    -- Date-only edits preserve the note version and the original observation.
    SELECT DISTINCT ON (f.field_name) f.field_name,
           CASE WHEN f.field_name='published_at' AND f.source_kind='receipt_detail'
                      AND p.native_published_on IS NOT NULL AND f.value_instant IS NOT NULL
                THEN CASE WHEN (f.value_instant AT TIME ZONE 'Asia/Shanghai')::date=p.native_published_on
                          THEN 'adopted' ELSE 'conflict' END
                ELSE f.disposition END AS disposition,
           f.value_text, f.value_count, f.source_kind, f.observed_at, f.adoption_ref
    FROM requested_fields f
    WHERE f.publication_version IS NOT DISTINCT FROM p.native_version
       OR (f.field_name IN ('title', 'body') AND f.source_kind = 'native_registration')
    ORDER BY f.field_name, (f.publication_version IS NOT DISTINCT FROM p.native_version) DESC,
             f.observed_at::timestamptz DESC, f.created_at DESC, f.adoption_ref DESC
) latest
