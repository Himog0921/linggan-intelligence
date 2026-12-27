, page AS MATERIALIZED (
 SELECT * FROM summary_filtered WHERE $8::uuid IS NULL OR
 (coalesce(position,'-Infinity'::numeric),profile_ref)<(coalesce($9::text::numeric,'-Infinity'::numeric),$8)
 ORDER BY position DESC NULLS LAST,profile_ref DESC LIMIT $10
)
SELECT (p.facts-'sample_refs'-'adoption_refs'-'manual_fields'-'detail_ref') ||
 jsonb_build_object('profile_ref',p.profile_ref,'domain_ref',p.domain_ref,'evaluation_ref',p.evaluation_ref,
 'source_kind',p.source_kind,'domain_name',p.domain_name,'domains',p.domains,'title',r.title,
 'event_at',p.event_at,'event_kind',p.event_kind,'first_seen_at',p.first_seen_at,
 'last_material_change_at',p.last_material_change_at,'first_qualified_observed_at',p.first_qualified_observed_at,
 'computed_at',p.computed_at,'rule_version',p.rule_version,'bookmarked',p.bookmarked_at IS NOT NULL,
 'request_ref',q.request_ref,'position',p.position::text,
 'days_remaining',CASE WHEN p.facts->>'due_date' IS NOT NULL THEN greatest(0,(p.facts->>'due_date')::date-($5::timestamptz AT TIME ZONE 'Asia/Shanghai')::date) END,
 'plan',CASE WHEN plan.plan_ref IS NOT NULL THEN jsonb_build_object('status',plan.status,
 'target_new_count',plan.target_new_count::text,'first_collected_count',plan.first_collected_count::text,
 'next_attempt_at',plan.next_attempt_at,'stop_reason',(SELECT stop_reason FROM insights_comment_plan_attempt a
 WHERE a.plan_ref=plan.plan_ref ORDER BY started_at DESC LIMIT 1)) END,
 'allowed_actions',CASE WHEN p.source_kind='own_publication' THEN ARRAY['bookmark','publication']
 WHEN q.request_ref IS NULL THEN ARRAY['bookmark','request_research'] ELSE ARRAY['bookmark','cancel_research'] END,
 'publication_url',CASE WHEN p.source_kind='own_publication' THEN '/ops/publications?domain='||p.domain_ref||'&publication_ref='||p.subject_ref END,
 'cover',media.images[1],'allowed_use',p.allowed_use,'study_preview',p.study_preview) ||
 CASE WHEN $6 IS NULL THEN '{}'::jsonb ELSE jsonb_build_object('images',media.images,'body',r.body,
 'author_name',r.author_name,'original_url',r.original_url,
 'previous_cover_ctr_tier',prev.facts->>'cover_ctr_tier',
 'previous_tier',coalesce(prev.facts->>'external_tier',prev.facts->>'own_perf_tier')) END AS item
FROM page p LEFT JOIN LATERAL (SELECT * FROM insights_reading x WHERE x.profile_ref=p.profile_ref LIMIT 1) r ON true
LEFT JOIN insights_semantic_evaluation prev ON prev.profile_ref=p.profile_ref AND prev.evaluation_ref=coalesce(nullif($11,p.evaluation_ref),p.previous_evaluation_ref)
LEFT JOIN insights_research_request q ON q.profile_ref=p.profile_ref AND q.member_ref=$1 AND q.status='pending'
LEFT JOIN insights_comment_plan plan ON p.source_kind='external_material' AND plan.content_public_ref=p.subject_ref
CROSS JOIN LATERAL (
 SELECT CASE WHEN p.source_kind='own_publication' THEN
 CASE WHEN EXISTS(SELECT FROM linggan_ops_publication_cover c WHERE c.publication_ref=p.subject_ref)
 OR EXISTS(SELECT FROM linggan_ops_publication_media_projection mp JOIN linggan_ops_publication op USING(publication_ref)
 WHERE mp.publication_ref=p.subject_ref AND mp.publication_version=op.native_version)
 THEN ARRAY['/ops/covers/'||p.subject_ref] ELSE ARRAY[]::text[] END
 ELSE ARRAY(SELECT '/api/insights/discovery/notes/'||p.profile_ref||'/images/'||i.materialization_ref
 FROM insights_image i WHERE i.content_public_ref=p.subject_ref
 ORDER BY (purpose='cover') DESC,display_ordinal,slot_key LIMIT CASE WHEN $6 IS NULL THEN 1 ELSE 100 END) END AS images
) media
ORDER BY p.position DESC NULLS LAST,p.profile_ref DESC
