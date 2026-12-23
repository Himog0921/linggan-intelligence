-- Shared evidence reads must survive the removal of weekly selections.
-- Keep the original parser available to pre-cutover readers until 0299.
-- Match the corpus connection's business timezone for legacy zone-less minutes.
CREATE FUNCTION linggan_material_observed_at(value text)
RETURNS timestamptz LANGUAGE plpgsql STABLE STRICT SET TimeZone='Asia/Shanghai' AS $$
BEGIN
 RETURN value::timestamptz;
EXCEPTION WHEN others THEN
 RETURN NULL;
END $$;

-- D-050: malformed observation times cannot select a work author. Preserve the existing
-- shared function, as-of bounds and source priority for all parseable observations.
CREATE OR REPLACE FUNCTION linggan_material_content_author_at(p_content_public_ref uuid, p_as_of timestamptz)
RETURNS TABLE(author_external_id text, attribution_source text, observed_at timestamptz)
LANGUAGE sql STABLE AS $$
 SELECT candidate.author_external_id,candidate.attribution_source,candidate.observed_at
 FROM (
   SELECT detail.author_external_id,'content_detail'::text AS attribution_source,
          linggan_material_observed_at(detail.observed_at) AS observed_at,detail.created_at AS recorded_at,
          detail.package_ref,detail.material_ref,2 AS source_priority
   FROM linggan_material_content_detail detail
   JOIN linggan_runtime_capture_package package USING(package_ref)
   WHERE detail.content_public_ref=p_content_public_ref
     AND package.accepted_at<=p_as_of
     AND detail.created_at<=p_as_of
     AND linggan_material_observed_at(detail.observed_at) IS NOT NULL
     AND NULLIF(btrim(detail.author_external_id),'') IS NOT NULL
   UNION ALL
   SELECT task.task_spec #>> '{target,authorExternalId}','profile_discovery'::text,
          linggan_material_observed_at(finding.observed_at),finding.created_at,
          finding.package_ref,finding.material_ref,1
   FROM linggan_material_discovery_finding finding
   JOIN linggan_runtime_capture_package package USING(package_ref)
   JOIN linggan_runtime_task task USING(task_id)
   WHERE finding.content_public_ref=p_content_public_ref
     AND package.package_kind='profile_discovery'
     AND package.accepted_at<=p_as_of
     AND finding.created_at<=p_as_of
     AND linggan_material_observed_at(finding.observed_at) IS NOT NULL
     AND NULLIF(btrim(task.task_spec #>> '{target,authorExternalId}'),'') IS NOT NULL
 ) candidate
 ORDER BY candidate.source_priority DESC,candidate.observed_at DESC,
          candidate.recorded_at DESC,candidate.package_ref DESC,candidate.material_ref DESC
 LIMIT 1
$$;
-- D-050: retain one shared current-comment projection. A malformed observation time
-- cannot select its body or displace a parseable observation of the same stable comment.
CREATE OR REPLACE VIEW linggan_material_comment_current AS
SELECT DISTINCT ON (content_public_ref, comment_external_id)
    material_ref,
    content_public_ref,
    package_ref,
    record_ordinal,
    comment_external_id,
    root_comment_external_id,
    parent_comment_external_id,
    parent_identity_source_field,
    is_reply,
    body_text,
    body_state,
    author_external_id,
    author_display_name,
    observed_at,
    created_at
FROM linggan_material_comment
WHERE linggan_material_observed_at(observed_at) IS NOT NULL
ORDER BY content_public_ref, comment_external_id,
         linggan_material_observed_at(observed_at) DESC, created_at DESC, material_ref DESC;

COMMENT ON VIEW linggan_material_comment_current IS
    'Latest parseable-time observation by stable (content_public_ref, comment_external_id); immutable observations remain in linggan_material_comment.';

-- Platform comment times belong to corpus. Preserve view dependencies (by OID)
-- and the original precision, admission and conflict rules.
ALTER TRIGGER linggan_opportunity_material_comment_platform_time_immutable
 ON linggan_material_comment_platform_time RENAME TO linggan_material_comment_platform_time_immutable;
ALTER VIEW linggan_opportunity_comment_epoch_observation RENAME TO linggan_material_comment_epoch_observation;
ALTER VIEW linggan_opportunity_comment_day_observation RENAME TO linggan_material_comment_day_observation;
ALTER FUNCTION linggan_opportunity_parse_comment_display_date(text,timestamptz)
 RENAME TO linggan_material_parse_comment_display_date;
ALTER FUNCTION linggan_opportunity_comment_display_source_kind(text)
 RENAME TO linggan_material_comment_display_source_kind;
ALTER FUNCTION linggan_opportunity_comment_collected_at(jsonb,timestamptz)
 RENAME TO linggan_material_comment_collected_at;
ALTER FUNCTION linggan_opportunity_project_comment_platform_times_for_package(uuid,text)
 RENAME TO linggan_material_project_comment_platform_times_for_package;
ALTER FUNCTION linggan_opportunity_project_comment_platform_times()
 RENAME TO linggan_material_project_comment_platform_times;

-- These two PL/pgSQL bodies bind by name rather than OID.
DO $$
BEGIN
 EXECUTE replace(pg_get_functiondef(
  'linggan_material_project_comment_platform_times_for_package(uuid,text)'::regprocedure),
  'linggan_opportunity_', 'linggan_material_');
 EXECUTE replace(pg_get_functiondef(
  'linggan_material_project_comment_platform_times()'::regprocedure),
  'linggan_opportunity_', 'linggan_material_');
END $$;

-- Withdrawal is a property of an existing idea, never a reason to create a draft.
-- Separate source restrictions remain enforced by workbench source_usage.
CREATE TABLE linggan_creation_source_withdrawal (
 idea_ref uuid PRIMARY KEY REFERENCES linggan_creation_idea_box(idea_ref),
 domain_ref uuid NOT NULL REFERENCES observation_domain(domain_ref)
);

INSERT INTO linggan_creation_source_withdrawal (idea_ref, domain_ref)
 SELECT DISTINCT i.idea_ref, i.domain_ref
 FROM linggan_creation_idea_box i
 JOIN linggan_opportunity_v2_pick_state p
  ON p.domain_ref=i.domain_ref AND p.creation_idea_ref=i.idea_ref
 WHERE p.status='withdrawn';
