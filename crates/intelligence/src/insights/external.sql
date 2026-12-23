WITH live AS MATERIALIZED (
 SELECT s.*,t.config,t.rule_version FROM insights_external_scope s
 JOIN insights_domain_thresholds t ON t.domain_ref=s.domain_ref AND t.effective_to IS NULL
 WHERE s.content_public_ref=ANY($1) AND s.first_seen_at<=$2::timestamptz AND ($3::uuid IS NULL OR $3=s.domain_ref)
), obs AS MATERIALIZED (
 SELECT o.*,a.receipt_ref,linggan_material_observed_at(o.observed_at) AS observed
 FROM (
 SELECT content_public_ref,material_ref,package_ref,record_ordinal,'detail' AS channel,observed_at,created_at,
 like_count,collect_count,comment_count,like_count_state,collect_count_state,comment_count_state,published_at
 FROM linggan_material_content_detail WHERE content_public_ref=ANY($1)
 UNION ALL
 SELECT content_public_ref,material_ref,package_ref,record_ordinal,'discovery',observed_at,created_at,
 like_count,collect_count,comment_count,like_count_state,collect_count_state,comment_count_state,NULL
 FROM linggan_material_discovery_finding WHERE content_public_ref=ANY($1)
 ) o JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 WHERE (linggan_material_observed_at(o.observed_at)<=$2::timestamptz OR linggan_material_observed_at(o.observed_at) IS NULL)
 AND a.accepted_at<=$2::timestamptz AND o.created_at<=$2::timestamptz
), samples AS MATERIALIZED (
 SELECT DISTINCT ON(c.content_public_ref,c.comment_external_id) c.content_public_ref,c.material_ref,
 c.comment_external_id,c.body_text,c.author_external_id,c.body_state,linggan_material_observed_at(c.observed_at) AS observed,
 r.restricted_at
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 LEFT JOIN linggan_material_comment_restriction r USING(content_public_ref,comment_external_id)
 WHERE c.content_public_ref=ANY($1) AND (linggan_material_observed_at(c.observed_at)<=$2::timestamptz OR linggan_material_observed_at(c.observed_at) IS NULL)
 AND c.created_at<=$2::timestamptz AND a.accepted_at<=$2::timestamptz
 ORDER BY c.content_public_ref,c.comment_external_id,observed DESC NULLS LAST,c.created_at DESC,c.material_ref DESC
)
SELECT l.domain_ref,l.content_public_ref AS subject_ref,l.role,l.first_seen_at::text,l.config,l.rule_version,
 (SELECT jsonb_agg(to_jsonb(o) ORDER BY observed DESC NULLS LAST,created_at DESC,material_ref DESC)
  FROM obs o WHERE o.content_public_ref=l.content_public_ref) AS observations,
 author.author_external_id IS NOT NULL AS author_known,
 (SELECT jsonb_agg(jsonb_build_array(s.material_ref,
 CASE WHEN s.body_state='KNOWN' AND s.restricted_at IS NULL AND nullif(btrim(s.comment_external_id),'') IS NOT NULL
 AND s.observed IS NOT NULL THEN nullif(btrim(s.body_text),'') END,
 s.author_external_id=author.author_external_id,s.observed) ORDER BY s.material_ref)
 FROM samples s WHERE s.content_public_ref=l.content_public_ref) AS samples,
 EXISTS(SELECT FROM insights_research_request q JOIN insights_note_semantic_profile p USING(profile_ref)
 WHERE q.status='pending' AND p.subject_ref=l.content_public_ref AND p.domain_ref=l.domain_ref) AS nominated
FROM live l LEFT JOIN LATERAL linggan_material_content_author_at(l.content_public_ref,$2::timestamptz) author ON true
