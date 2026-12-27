SELECT s.domain_ref,p.publication_ref AS subject_ref,t.config,t.rule_version,
 coalesce(p.source_created_at,b.applied_at,registered.created_at,p.published_at,$2::timestamptz)::text AS first_seen_at,
 jsonb_build_object('source_time_gap',coalesce(p.source_created_at,b.applied_at,registered.created_at,p.published_at) IS NULL,
 'view_count',CASE WHEN v.report_kind='value' THEN v.view_count END,
 'first_hit_at',least(
 (SELECT min(as_of) FROM linggan_ops_view_report WHERE publication_ref=p.publication_ref
  AND recorded_at<=$2::timestamptz AND report_kind='value' AND view_count>=(t.config->>'own_read_qualified_min_views')::bigint),
 (SELECT min(recorded_at) FROM linggan_ops_cover_click_rate_report WHERE publication_ref=p.publication_ref
  AND recorded_at<=$2::timestamptz AND rate_bps>=(t.config->>'own_cover_excellent_min_bps')::int)),
 'qualification_at',least(
 CASE WHEN v.report_kind='value' AND v.view_count>=(t.config->>'own_read_qualified_min_views')::bigint
 THEN (SELECT min(as_of) FROM linggan_ops_view_report r WHERE r.publication_ref=p.publication_ref AND r.recorded_at<=$2::timestamptz
 AND r.view_count>=(t.config->>'own_read_qualified_min_views')::bigint AND r.report_sequence>coalesce((
 SELECT max(report_sequence) FROM linggan_ops_view_report WHERE publication_ref=p.publication_ref AND recorded_at<=$2::timestamptz
 AND view_count<(t.config->>'own_read_qualified_min_views')::bigint),0)) END,
 CASE WHEN ctr.rate_bps>=(t.config->>'own_cover_excellent_min_bps')::int THEN
 (SELECT min(recorded_at) FROM linggan_ops_cover_click_rate_report r WHERE r.publication_ref=p.publication_ref AND r.recorded_at<=$2::timestamptz
 AND r.rate_bps>=(t.config->>'own_cover_excellent_min_bps')::int AND r.report_sequence>coalesce((
 SELECT max(report_sequence) FROM linggan_ops_cover_click_rate_report WHERE publication_ref=p.publication_ref AND recorded_at<=$2::timestamptz
 AND rate_bps<(t.config->>'own_cover_excellent_min_bps')::int),0)) END),
 'view_state',coalesce(v.report_kind,'NOT_OBSERVED'),'views_as_of',v.as_of,'view_ref',v.report_ref,
 'cover_ctr_bps',CASE WHEN ctr.report_sequence IS NOT NULL THEN ctr.rate_bps
 WHEN p.cover_click_rate BETWEEN 0 AND 100 THEN round(p.cover_click_rate::numeric*100)::int END,
 'ctr_state',CASE WHEN ctr.report_sequence IS NOT NULL THEN CASE WHEN ctr.rate_bps IS NULL THEN 'cleared' ELSE 'KNOWN' END
 WHEN p.cover_click_rate IS NULL THEN 'NOT_OBSERVED' WHEN p.cover_click_rate BETWEEN 0 AND 100 THEN 'legacy_percent' ELSE 'PARSE_FAILED' END,
 'ctr_as_of',ctr.recorded_at,'ctr_sequence',ctr.report_sequence::text,'ctr_ref',ctr.request_ref,
 'like_count',CASE WHEN e.field_overrides?'likes' THEN (e.field_overrides->>'likes')::bigint ELSE f.like_count END,
 'comment_count',CASE WHEN e.field_overrides?'comments' THEN (e.field_overrides->>'comments')::bigint ELSE f.comment_count END,
 'collect_count',CASE WHEN e.field_overrides?'collects' THEN (e.field_overrides->>'collects')::bigint ELSE f.collect_count END,
 'metrics',coalesce(f.metric_sources,'{}'::jsonb)||coalesce(manual.metric_sources,'{}'::jsonb),
 'adoption_refs',refs.ids,
 'field_states',jsonb_build_object(
 'like_count',CASE WHEN e.field_overrides?'likes' THEN CASE WHEN e.field_overrides->>'likes' IS NULL THEN 'cleared' ELSE 'manual' END ELSE f.like_count_state END,
 'collect_count',CASE WHEN e.field_overrides?'collects' THEN CASE WHEN e.field_overrides->>'collects' IS NULL THEN 'cleared' ELSE 'manual' END ELSE f.collect_count_state END,
 'comment_count',CASE WHEN e.field_overrides?'comments' THEN CASE WHEN e.field_overrides->>'comments' IS NULL THEN 'cleared' ELSE 'manual' END ELSE f.comment_count_state END),
 'date_conflict',p.published_business_date<>p.native_published_on,'manual_version',e.version,'manual_fields',ARRAY(SELECT jsonb_object_keys(e.field_overrides) ORDER BY 1),
 'published_at',p.published_at,'published_business_date',dates.day,'age_days',($2::timestamptz AT TIME ZONE 'Asia/Shanghai')::date-dates.day,
 'due_date',dates.day+(t.config->>'own_maturity_days')::int,'publication_version',p.native_version,
 'latest_observed_at',greatest(v.recorded_at,ctr.recorded_at,refs.last_at,p.source_updated_at,registered.created_at)) AS facts
 FROM insights_publications s JOIN linggan_ops_publication p USING(publication_ref)
 JOIN insights_domain_thresholds threshold ON threshold.domain_ref=s.domain_ref AND threshold.effective_to IS NULL
 CROSS JOIN LATERAL (SELECT coalesce($4::jsonb,threshold.config) AS config,threshold.rule_version) t
 LEFT JOIN linggan_ops_import_batch b ON b.batch_ref=p.first_batch_ref
 LEFT JOIN linggan_ops_publication_operator_current e USING(publication_ref)
 LEFT JOIN LATERAL (SELECT min(created_at) AS created_at FROM linggan_ops_native_write_request WHERE record_ref=p.publication_ref) registered ON true
 LEFT JOIN LATERAL (SELECT * FROM linggan_ops_view_report WHERE publication_ref=p.publication_ref AND recorded_at<=$2::timestamptz ORDER BY report_sequence DESC LIMIT 1) v ON true
 LEFT JOIN LATERAL (SELECT * FROM linggan_ops_cover_click_rate_report WHERE publication_ref=p.publication_ref AND recorded_at<=$2::timestamptz ORDER BY report_sequence DESC LIMIT 1) ctr ON true
 LEFT JOIN LATERAL (WITH requested_fields AS (SELECT * FROM linggan_ops_publication_field_adoption WHERE publication_ref=p.publication_ref AND created_at<=$2::timestamptz) {fields}) f ON true
 LEFT JOIN LATERAL (
   SELECT jsonb_object_agg(fields.metric,jsonb_build_object('state',
        CASE WHEN e.field_overrides->>fields.field IS NULL THEN 'cleared' ELSE 'KNOWN' END,
        'value',(e.field_overrides->>fields.field)::bigint,'channel','ledger_manual',
        'observed_at',changed.created_at,'source_ref',changed.request_ref)) AS metric_sources
   FROM (VALUES ('likes','like_count'),('collects','collect_count'),('comments','comment_count')) AS fields(field,metric)
   LEFT JOIN LATERAL (
       SELECT request.created_at,change.request_ref FROM linggan_ops_publication_operator_change change
       JOIN linggan_ops_native_write_request request USING(request_ref)
       WHERE change.publication_ref=p.publication_ref AND change.version<=e.version
         AND (change.changes->'fields')?fields.field
       ORDER BY change.version DESC LIMIT 1
   ) changed ON true
   WHERE e.field_overrides?fields.field
 ) manual ON true
 LEFT JOIN LATERAL (SELECT array_agg(adoption_ref ORDER BY adoption_ref) ids,max(created_at) last_at
 FROM linggan_ops_publication_field_adoption WHERE publication_ref=p.publication_ref AND created_at<=$2::timestamptz
 AND publication_version IS NOT DISTINCT FROM p.native_version) refs ON true
 CROSS JOIN LATERAL (SELECT CASE WHEN p.published_business_date<>p.native_published_on THEN NULL
 ELSE coalesce(p.published_business_date,p.native_published_on) END AS day) dates
 WHERE s.identity_state='own' AND p.publication_ref=ANY($1) AND ($3::uuid IS NULL OR $3=s.domain_ref)
