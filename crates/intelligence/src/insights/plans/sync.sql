-- One intent for every platform identity. Domain membership remains independently
-- revocable. Count only *independent* first admissions as signals: an automatic
-- result changes the sample, never asks for another automatic run by itself.
WITH profiles AS MATERIALIZED (
  SELECT p.domain_ref,p.first_seen_at,p.evaluation_ref,e.facts
  FROM insights_note_semantic_profile p
  JOIN insights_semantic_evaluation e USING(evaluation_ref)
  WHERE p.subject_ref=$1 AND p.source_kind='external_material' AND p.visible
), automated AS MATERIALIZED (
  SELECT k.package_ref FROM insights_comment_plan plan
  JOIN insights_comment_plan_attempt a USING(plan_ref)
  JOIN collection_run_order o ON o.run_ref=a.collection_run_ref
  JOIN collection_work_order_lease l USING(work_order_ref)
  JOIN collection_work_order_lease_task t USING(lease_ref)
  JOIN linggan_runtime_capture_package k ON k.task_id=t.task_id
  WHERE plan.content_public_ref=$1 AND o.content_public_ref=$1
    AND (NOT a.reused OR k.accepted_at>=a.started_at)
), current_input AS (
  SELECT ARRAY(SELECT domain_ref FROM profiles ORDER BY domain_ref) AS domains,
    (SELECT min(first_seen_at) FROM profiles) AS first_seen,
    p.evaluation_ref, (p.facts->>'comment_count')::bigint AS total,
    (p.facts->>'discovery_comment_count')::bigint AS discovery,
    (p.facts->>'detail_comment_count')::bigint AS detail,
    (p.facts->>'sampled_comment_count')::bigint AS n,
    (p.facts->>'hook_matched_count')::bigint AS h,
    (p.facts->>'latest_observed_at')::timestamptz AS observed,
    (SELECT count(*) FROM linggan_material_comment_first_admission f
     WHERE f.content_public_ref=$1 AND f.first_package_ref<>ALL(ARRAY(
       SELECT package_ref FROM automated))) AS independent,
    NOT EXISTS(SELECT FROM automated WHERE package_ref=
       (p.facts#>>'{metrics,comment_count,package_ref}')::uuid) AS independent_total
  FROM profiles p ORDER BY p.domain_ref LIMIT 1
)
SELECT c.*, old.plan_ref, old.status, old.last_checked_at IS NOT NULL AS visited,
       old.observed_total AS prior_total,
       old.independent_comments < independent AS new_comments,
       ((discovery>0 AND (coalesce(old.discovery_total,old.observed_total) IS NULL
                            OR discovery>coalesce(old.discovery_total,old.observed_total)))
        OR (independent_total AND total>0 AND (old.observed_total IS NULL OR total>old.observed_total))) AS growth,
       old.domain_refs IS DISTINCT FROM domains OR old.before_evaluation_ref<>c.evaluation_ref AS changed,
       first_seen<scope_001_now()-interval '7 days' AS historical
FROM current_input c LEFT JOIN insights_comment_plan old ON old.content_public_ref=$1
