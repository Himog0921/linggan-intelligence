-- Do not backdate the activation window or turn old member nominations into
-- new ones. Enqueue accepted historical keys; P11 checks current eligibility.
INSERT INTO insights_research_change(source_kind,source_key,event_version,
        domain_ref,work_ref,profile_ref,target_key,occurred_at)
SELECT 'comment_discovered', p.subject_ref::text,$3||':'||latest.material_ref::text,
       p.domain_ref,p.subject_ref,p.profile_ref,latest.comment_external_id,
       to_timestamp(latest.published_at_epoch_ms::numeric/1000)
FROM insights_note_semantic_profile p
JOIN insights_research_active_scope s ON s.domain_ref=p.domain_ref AND s.purpose='operating'
JOIN insights_external_scope x ON x.domain_ref=p.domain_ref
    AND x.content_public_ref=p.subject_ref AND x.role='primary'
CROSS JOIN LATERAL (
 SELECT DISTINCT ON(c.comment_external_id) c.material_ref,c.comment_external_id,c.published_at_epoch_ms
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE c.content_public_ref=p.subject_ref AND nullif(btrim(c.comment_external_id),'') IS NOT NULL
 ORDER BY c.comment_external_id,linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
          c.created_at DESC,c.material_ref DESC
) latest
WHERE p.domain_ref=$1 AND p.profile_ref=ANY($2) AND p.visible AND p.source_kind='external_material'
ON CONFLICT DO NOTHING
