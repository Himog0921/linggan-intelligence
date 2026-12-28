-- Resolve the newest accepted utterance and its proven direct target.
WITH selected AS (
    SELECT c.*, a.accepted_at,
           linggan_material_confirmed_reply_target(c.parent_comment_external_id,
                  c.root_comment_external_id,c.parent_identity_source_field) AS parent_key
    FROM linggan_material_comment c
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.content_public_ref=$1 AND c.comment_external_id=$2
    ORDER BY linggan_material_observed_at(c.observed_at) DESC NULLS LAST,
             c.created_at DESC,c.material_ref DESC LIMIT 1
), withdrawn AS (
    SELECT e.source_ref,e.stable_key
    FROM insights_research_source_version e
    JOIN insights_research_event ev ON ev.target_ref=e.evidence_ref AND ev.event_kind='source_withdrawn'
    WHERE e.source_domain_ref=$3 AND e.content_public_ref=$1 AND e.kind='comment'
      AND NOT EXISTS(SELECT FROM insights_research_event restored
          WHERE restored.event_kind='source_restored' AND restored.before_ref=ev.event_ref)
), current_source AS (
    SELECT c.*, w.platform, nullif(btrim(c.author_external_id),'') AS speaker,
        CASE
            WHEN EXISTS(SELECT FROM linggan_material_comment_restriction r
                WHERE r.content_public_ref=$1 AND r.comment_external_id IN(c.comment_external_id,c.root_comment_external_id))
                THEN 'comment_restricted'
            WHEN EXISTS(SELECT FROM withdrawn v WHERE v.stable_key=c.comment_external_id
                AND insights_comment_b_same_source(v.source_ref,c.material_ref)) THEN 'comment_withdrawn'
            WHEN nullif(btrim(author.author_external_id),'') IS NULL THEN 'work_author_unknown'
            WHEN btrim(author.author_external_id)=btrim(c.author_external_id) THEN 'creator_voice'
            WHEN EXISTS(SELECT FROM insights_first_party_author a
                WHERE a.platform=w.platform AND btrim(a.platform_user_id)=btrim(c.author_external_id))
                THEN 'own_comment'
            WHEN btrim(c.comment_external_id)='' THEN 'stable_comment_key_missing'
            WHEN linggan_material_observed_at(c.observed_at) IS NULL THEN 'comment_observed_at_unknown'
            WHEN c.body_state<>'KNOWN' OR c.body_text IS NULL THEN 'comment_body_unknown'
            WHEN nullif(btrim(c.author_external_id),'') IS NULL THEN 'comment_speaker_unknown'
        END AS reason
    FROM selected c JOIN linggan_material_content w ON w.public_ref=c.content_public_ref
    LEFT JOIN LATERAL linggan_material_content_author_at(w.public_ref,scope_001_now()) author ON true
)
SELECT c.material_ref,c.root_comment_external_id,c.is_reply,c.parent_key,
       c.parent_comment_external_id AS reported_parent_key,c.parent_identity_source_field,
       to_char(c.accepted_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS received_at,
       to_char(linggan_material_observed_at(c.observed_at) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS observed_at,
       to_char(to_timestamp(c.published_at_epoch_ms::numeric / 1000) AT TIME ZONE 'UTC',
               'YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS occurred_at,
       c.reason, CASE WHEN c.reason IS NULL THEN c.speaker END AS speaker,
       CASE WHEN c.reason IS NULL THEN c.body_text END AS raw_text,
       CASE WHEN gate.reason IS NULL THEN parent.material_ref END AS parent_source_ref,
       CASE WHEN gate.reason IS NULL THEN nullif(btrim(parent.author_external_id),'') END AS parent_speaker,
       CASE WHEN gate.reason IS NULL THEN parent.body_text END AS parent_text,
       CASE WHEN gate.reason IS NULL AND parent.material_ref IS NOT NULL THEN
         jsonb_build_array(parent.root_comment_external_id,parent.is_reply,parent.parent_comment_external_id,
                           parent.parent_identity_source_field) ELSE 'null'::jsonb END AS parent_relation,
       gate.reason AS parent_reason
FROM current_source c
LEFT JOIN LATERAL (
    SELECT p.* FROM linggan_material_comment p
    JOIN insights_accepted_record a USING(package_ref,record_ordinal)
    WHERE c.reason IS NULL AND p.content_public_ref=$1 AND p.comment_external_id=c.parent_key
    ORDER BY linggan_material_observed_at(p.observed_at) DESC NULLS LAST,
          p.created_at DESC,p.material_ref DESC LIMIT 1
) parent ON true
CROSS JOIN LATERAL (
    SELECT CASE
        WHEN c.reason IS NOT NULL OR NOT c.is_reply THEN NULL
        WHEN c.parent_key IS NULL THEN 'direct_parent_unconfirmed'
        WHEN parent.material_ref IS NULL THEN 'direct_parent_missing'
        WHEN parent.root_comment_external_id<>c.root_comment_external_id THEN 'direct_parent_root_conflict'
        WHEN parent.body_state<>'KNOWN' OR parent.body_text IS NULL OR parent.body_text ~ '[█�]'
            THEN 'direct_parent_body_unknown'
        WHEN nullif(btrim(parent.author_external_id),'') IS NULL THEN 'direct_parent_speaker_unknown'
        WHEN linggan_material_observed_at(parent.observed_at) IS NULL THEN 'direct_parent_observed_at_unknown'
        WHEN EXISTS(SELECT FROM linggan_material_comment_restriction r
                WHERE r.content_public_ref=$1 AND r.comment_external_id IN(parent.comment_external_id,parent.root_comment_external_id))
             OR EXISTS(SELECT FROM insights_first_party_author own
                WHERE own.platform=c.platform AND btrim(own.platform_user_id)=btrim(parent.author_external_id))
             OR EXISTS(SELECT FROM withdrawn v WHERE v.stable_key=parent.comment_external_id
                AND insights_comment_b_same_source(v.source_ref,parent.material_ref))
            THEN 'direct_parent_restricted'
    END AS reason
) gate
