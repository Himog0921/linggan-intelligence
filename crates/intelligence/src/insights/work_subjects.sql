-- $1 member, $2 ledger member scope, $3 readable domains, $4 reading domain,
-- $5 validated subjects. Every branch must establish source access before mapping.
WITH requested AS MATERIALIZED (
 SELECT input.* FROM jsonb_to_recordset($5::jsonb)
   AS input(key text, source_kind text, subject_ref uuid, plan_ref uuid)
 WHERE $4::uuid=ANY($3) AND EXISTS(
       SELECT FROM observation_domain d WHERE d.domain_ref=$4 AND d.status='active')
), corpus AS MATERIALIZED (
 SELECT r.key,c.public_ref,c.platform,c.content_external_id
 FROM requested r JOIN linggan_material_content c ON c.public_ref=r.subject_ref
 WHERE r.source_kind='corpus'
 AND EXISTS (SELECT FROM linggan_material_domain_usage u WHERE u.content_public_ref=c.public_ref AND u.domain_ref=$4)
 AND NOT EXISTS (SELECT FROM collection_material_retirement retired WHERE retired.content_public_ref=c.public_ref)
), publication_links AS (
 SELECT c.key,p.publication_ref FROM corpus c
 JOIN linggan_ops_publication p ON p.platform=c.platform AND btrim(p.platform_content_id)=c.content_external_id
 WHERE nullif(c.content_external_id,'') IS NOT NULL
 UNION
 SELECT c.key,p.publication_ref FROM corpus c
 JOIN linggan_ops_publication_material_projection m ON m.content_public_ref=c.public_ref
 JOIN linggan_ops_publication p ON p.publication_ref=m.publication_ref AND p.native_version IS NOT DISTINCT FROM m.publication_version
), publications AS (
 SELECT r.key,r.subject_ref AS publication_ref,true AS local_domain FROM requested r WHERE r.source_kind='publication'
 UNION ALL
 SELECT l.key,l.publication_ref,false FROM publication_links l
), visible_publications AS MATERIALIZED (
 SELECT requested.key,p.publication_ref,origin.domain_ref,
        CASE WHEN s.identity_state='own' OR p.platform<>'xhs' THEN 'own' ELSE 'unverified' END AS identity_state
 FROM publications requested JOIN linggan_ops_publication p USING(publication_ref)
 LEFT JOIN linggan_ops_account a ON a.account_ref=p.account_ref
 JOIN observation_domain origin ON origin.domain_ref=coalesce(a.domain_ref,p.native_business_domain_ref)
 LEFT JOIN insights_publications s USING(publication_ref)
 WHERE origin.status='active' AND origin.domain_ref=ANY($3)
 AND (NOT requested.local_domain OR origin.domain_ref=$4)
 AND linggan_ops_publication_visible(p,a,$2::uuid[],$1)
), subject_candidates AS (
 SELECT r.key,r.subject_ref AS profile_ref,NULL::uuid AS pinned_evaluation_ref
 FROM requested r WHERE r.source_kind IN ('discovery','topic_source')
 UNION ALL
 SELECT r.key,p.profile_ref,saved.evaluation_ref
 FROM requested r JOIN insights_personal_writing_plan plan
   ON plan.plan_ref=r.plan_ref AND plan.owner_member_ref=$1 AND plan.domain_ref=$4
 CROSS JOIN LATERAL jsonb_array_elements(plan.document->'materials') AS card(item)
 JOIN insights_note_semantic_profile p ON p.profile_ref::text=item->'source'->>'profile_ref'
 JOIN insights_semantic_evaluation saved ON saved.profile_ref=p.profile_ref
    AND saved.evaluation_ref::text=item->'source'->>'evaluation_ref'
 WHERE r.source_kind='plan_material' AND item->>'id'=r.subject_ref::text AND item->'source'->>'kind'='work'
 UNION ALL
 SELECT c.key,p.profile_ref,NULL::uuid FROM corpus c
 JOIN insights_note_semantic_profile p ON p.subject_ref=c.public_ref AND p.domain_ref=$4 AND p.source_kind='external_material'
 UNION ALL
 SELECT v.key,p.profile_ref,NULL::uuid FROM visible_publications v
 JOIN insights_note_semantic_profile p ON p.subject_ref=v.publication_ref AND p.domain_ref=v.domain_ref AND p.source_kind='own_publication'
 WHERE v.identity_state='own'
), matched AS MATERIALIZED (
 SELECT c.key,c.pinned_evaluation_ref,p.profile_ref,p.domain_ref,p.subject_ref,p.source_kind,e.evaluation_ref,e.rule_version,e.computed_at,e.facts,
 ext.role,
 CASE WHEN p.source_kind='own_publication' THEN 'review_only'
      WHEN p.domain_ref<>$4 OR ext.role='reference' OR policy.purpose='expression' THEN 'expression_only'
      ELSE 'content' END AS allowed_use,
 b.bookmarked_at IS NOT NULL AS bookmarked
 FROM subject_candidates c
 JOIN insights_note_semantic_profile p ON p.profile_ref=c.profile_ref AND p.visible
 JOIN observation_domain d ON d.domain_ref=p.domain_ref AND d.status='active'
 JOIN insights_semantic_evaluation e ON e.evaluation_ref=p.evaluation_ref
 LEFT JOIN insights_external_scope ext ON p.source_kind='external_material' AND ext.content_public_ref=p.subject_ref AND ext.domain_ref=p.domain_ref
 LEFT JOIN insights_publications own ON p.source_kind='own_publication' AND own.publication_ref=p.subject_ref
   AND own.domain_ref=p.domain_ref AND own.identity_state='own'
 LEFT JOIN linggan_ops_publication ledger ON ledger.publication_ref=own.publication_ref
 LEFT JOIN linggan_ops_account account ON account.account_ref=ledger.account_ref
 LEFT JOIN LATERAL (SELECT purpose FROM insights_research_policy_revision pr WHERE pr.domain_ref=p.domain_ref
                     ORDER BY revision DESC LIMIT 1) policy ON p.source_kind='external_material'
 LEFT JOIN insights_member_bookmark b ON b.member_ref=$1 AND b.source_kind=p.source_kind
   AND b.subject_ref=p.subject_ref AND b.removed_at IS NULL
 WHERE p.domain_ref=ANY($3) AND ((p.source_kind='external_material' AND ext.role IS NOT NULL) OR
       (own.publication_ref IS NOT NULL AND linggan_ops_publication_visible(ledger,account,$2::uuid[],$1)))
), scoped AS (
 SELECT DISTINCT ON (profile_ref) *,NULL::jsonb AS q,scope_001_now() AS as_of,$6::uuid[] AS verified_sources FROM matched ORDER BY profile_ref
), visible_unmapped AS (
 SELECT c.key,'unverified' AS identity_state FROM corpus c
 UNION ALL SELECT v.key,v.identity_state FROM visible_publications v
)
