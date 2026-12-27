-- The exact source and the latest accepted rows for this stable key and its
-- credible direct target are sufficient. No whole-thread read is needed.
WITH current_comment AS MATERIALIZED (
    SELECT c.* FROM linggan_material_comment c
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.content_public_ref=$1 AND c.comment_external_id=$3
    ORDER BY linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
             c.created_at DESC,c.material_ref DESC LIMIT 1
), source AS (
    SELECT c.*, a.accepted_at, nullif(btrim(c.author_external_id),'') AS speaker,
           linggan_material_confirmed_reply_target(c.parent_comment_external_id,
               c.root_comment_external_id,c.parent_identity_source_field) AS target_id
    FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    JOIN current_comment live ON live.body_text=c.body_text AND live.body_state='KNOWN'
     AND live.root_comment_external_id=c.root_comment_external_id AND live.is_reply=c.is_reply
     AND live.parent_comment_external_id IS NOT DISTINCT FROM c.parent_comment_external_id
     AND live.parent_identity_source_field IS NOT DISTINCT FROM c.parent_identity_source_field
     AND nullif(btrim(live.author_external_id),'') IS NOT DISTINCT FROM nullif(btrim(c.author_external_id),'')
    WHERE c.content_public_ref=$1 AND c.material_ref=$2 AND c.comment_external_id=$3
      AND c.body_state='KNOWN'
)
SELECT s.body_text AS raw_text,s.is_reply,s.target_id,
       to_char(coalesce(linggan_material_observed_at(s.observed_at),s.accepted_at) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at,
       to_char(to_timestamp(s.published_at_epoch_ms::numeric / 1000) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS occurred_at,
       CASE WHEN parent.body_state='KNOWN' AND parent.root_comment_external_id=s.root_comment_external_id
                 AND nullif(btrim(parent.author_external_id),'') IS DISTINCT FROM btrim(author.author_external_id)
                 AND NOT EXISTS(SELECT FROM insights_first_party_author a
                     WHERE a.platform=work.platform AND btrim(a.platform_user_id)=btrim(parent.author_external_id))
                 AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction r
                    WHERE r.content_public_ref=$1 AND r.comment_external_id=parent.parent_comment_external_id)
             THEN parent.body_text END AS parent_text,
       nullif(btrim(parent.author_external_id),'') AS parent_speaker,s.speaker
FROM source s
JOIN linggan_material_content work ON work.public_ref=s.content_public_ref
CROSS JOIN LATERAL linggan_material_content_author_at(work.public_ref, scope_001_now()) author
LEFT JOIN LATERAL (
    SELECT c.* FROM linggan_material_comment c JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.content_public_ref=$1 AND c.comment_external_id=s.target_id
    ORDER BY linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
             c.created_at DESC,c.material_ref DESC LIMIT 1
) parent ON true
WHERE nullif(btrim(author.author_external_id),'') IS NOT NULL
  AND btrim(author.author_external_id) IS DISTINCT FROM s.speaker
  AND NOT EXISTS(SELECT FROM insights_first_party_author a WHERE a.platform=work.platform AND btrim(a.platform_user_id)=s.speaker)
  AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction r WHERE r.content_public_ref=$1
      AND r.comment_external_id IN(s.comment_external_id,s.root_comment_external_id,s.parent_comment_external_id))
