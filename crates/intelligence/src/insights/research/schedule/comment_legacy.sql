SELECT q.request_ref,q.source_ref,q.input_hash,q.input_fingerprint,q.command_ref,q.batch_ref,
       to_char(q.knowledge_cutoff AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS cutoff,
       u.unit_ref,u.item_ref,u.l1_request_ref,t.position,result.result,
       result.invocation_ref,result.failure_code AS result_failure,
       c.parent_comment_external_id AS legacy_parent,work_context.input_manifest AS core_manifest,
       coalesce(o.state,'unknown') AS item_state,o.failure_code AS item_failure,
       offline.provenance AS offline_provenance,
       (d.invocation_ref=o.invocation_ref AND d.invocation_ref=result.invocation_ref
         AND i.task_key='comment_understanding' AND i.batch_ref=q.batch_ref
         AND o.state='succeeded' AND result.failure_code IS NULL) IS TRUE AS proven_result,
       (o.failure_code='ai_dispatch_unknown' AND returned.reconciled_at IS NULL) IS TRUE AS dispatch_unknown
FROM linggan_material_comment c
JOIN linggan_comment_research_request q ON q.source_ref=c.material_ref
JOIN linggan_ai_batch batch ON batch.batch_ref=q.batch_ref AND batch.task_key IN ('comment_understanding','comment_study')
JOIN linggan_comment_research_unit_target t ON t.request_ref=q.request_ref
JOIN linggan_comment_research_unit u ON u.unit_ref=t.unit_ref AND u.domain_ref=q.domain_ref AND u.work_ref=q.work_ref
JOIN linggan_ai_batch_item item ON item.item_ref=u.item_ref AND item.batch_ref=q.batch_ref
JOIN linggan_content_understanding_request work_context ON work_context.request_ref=u.l1_request_ref
JOIN linggan_content_understanding_saved_core core ON core.request_ref=u.l1_request_ref
    AND core.result->'card'->>'analysisRef'=u.l1_request_ref::text
LEFT JOIN linggan_ai_research_item_outcome o ON o.item_ref=u.item_ref
LEFT JOIN linggan_comment_research_result result ON result.request_ref=q.request_ref
LEFT JOIN linggan_comment_research_unit_dispatch d ON d.unit_ref=u.unit_ref
LEFT JOIN linggan_model_invocation i ON i.invocation_ref=d.invocation_ref
LEFT JOIN linggan_ai_returned_response returned ON returned.invocation_ref=o.invocation_ref AND returned.item_ref=u.item_ref
LEFT JOIN LATERAL (
  SELECT provenance
  FROM verified_offline_comment_receipt proof
  WHERE batch.task_key='comment_study' AND proof.request_ref=q.request_ref
    AND proof.invocation_ref=result.invocation_ref
  LIMIT 1
) offline ON true
WHERE c.content_public_ref=$2 AND c.comment_external_id=$3
      AND q.domain_ref=$1 AND q.work_ref=$2 AND q.observation_role='primary'
      AND q.method_version='comment-understanding.v1'
      AND (batch.task_key='comment_understanding' OR offline.provenance IS NOT NULL)
      AND (q.source_ref=$4 OR ($5::boolean AND insights_comment_b_same_source(q.source_ref,$4)))
ORDER BY (batch.task_key='comment_understanding') DESC,q.created_at DESC,q.request_ref DESC LIMIT 40
