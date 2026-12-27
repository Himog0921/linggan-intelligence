-- Profile/usage events capture comments accepted after the configured start,
-- including a capture committed before the corresponding usage or profile.
INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,
           work_ref,profile_ref,target_key,occurred_at)
SELECT 'comment_discovered',$2::text,latest.material_ref::text,$1,$2,$3,latest.comment_external_id,
       to_timestamp(latest.published_at_epoch_ms::numeric / 1000)
FROM (
 SELECT DISTINCT ON(c.comment_external_id) c.comment_external_id,c.material_ref,c.published_at_epoch_ms
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 JOIN insights_research_active_scope s ON s.domain_ref=$1
 WHERE c.content_public_ref=$2 AND a.accepted_at>=s.enabled_at
  AND NOT EXISTS(SELECT FROM insights_research_need n WHERE n.profile_ref=$3 AND n.lane='B'
       AND n.target_key=c.comment_external_id)
 ORDER BY c.comment_external_id,linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
      c.created_at DESC,c.material_ref DESC LIMIT 40
) latest
ON CONFLICT DO NOTHING
