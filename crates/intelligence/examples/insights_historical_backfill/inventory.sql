-- Prior saved cards define the sample strata. Live supply still rechecks the
-- snapshot, current authorizations, source availability, and evidence locations.
WITH candidates AS MATERIALIZED (
 SELECT p.profile_ref,p.subject_ref AS work_ref,f.computed_at
 FROM insights_note_semantic_profile p
 JOIN insights_external_scope x ON x.content_public_ref=p.subject_ref AND x.domain_ref=p.domain_ref
 JOIN insights_semantic_evaluation f USING(evaluation_ref)
 JOIN observation_domain d ON d.domain_ref=p.domain_ref AND d.status='active'
 WHERE p.domain_ref=$1 AND p.visible AND p.source_kind='external_material'
   AND x.role='primary' AND f.facts->>'channel_a_auto'='true'
   AND ($2::uuid[] IS NULL OR p.profile_ref=ANY($2))
), old_cards AS MATERIALIZED (
 SELECT DISTINCT s.work_ref FROM linggan_content_understanding_saved_core s
 JOIN candidates p USING(work_ref)
 JOIN linggan_content_understanding_request r USING(request_ref)
 JOIN linggan_ai_research_item_outcome o USING(item_ref)
 WHERE r.domain_ref=$1 AND s.method_version='content-understanding.l1.v1'
   AND EXISTS(SELECT FROM insights_research_usage u
     WHERE u.domain_ref=r.domain_ref AND u.content_public_ref=s.work_ref)
), current_comments AS MATERIALIZED (
 SELECT DISTINCT ON (c.content_public_ref,c.comment_external_id)
  c.content_public_ref AS work_ref,c.comment_external_id,c.root_comment_external_id,
  c.material_ref,c.is_reply,c.body_state,c.body_text,
  linggan_material_confirmed_reply_target(c.parent_comment_external_id,
    c.root_comment_external_id,c.parent_identity_source_field) AS parent_key
 FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
 JOIN candidates p ON p.work_ref=c.content_public_ref
 WHERE nullif(btrim(c.comment_external_id),'') IS NOT NULL
 ORDER BY c.content_public_ref,c.comment_external_id,
  linggan_material_observed_at(c.observed_at) DESC NULLS LAST,c.created_at DESC,c.material_ref DESC
), readable AS MATERIALIZED (
 SELECT c.* FROM current_comments c
 WHERE c.body_state='KNOWN' AND nullif(btrim(c.body_text),'') IS NOT NULL
   AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction r
     WHERE r.content_public_ref=c.work_ref AND r.comment_external_id=c.comment_external_id)
), threads AS (
 SELECT DISTINCT ON (reply.work_ref) reply.work_ref,
        ARRAY[root.material_ref,parent.material_ref,reply.material_ref] AS comment_refs
 FROM readable reply
 JOIN readable parent ON parent.work_ref=reply.work_ref AND parent.comment_external_id=reply.parent_key
  AND parent.root_comment_external_id=reply.root_comment_external_id AND parent.is_reply
 JOIN readable root ON root.work_ref=reply.work_ref AND root.comment_external_id=reply.root_comment_external_id
  AND NOT root.is_reply
 WHERE reply.is_reply AND parent.comment_external_id<>reply.comment_external_id
 ORDER BY reply.work_ref,reply.material_ref,parent.material_ref,root.material_ref
)
SELECT p.profile_ref,p.work_ref,old.work_ref IS NOT NULL AS has_old_card,coalesce(t.comment_refs,'{}'::uuid[]) AS comment_refs,
 EXISTS (SELECT FROM insights_research_change c
     WHERE c.domain_ref=$1 AND c.work_ref=p.work_ref
       AND ((c.source_kind='profile' AND starts_with(c.event_version,'d3-history.v1:'))
         OR (c.source_kind='history_work' AND starts_with(c.event_version,'history-work.v1:')))) AS already_selected
FROM candidates p LEFT JOIN threads t USING(work_ref) LEFT JOIN old_cards old USING(work_ref)
ORDER BY p.computed_at DESC,p.work_ref;
