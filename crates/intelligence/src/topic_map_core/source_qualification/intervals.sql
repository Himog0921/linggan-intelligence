-- Same exported snapshot as the reader. A Core-only group may use an earlier
-- cutoff iff none of its <= cutoff predicates change. Never round a timestamp.
-- Current-only gates (restrictions, dispositions, usage, definitions) still run
-- in the original reader. Account projections use the other works in a scope,
-- so leave those domains on the unmerged path.
WITH requested AS MATERIALIZED (
 SELECT n, raw::timestamptz AS at_time, work
 FROM unnest($1::int[], $2::text[], $3::uuid[]) AS r(n, raw, work)
), work_edges(work, t) AS (
 SELECT public_ref,created_at FROM linggan_material_content
 UNION ALL SELECT content_public_ref,created_at FROM linggan_material_content_detail
 UNION ALL SELECT content_public_ref,created_at FROM linggan_material_engagement_observation
 UNION ALL SELECT content_public_ref,created_at FROM linggan_material_discovery_finding
 UNION ALL SELECT content_public_ref,created_at FROM linggan_material_lane_observation
 UNION ALL SELECT content_public_ref,created_at FROM linggan_material_media_origin
 UNION ALL SELECT content_public_ref,created_at FROM insights_research_usage
 UNION ALL SELECT d.content_public_ref,h.recorded_at FROM linggan_historical_image_inventory h
   JOIN linggan_material_content_detail d ON d.material_ref=h.detail_ref
 UNION ALL SELECT d.content_public_ref,p.created_at FROM linggan_material_hashtag_projection p
   JOIN linggan_material_content_detail d USING(material_ref)
 UNION ALL SELECT u.content_public_ref,s.created_at FROM linggan_material_reading_selection s JOIN linggan_material_unit u USING(unit_ref)
 UNION ALL SELECT u.content_public_ref,r.created_at FROM linggan_material_reading r JOIN linggan_material_unit u USING(unit_ref)
 UNION ALL SELECT work_public_ref,created_at FROM linggan_topic_map_breakout
 UNION ALL SELECT work_ref,created_at FROM linggan_creator_research_request
 UNION ALL SELECT r.work_ref,s.created_at FROM linggan_creator_research_result s JOIN linggan_creator_research_request r USING(request_ref)
 UNION ALL SELECT work_ref,created_at FROM linggan_content_understanding_saved_core
 UNION ALL SELECT work_ref,CASE WHEN pg_input_is_valid(input_manifest#>>'{snapshot,materialAsOf}','timestamptz')
   THEN (input_manifest#>>'{snapshot,materialAsOf}')::timestamptz END FROM linggan_content_understanding_request
), per_group AS (
 SELECT n,at_time,max(t) AS local_floor FROM requested LEFT JOIN work_edges ON requested.work=work_edges.work AND t<=at_time
 GROUP BY n,at_time
), shared_edges(t) AS (
 -- These events can span works. Over-splitting costs a read but keeps the same result.
 SELECT accepted_at FROM linggan_runtime_capture_package
 UNION ALL SELECT created_at FROM linggan_material_author_profile
 UNION ALL SELECT created_at FROM linggan_topic_map_own_creator
 UNION ALL SELECT started_at FROM linggan_media_download_attempt
 UNION ALL SELECT ended_at FROM linggan_media_download_attempt
 UNION ALL SELECT verified_at FROM linggan_media_materialization
 UNION ALL SELECT created_at FROM linggan_media_processing_job
 UNION ALL SELECT updated_at FROM linggan_media_processing_work
 UNION ALL SELECT occurred_at FROM linggan_media_processing_job_event
), boundaries AS (
 SELECT n,at_time,local_floor,max(edge) OVER (ORDER BY at_time) AS shared_floor
 FROM (
  SELECT *,NULL::timestamptz AS edge FROM per_group
  UNION ALL SELECT NULL,t,NULL,t FROM shared_edges WHERE t IS NOT NULL AND t<=(SELECT max(at_time) FROM per_group)
 ) events
)
SELECT n,to_char(at_time AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
 to_char(greatest(shared_floor,local_floor) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"')
FROM boundaries
WHERE n IS NOT NULL AND at_time<=scope_001_now()
 AND NOT EXISTS(SELECT FROM linggan_creator_account_research_request WHERE domain_ref=ANY($4))
 AND NOT EXISTS(SELECT FROM linggan_creator_author_override WHERE domain_ref=ANY($4))
ORDER BY n
