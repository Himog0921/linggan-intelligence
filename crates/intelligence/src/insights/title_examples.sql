-- One authorized domain. The profile list is a preference, never a visibility grant.
-- Do not expand research fragments or verify evidence for a title-only lookup.
WITH titles AS MATERIALIZED (
 SELECT p.profile_ref,p.subject_ref,p.evaluation_ref,s.role,
        -- Match insights_reading, but resolve its fallback only for missing detail titles.
        coalesce(d.title,(SELECT r.title FROM insights_reading r WHERE r.profile_ref=p.profile_ref LIMIT 1)) AS title,
        f.like_count AS likes,f.collect_count AS saves,f.comment_count AS comments,
        f.external_tier AS tier,f.hook_check_state AS hook,f.featured,f.reason_codes AS reasons
 FROM insights_note_semantic_profile p
 JOIN insights_external_scope s ON s.content_public_ref=p.subject_ref AND s.domain_ref=p.domain_ref
 JOIN insights_semantic_evaluation e USING(evaluation_ref)
 CROSS JOIN LATERAL jsonb_to_record(e.facts) AS f(
   detail_ref uuid,like_count bigint,collect_count bigint,comment_count text,
   external_tier text,hook_check_state text,featured boolean,reason_codes jsonb)
 LEFT JOIN linggan_material_content_detail d ON d.material_ref=f.detail_ref
 WHERE p.visible AND p.domain_ref=$1 AND p.source_kind='external_material'
   AND e.computed_at<=(SELECT scope_001_now())
   AND f.external_tier IS DISTINCT FROM 'hook_induced'
   AND f.hook_check_state IS DISTINCT FROM 'CHECKED_HOOK_INDUCED'
), picks AS (
 -- A common word must not consume the slots for a rarer phrase.
 SELECT hit.profile_ref FROM unnest($2::text[]) term
 CROSS JOIN LATERAL (
   SELECT profile_ref FROM titles WHERE strpos(lower(title),lower(term))>0
   ORDER BY saves DESC NULLS LAST,likes DESC NULLS LAST,profile_ref LIMIT 12
 ) hit
 UNION
 SELECT profile_ref FROM titles WHERE profile_ref=ANY($3::uuid[])
 UNION
 (SELECT profile_ref FROM titles WHERE featured AND nullif(btrim(title),'') IS NOT NULL ORDER BY likes DESC NULLS LAST,profile_ref LIMIT 24)
)
SELECT jsonb_build_object(
 'profile_ref',t.profile_ref,'evaluation_ref',t.evaluation_ref,'domain_ref',d.domain_ref,
 'source_kind','external_material','domain_name',d.name,'title',t.title,
 'domains',jsonb_build_array(jsonb_build_object('domain_ref',d.domain_ref,'name',d.name,'role',t.role,'external_tier',t.tier)),
 'like_count',t.likes::text,'collect_count',t.saves::text,'comment_count',t.comments,
 'external_tier',t.tier,'hook_check_state',t.hook,'reason_codes',t.reasons,
 'bookmarked',b.bookmarked_at IS NOT NULL,'allowed_actions',ARRAY['bookmark'],
 'allowed_use',CASE WHEN t.role='reference' OR policy.purpose='expression' THEN 'expression_only' ELSE 'content' END,
 -- Resolve only thumbnails actually displayed, through the same live media checks.
 'cover','/api/insights/discovery/notes/'||t.profile_ref||'/cover')
FROM picks JOIN titles t USING(profile_ref)
JOIN observation_domain d ON d.domain_ref=$1 AND d.status='active'
LEFT JOIN insights_member_bookmark b ON b.member_ref=$4 AND b.source_kind='external_material'
    AND b.subject_ref=t.subject_ref AND b.removed_at IS NULL
LEFT JOIN (SELECT purpose FROM insights_research_policy_revision WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1) policy ON true
WHERE nullif(btrim(t.title),'') IS NOT NULL
ORDER BY t.saves DESC NULLS LAST,t.likes DESC NULLS LAST,t.profile_ref
