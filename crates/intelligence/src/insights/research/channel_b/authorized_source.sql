SELECT NOT EXISTS(
    SELECT FROM linggan_material_comment c
    JOIN linggan_material_comment_restriction r ON r.content_public_ref=c.content_public_ref
       AND r.comment_external_id IN(c.comment_external_id,c.root_comment_external_id,c.parent_comment_external_id)
    WHERE c.material_ref IN ($3,$4) AND c.content_public_ref=$2
) AND NOT EXISTS(
    SELECT FROM linggan_material_comment c
    JOIN linggan_material_content w ON w.public_ref=c.content_public_ref
    JOIN insights_first_party_author own ON own.platform=w.platform
      AND btrim(own.platform_user_id)=btrim(c.author_external_id)
    WHERE c.material_ref IN ($3,$4) AND c.content_public_ref=$2
) AND NOT EXISTS(
    SELECT FROM insights_research_source_version s
    JOIN linggan_material_comment candidate ON candidate.material_ref IN ($3,$4)
      AND candidate.comment_external_id=s.stable_key
    JOIN insights_research_event ev ON ev.target_ref=s.evidence_ref AND ev.event_kind='source_withdrawn'
    WHERE s.source_domain_ref=$1 AND s.content_public_ref=$2 AND s.kind='comment'
      AND insights_comment_b_same_source(s.source_ref,candidate.material_ref)
      AND NOT EXISTS(SELECT FROM insights_research_event restored
         WHERE restored.event_kind='source_restored' AND restored.before_ref=ev.event_ref)
)
