-- Resolve only this stable utterance and its proven direct target. Raw text is
-- returned only after the author and restriction gates have been evaluated.
WITH selected AS (
    SELECT c.*, a.accepted_at,
           linggan_material_confirmed_reply_target(c.parent_comment_external_id,
                  c.root_comment_external_id,c.parent_identity_source_field) AS parent_key
    FROM linggan_material_comment c
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.content_public_ref=$1 AND c.comment_external_id=$2
    ORDER BY linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
             c.created_at DESC,c.material_ref DESC LIMIT 1
), current_source AS (
    SELECT c.*, nullif(btrim(c.author_external_id),'') AS speaker,
        CASE
            WHEN EXISTS(SELECT FROM linggan_material_comment_restriction r
                WHERE r.content_public_ref=$1 AND r.comment_external_id=c.comment_external_id)
                THEN 'comment_restricted'
            WHEN nullif(btrim(author.author_external_id),'') IS NULL THEN 'work_author_unknown'
            WHEN btrim(author.author_external_id)=btrim(c.author_external_id) THEN 'creator_voice'
            WHEN EXISTS(SELECT FROM insights_first_party_author a
                WHERE a.platform=w.platform AND btrim(a.platform_user_id)=btrim(c.author_external_id))
                THEN 'own_comment'
            WHEN btrim(c.comment_external_id)='' THEN 'stable_comment_key_missing'
            WHEN c.body_state<>'KNOWN' OR c.body_text IS NULL THEN 'comment_body_unknown'
        END AS reason
    FROM selected c JOIN linggan_material_content w ON w.public_ref=c.content_public_ref
    LEFT JOIN LATERAL linggan_material_content_author_at(w.public_ref,scope_001_now()) author ON true
)
SELECT c.material_ref,c.root_comment_external_id,c.is_reply,c.parent_key,
       c.parent_comment_external_id AS reported_parent_key,c.parent_identity_source_field,
       to_char(c.accepted_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS received_at,
       to_char(coalesce(linggan_material_observed_at(c.observed_at),c.accepted_at) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at,
       to_char(to_timestamp(c.published_at_epoch_ms::numeric / 1000) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS occurred_at,
       c.reason, CASE WHEN c.reason IS NULL THEN c.speaker END AS speaker,
       CASE WHEN c.reason IS NULL THEN c.body_text END AS raw_text,
       parent.material_ref AS parent_source_ref, nullif(btrim(parent.author_external_id),'') AS parent_speaker,
       CASE WHEN parent.body_state='KNOWN' AND parent.root_comment_external_id=c.root_comment_external_id
             AND NOT EXISTS(SELECT FROM linggan_material_comment_restriction r
                WHERE r.content_public_ref=$1 AND r.comment_external_id=c.parent_key)
             AND NOT EXISTS(SELECT FROM insights_first_party_author a
                JOIN linggan_material_content work ON work.public_ref=$1 AND a.platform=work.platform
                WHERE btrim(a.platform_user_id)=btrim(parent.author_external_id))
            THEN parent.body_text END AS parent_text
FROM current_source c
LEFT JOIN LATERAL (
    SELECT p.* FROM linggan_material_comment p
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.reason IS NULL AND p.content_public_ref=$1 AND p.comment_external_id=c.parent_key
    ORDER BY linggan_material_observed_at(p.observed_at) DESC NULLS LAST,
          p.created_at DESC,p.material_ref DESC LIMIT 1
) parent ON true
