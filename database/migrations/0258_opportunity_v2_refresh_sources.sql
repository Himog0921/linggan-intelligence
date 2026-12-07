-- D2 replaces only this bridge when the mention projection uses comment research IDs directly.
CREATE VIEW linggan_opportunity_v2_mention_source AS
SELECT problem.domain_ref, resolved.current_ref AS problem_ref, mention.content_ref,
       mention.comment_external_id, mention.source_material_ref, mention.commenter_hash,
       mention.excluded_reason, active.problem_ref IS NOT NULL AS is_current
FROM linggan_opportunity_comment_mention mention
LEFT JOIN linggan_opportunity_current_comment_mention active
  USING (content_ref, comment_external_id, problem_ref, taxonomy_version)
JOIN linggan_opportunity_problem problem USING (problem_ref)
JOIN linggan_comment_problem_resolution resolved ON resolved.problem_ref = problem.source_ref
JOIN linggan_opportunity_taxonomy_version taxonomy
  ON taxonomy.domain_ref = problem.domain_ref AND taxonomy.version = mention.taxonomy_version;

-- Resolve voice references against current eligibility even between refreshes. A tombstone
-- exposes the stable comment key. Consumers use only readable_ref when resolving content.
CREATE VIEW linggan_opportunity_v2_snapshot_voice AS
SELECT snapshot.problem_ref, snapshot.domain_ref, voice.ordinal,
       voice.material_ref AS stored_ref, original.content_public_ref AS content_ref,
       original.comment_external_id,
       CASE WHEN state.tombstone THEN NULL ELSE voice.material_ref END AS readable_ref,
       coalesce(platform.published_at, fact.first_observed_at) AS commented_at,
       CASE WHEN platform.published_at IS NOT NULL THEN 'platform'
            WHEN fact.first_observed_at IS NOT NULL THEN 'first_observed' END AS time_basis,
       state.tombstone
FROM linggan_opportunity_v2_snapshot snapshot
CROSS JOIN LATERAL unnest(snapshot.voice_material_refs) WITH ORDINALITY AS voice(material_ref, ordinal)
JOIN linggan_material_comment original ON original.material_ref = voice.material_ref
LEFT JOIN linggan_material_comment_current current
  ON (current.content_public_ref, current.comment_external_id)
   = (original.content_public_ref, original.comment_external_id)
LEFT JOIN linggan_opportunity_comment_fact fact
  ON (fact.content_ref, fact.comment_external_id)
   = (original.content_public_ref, original.comment_external_id)
LEFT JOIN linggan_material_comment_platform_time_current platform
  ON (platform.content_public_ref, platform.comment_external_id)
   = (original.content_public_ref, original.comment_external_id)
CROSS JOIN LATERAL (
    SELECT current.body_state IS DISTINCT FROM 'KNOWN'
        OR current.body_text IS DISTINCT FROM original.body_text
        OR EXISTS (
            SELECT 1 FROM linggan_material_comment_restriction restriction
            WHERE (restriction.content_public_ref, restriction.comment_external_id)
                = (original.content_public_ref, original.comment_external_id)
        ) AS tombstone
) state;
