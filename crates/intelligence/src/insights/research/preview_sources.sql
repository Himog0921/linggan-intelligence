-- A single batch for direct work evidence only. Source visibility is checked
-- before resolving any text or image. No reader experience becomes author copy.
WITH active AS MATERIALIZED (
 SELECT DISTINCT d.evidence_ref
 FROM insights_research_brief_item b
 JOIN insights_note_semantic_profile p USING(profile_ref)
 JOIN observation_domain dom ON dom.domain_ref=p.domain_ref AND dom.status='active'
 JOIN linggan_ops_member viewer ON viewer.member_ref=$3 AND viewer.state='active'
    AND (viewer.role='admin' OR EXISTS (
       SELECT FROM linggan_cli_research g WHERE g.member_ref=viewer.member_ref
       AND g.domain_ref=p.domain_ref AND g.revoked_at IS NULL))
 JOIN insights_research_revision r ON r.revision_ref=b.revision_ref
 JOIN insights_research_dependency d ON d.revision_ref=b.revision_ref
 JOIN insights_research_source_version src ON src.evidence_ref=d.evidence_ref
     AND src.source_domain_ref=p.domain_ref AND src.content_public_ref=p.subject_ref
 JOIN LATERAL (
   SELECT purpose, read_enabled FROM insights_research_policy_revision pol
   WHERE pol.domain_ref=p.domain_ref ORDER BY revision DESC LIMIT 1
 ) pol ON pol.read_enabled AND pol.purpose IN ('operating','expression')
 WHERE b.slot IN ('construction','expression') AND p.visible
   AND p.source_kind='external_material' AND p.domain_ref=ANY($1)
   AND ($2::uuid IS NULL OR b.profile_ref=$2)
   AND r.state IN ('ready','partial')
   AND NOT EXISTS (SELECT FROM insights_research_event e
       WHERE e.target_ref=d.evidence_ref AND e.event_kind='source_withdrawn'
       AND NOT EXISTS (SELECT FROM insights_research_event u
                       WHERE u.before_ref=e.event_ref AND u.event_kind='source_restored'))
), candidates AS MATERIALIZED (
 SELECT src.* FROM active JOIN insights_research_source_version src USING(evidence_ref)
)
SELECT src.evidence_ref,src.kind,src.source_ref,src.raw_digest,src.source_version,
       src.locator,live.raw_text,live.storage_key,live.byte_size
FROM candidates src
CROSS JOIN LATERAL (
 SELECT verified.raw_text,NULL::text AS storage_key,NULL::bigint AS byte_size
 FROM LATERAL ( /* approved-text */ ) verified
 WHERE src.kind IN ('title','body') AND src.stable_key=src.kind
 UNION ALL
 SELECT verified.raw_text,NULL,NULL
 FROM LATERAL ( /* approved-transcript */ ) verified
 WHERE src.kind='transcript' AND verified.slot_key=src.stable_key
 UNION ALL
 SELECT NULL,verified.storage_key,verified.byte_size
 FROM LATERAL ( /* approved-image */ ) verified
 WHERE src.kind='image'
) live
