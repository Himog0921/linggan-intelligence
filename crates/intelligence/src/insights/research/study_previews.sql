-- Only direct, same-work evidence is promoted to search. Linked judgments
-- and reader experiences still pass through the detailed research graph.
, preview_policy AS MATERIALIZED (
 SELECT d.domain_ref,pol.purpose
 FROM observation_domain d
 JOIN linggan_ops_member m ON m.member_ref=$1 AND m.state='active'
 JOIN LATERAL (
    SELECT purpose,read_enabled FROM insights_research_policy_revision p
    WHERE p.domain_ref=d.domain_ref ORDER BY revision DESC LIMIT 1
 ) pol ON pol.read_enabled AND pol.purpose IN ('operating','expression')
 WHERE d.status='active' AND d.domain_ref=ANY($3) AND (m.role='admin' OR EXISTS(
    SELECT FROM linggan_cli_research g WHERE g.member_ref=m.member_ref
    AND g.domain_ref=d.domain_ref AND g.revoked_at IS NULL))
), preview_parts AS (
 SELECT s.profile_ref,s.q,i.slot,r.revision_ref,r.origin,f.part,
        proof.proof_count,
        f.part->'expression_asset' AS asset
 FROM scoped s
 JOIN insights_research_brief_item i ON i.profile_ref=s.profile_ref
 JOIN insights_research_revision r ON r.revision_ref=i.revision_ref
 JOIN insights_research_object o ON o.object_ref=r.object_ref AND o.domain_ref=s.domain_ref
 JOIN preview_policy pol ON pol.domain_ref=s.domain_ref
 CROSS JOIN LATERAL jsonb_array_elements(r.payload->'fragments') f(part)
 JOIN LATERAL (
    SELECT count(DISTINCT d.evidence_ref) AS proof_count
    FROM insights_research_dependency d
    LEFT JOIN insights_research_source_version src USING(evidence_ref)
    WHERE d.revision_ref=r.revision_ref AND d.fragment_key=f.part->>'fragment_key'
    GROUP BY d.group_key
    HAVING bool_and(coalesce(d.evidence_ref=ANY(s.verified_sources)
              AND src.source_domain_ref=s.domain_ref AND src.content_public_ref=s.subject_ref
              AND (i.slot='expression' OR (d.role<>'expression' AND d.use_kind<>'expression')),false))
       AND bool_or((d.role='support' AND d.use_kind IN ('quote','fact') AND pol.purpose='operating' AND s.role='primary')
                OR (i.slot='expression' AND d.role='expression' AND d.use_kind='expression'))
    ORDER BY count(*) DESC,d.group_key LIMIT 1
 ) proof ON true
 WHERE s.source_kind='external_material' AND o.kind='block' AND r.state IN ('ready','partial')
   AND (i.slot='expression' OR (i.slot='construction' AND s.allowed_use='content' AND s.role='primary' AND pol.purpose='operating'))
   AND nullif(btrim(f.part->>'text'),'') IS NOT NULL
), preview_choices AS (
 SELECT *, CASE WHEN part->>'claim_kind'='editorial_suggestion'
        THEN coalesce(nullif(btrim(asset->>'operation'),''),part->>'text') END AS action
 FROM preview_parts
), published_previews AS MATERIALIZED (
 SELECT profile_ref,
    (array_agg(jsonb_strip_nulls(jsonb_build_object(
        'state',CASE WHEN action IS NULL THEN 'observation_only' ELSE 'available' END,
        'short_action',action,'fragment_ref',part->>'fragment_key','revision_ref',revision_ref,
        'kind',coalesce(asset->>'asset_kind',slot),'origin_kind',coalesce(asset->>'origin_kind',origin),
        'method_ref',asset->>'method_ref','proof_count',proof_count))
        ORDER BY (asset->>'method_ref'=q->>'method_ref') DESC NULLS LAST,
                 (coalesce(asset->>'asset_kind',slot)=ANY(string_to_array(q->>'study_kind',','))) DESC NULLS LAST,
                 (strpos(lower(action),lower(nullif(q->>'q','')))>0) DESC NULLS LAST,
                 (action IS NOT NULL) DESC,(part->>'fragment_key'='transfer') DESC,
                 slot,part->>'fragment_key'))[1] AS study_preview,
    string_agg(DISTINCT action, E'\n') AS study_search,
    array_agg(DISTINCT asset->>'method_ref') FILTER (WHERE asset->>'method_ref' IS NOT NULL) AS method_refs
 FROM preview_choices GROUP BY profile_ref
), study_previews AS (
 SELECT s.*,
     coalesce(p.study_preview,jsonb_build_object('state',CASE
         WHEN s.source_kind='own_publication' OR policy.domain_ref IS NULL THEN 'restricted'
         WHEN EXISTS (SELECT FROM insights_research_brief_item i JOIN insights_research_revision r USING(revision_ref)
                      WHERE i.profile_ref=s.profile_ref AND r.state IN ('ready','partial','stale')
                        AND (i.slot='expression' OR (i.slot='construction' AND s.allowed_use='content'))) THEN 'stale'
         ELSE 'missing' END)) AS study_preview,
     p.study_search,p.method_refs
 FROM scoped s LEFT JOIN preview_policy policy USING(domain_ref)
 LEFT JOIN published_previews p USING(profile_ref)
)
