-- V1 and matched answers retain exact dependencies. A v2 no-fit has compared the full catalog.
latest AS (
 SELECT DISTINCT ON(r.domain_ref,w.work_ref,w.input_hash)
  r.domain_ref,w.window_ref,w.work_ref,w.input_hash,w.input_refs,result.core_json,w.input_refs->>'methodVersion' AS method_version
 FROM linggan_topic_research_result result
 JOIN linggan_topic_research_window w USING(window_ref)
 JOIN linggan_topic_research_run r USING(run_ref)
 JOIN linggan_topic_research_automation a ON a.domain_ref=r.domain_ref AND a.enabled
 JOIN observation_domain d ON d.domain_ref=r.domain_ref AND d.status='active'
 WHERE w.input_refs->>'inputContract'='topic-map.core-source.v1'
 AND EXISTS(SELECT 1 FROM insights_research_usage allowed WHERE allowed.domain_ref=r.domain_ref AND allowed.content_public_ref=w.work_ref AND allowed.role='primary')
  AND w.input_refs->>'methodVersion'=ANY($1::text[])
  -- A v7 decision supersedes a legacy decision for the same base Core.
  -- Keep the v6 result available as a research-points fallback.
  AND NOT EXISTS (
    SELECT 1 FROM linggan_topic_research_window newer
    JOIN linggan_topic_research_run newer_run USING(run_ref)
    JOIN linggan_topic_research_result current USING(window_ref)
    WHERE newer_run.domain_ref=r.domain_ref AND newer.work_ref=w.work_ref
      AND newer.input_refs#>>'{coverage,coreRef}'=w.input_refs#>>'{coverage,coreRef}'
      AND newer.input_refs->>'methodVersion'=($1::text[])[2]
      AND w.input_refs->>'methodVersion'=($1::text[])[1]
  )
  -- A reviewed catalog replacement archives earlier research for this domain.
  -- A window may start before publication and accept its result under the new catalog.
  AND NOT EXISTS (
   SELECT FROM linggan_topic_map_structure_receipt publication
   WHERE publication.domain_ref=r.domain_ref AND publication.kind='catalog_publish'
    AND publication.created_at>result.created_at
    AND EXISTS(SELECT FROM linggan_topic_map_structure_source retired
               WHERE retired.request_ref=publication.request_ref)
  )
  AND NOT EXISTS(SELECT 1 FROM linggan_ai_control c WHERE c.scope_key IN('global','executor','task:topic_research') AND NOT c.enabled)
  AND w.input_refs#>>'{coverage,coreRef}'=(SELECT request_ref::text FROM linggan_content_understanding_saved_core WHERE work_ref=w.work_ref AND result IS NOT NULL ORDER BY created_at DESC,request_ref DESC LIMIT 1)
 ORDER BY r.domain_ref,w.work_ref,w.input_hash,result.created_at DESC,result.result_ref DESC
), changed AS (
 SELECT l.*,changes.versions,
  md5('topic-definition-repair:'||l.window_ref::text||':'||changes.versions::text)::uuid AS command_ref
 FROM latest l
 CROSS JOIN LATERAL (
  SELECT jsonb_agg(jsonb_build_object('previous',previous,'current',current_ref,'structure',structure)
    ORDER BY previous,current_ref) AS versions
  FROM (
   SELECT dep.ref AS previous,cur.definition_ref AS current_ref,ss.request_ref AS structure
  FROM (
   SELECT DISTINCT ref FROM jsonb_array_elements(l.core_json->'units') unit
   CROSS JOIN LATERAL (
    SELECT value::uuid AS ref FROM jsonb_array_elements_text(COALESCE(unit->'comparedDefinitionRefs','[]'))
    UNION SELECT (value->>'definitionRef')::uuid FROM jsonb_array_elements(COALESCE(unit->'assignments','[]'))
    UNION SELECT (value->>'definitionRef')::uuid FROM jsonb_array_elements(COALESCE(unit->'relations','[]'))
    UNION SELECT (unit#>>'{hierarchy,parentDefinitionRef}')::uuid
   ) refs WHERE ref IS NOT NULL
  ) dep
  JOIN linggan_topic_definition old ON old.definition_ref=dep.ref
  JOIN LATERAL(SELECT definition_ref FROM linggan_topic_definition WHERE topic_ref=old.topic_ref ORDER BY version DESC LIMIT 1)cur ON true
  LEFT JOIN linggan_topic_map_structure_source ss ON ss.topic_ref=old.topic_ref
  WHERE cur.definition_ref<>dep.ref OR ss.topic_ref IS NOT NULL

   UNION ALL
   SELECT NULL, new_def.definition_ref, NULL
   FROM (SELECT DISTINCT ON(topic_ref) topic_ref,domain_ref FROM linggan_topic_map_binding
         ORDER BY topic_ref,version DESC) binding
   JOIN LATERAL (SELECT definition_ref FROM linggan_topic_definition
                 WHERE topic_ref=binding.topic_ref ORDER BY version DESC LIMIT 1) new_def ON true
   WHERE binding.domain_ref=l.domain_ref
    AND NOT EXISTS(SELECT FROM linggan_topic_map_structure_source s WHERE s.topic_ref=binding.topic_ref)
    AND l.core_json->>'assignmentContract'='topic-map.assignment.v2'
    AND EXISTS(SELECT FROM jsonb_array_elements(l.core_json->'units') unit
               WHERE unit->>'status' IN ('unmatched','uncertain') AND NOT
                (COALESCE(unit->'comparedDefinitionRefs','[]') ? new_def.definition_ref::text))
  ) delta
 ) changes
 WHERE changes.versions IS NOT NULL
)
SELECT * FROM changed c
WHERE ($2::uuid IS NULL OR (c.domain_ref,c.window_ref)>($2::uuid,$3::uuid))
 AND NOT EXISTS(
  SELECT FROM linggan_ai_command cmd WHERE cmd.command_ref=c.command_ref
   AND NOT EXISTS (
    SELECT FROM linggan_topic_research_run attempt
    JOIN linggan_topic_research_window prior USING(run_ref)
    JOIN linggan_topic_research_stage stage ON stage.window_ref=prior.window_ref AND stage.stage_number=0
    JOIN reentry ON reentry.item_ref=stage.item_ref
    WHERE attempt.command_ref=cmd.command_ref AND reentry.reason='topic_catalog_changed'
   )
 )
 AND NOT EXISTS(SELECT 1 FROM linggan_topic_research_window w JOIN linggan_topic_research_run r USING(run_ref)
  JOIN linggan_topic_research_window_outcome ctl USING(window_ref)
  WHERE r.domain_ref=c.domain_ref AND w.input_hash=c.input_hash AND (ctl.state IN('pending','running') OR ctl.failure_code='ai_dispatch_unknown'))
ORDER BY c.domain_ref,c.window_ref LIMIT 48
