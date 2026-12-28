-- Inspect identities accepted after the configured start. Compare the current
-- version, including when a newer acceptance carries an older observation.
WITH accepted AS (
 SELECT DISTINCT c.comment_external_id,s.policy_revision
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 JOIN insights_research_active_scope s ON s.domain_ref=$1
 WHERE c.content_public_ref=$2 AND a.accepted_at>=s.enabled_at
)
INSERT INTO insights_research_change(source_kind,source_key,event_version,domain_ref,
           work_ref,profile_ref,target_key,occurred_at)
SELECT 'comment_discovered',$2::uuid::text,latest.material_ref::text,$1,$2,$3,accepted.comment_external_id,
       to_timestamp(latest.published_at_epoch_ms::numeric / 1000)
FROM accepted
CROSS JOIN LATERAL (
 SELECT c.material_ref,c.published_at_epoch_ms
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE c.content_public_ref=$2 AND c.comment_external_id=accepted.comment_external_id
 ORDER BY linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
      c.created_at DESC,c.material_ref DESC LIMIT 1
) latest
WHERE NOT EXISTS(SELECT FROM insights_research_need n WHERE n.profile_ref=$3 AND n.lane='B'
    AND n.target_key=accepted.comment_external_id AND n.state NOT IN ('superseded','cancelled')
    AND n.policy_revision=accepted.policy_revision
    AND insights_comment_b_same_source((n.detail->>'source_ref')::uuid,latest.material_ref))
  AND NOT EXISTS(SELECT FROM insights_research_change c WHERE c.domain_ref=$1 AND c.work_ref=$2
    AND c.target_key=accepted.comment_external_id AND c.source_kind='comment_discovered'
    AND c.source_key=$2::uuid::text AND c.event_version=latest.material_ref::text)
ORDER BY accepted.comment_external_id LIMIT 40
ON CONFLICT DO NOTHING
