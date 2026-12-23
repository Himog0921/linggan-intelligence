-- Recompute from the run/work lineage, never increment a counter per delivery.
-- A repeated receipt, repaired body or another run's admission cannot be "new".
WITH attempt AS MATERIALIZED (
 SELECT a.*,p.content_public_ref,p.before_evaluation_ref AS current_eval,
        p.sample_before AS n,p.hook_before AS h
 FROM insights_comment_plan_attempt a JOIN insights_comment_plan p USING(plan_ref)
 WHERE a.plan_ref=$1 AND a.ended_at IS NULL
), packets AS MATERIALIZED (
 SELECT DISTINCT k.package_ref,k.package_kind,r.receipt_ref,k.accepted_at,r.material_admission,
        jsonb_array_length(k.payload->'records') AS submitted
 FROM attempt a
 JOIN collection_run_order o ON o.run_ref=a.collection_run_ref AND o.content_public_ref=a.content_public_ref
 JOIN collection_work_order_lease l USING(work_order_ref)
 JOIN collection_work_order_lease_task t USING(lease_ref)
 JOIN linggan_runtime_capture_package k ON k.task_id=t.task_id
 JOIN linggan_runtime_submission_receipt r USING(package_ref)
 WHERE NOT a.reused OR k.accepted_at>=a.started_at
), ids AS MATERIALIZED (
 SELECT c.comment_external_id,c.content_public_ref,k.accepted_at,
        c.package_ref=f.first_package_ref AND NOT c.comment_external_id=ANY(a.baseline_ids) AS fresh,
        c.package_ref<>f.first_package_ref AND c.body_text IS DISTINCT FROM previous.body_text AS revised
 FROM attempt a CROSS JOIN packets k
 JOIN linggan_material_comment c ON c.package_ref=k.package_ref
 JOIN linggan_material_comment_first_admission f ON f.content_public_ref=c.content_public_ref AND f.comment_external_id=c.comment_external_id
 LEFT JOIN LATERAL (
  SELECT prior.body_text FROM linggan_material_comment prior
  WHERE prior.content_public_ref=c.content_public_ref AND prior.comment_external_id=c.comment_external_id
    AND (prior.created_at,prior.material_ref)<(c.created_at,c.material_ref)
  ORDER BY prior.created_at DESC,prior.material_ref DESC LIMIT 1
 ) previous ON c.package_ref<>f.first_package_ref
 WHERE c.content_public_ref=a.content_public_ref AND k.material_admission='ACCEPTED'
), totals AS (
 SELECT count(*) AS accepted,count(*) FILTER (WHERE fresh) AS net,
        count(*) FILTER (WHERE NOT fresh AND NOT revised) AS duplicates,
        count(*) FILTER (WHERE revised) AS revisions,
        count(*) FILTER (WHERE fresh AND t.published_at>a.last_checked_at) AS published,
        count(*) FILTER (WHERE fresh AND (t.published_at IS NULL OR a.last_checked_at IS NULL OR
          (t.precision='day' AND t.published_at<=a.last_checked_at AND t.published_at+interval '1 day'>a.last_checked_at))) AS unknown_time
 FROM ids i CROSS JOIN attempt a
 JOIN insights_semantic_evaluation e ON e.evaluation_ref=a.current_eval
 LEFT JOIN LATERAL (
  -- Keep the source intact. A display date can only contradict the post if
  -- its entire Shanghai day predates it. Never infer a corrected month/year.
  SELECT CASE
    WHEN published_at>i.accepted_at THEN NULL
    WHEN precision='day' AND published_at+interval '24 hours'<=(e.facts->>'published_at')::timestamptz THEN NULL
    WHEN precision='millisecond' AND published_at<(e.facts->>'published_at')::timestamptz THEN NULL
    ELSE published_at END AS published_at,precision
  FROM linggan_material_comment_platform_time t
  WHERE t.content_public_ref=i.content_public_ref AND t.comment_external_id=i.comment_external_id
  ORDER BY precision='millisecond' DESC LIMIT 1
 ) t ON i.fresh
), raw AS (
 SELECT array_agg(receipt_ref ORDER BY accepted_at,package_ref) AS refs,sum(submitted) FILTER (WHERE package_kind IN ('comments','replies')) AS submitted
 FROM packets
)
UPDATE insights_comment_plan_attempt a SET
 receipt_refs=r.refs, submitted_count=r.submitted,
 accepted_count=CASE WHEN r.submitted IS NOT NULL THEN t.accepted END,
 first_collected_count=CASE WHEN r.submitted IS NOT NULL THEN t.net END,
 duplicate_count=CASE WHEN r.submitted IS NOT NULL THEN t.duplicates END,
 revised_count=CASE WHEN r.submitted IS NOT NULL THEN t.revisions END,
 newly_published_count=CASE WHEN r.submitted IS NOT NULL AND a.last_checked_at IS NOT NULL THEN t.published END,
 unknown_time_count=CASE WHEN r.submitted IS NOT NULL THEN t.unknown_time END,
 sample_after=p.n,hook_after=p.h,after_evaluation_ref=p.current_eval,
 changed_fields=ARRAY(SELECT key FROM jsonb_object_keys(old.facts || next.facts) AS key
                      WHERE old.facts->key IS DISTINCT FROM next.facts->key ORDER BY key)
FROM raw r,totals t,attempt p
JOIN insights_semantic_evaluation old ON old.evaluation_ref=p.before_evaluation_ref
JOIN insights_semantic_evaluation next ON next.evaluation_ref=p.current_eval
WHERE a.attempt_ref=p.attempt_ref
RETURNING a.first_collected_count,a.submitted_count
