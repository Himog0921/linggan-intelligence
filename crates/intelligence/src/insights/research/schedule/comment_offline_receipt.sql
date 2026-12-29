-- Source references for historical Codex imports. These invocation rows are
-- lineage receipts for a local import and never attest to a provider call.
SELECT q.request_ref,q.domain_ref,q.work_ref,q.source_ref,r.invocation_ref,
       q.command_ref,q.batch_ref,u.item_ref,q.input_fingerprint,
       jsonb_build_object('origin','codex_offline_research.v1',
          'command_ref',q.command_ref,'batch_ref',q.batch_ref,
          'operation',cmd.operation,'input_hash',q.input_hash,
          'batch_input_hash',b.inputs_sha256) AS provenance
FROM linggan_comment_research_request q
JOIN linggan_comment_research_result r USING(request_ref)
JOIN linggan_ai_batch b ON b.batch_ref=q.batch_ref AND b.command_ref=q.command_ref
  AND b.task_key='comment_study' AND b.kind='interactive'
JOIN linggan_ai_command cmd ON cmd.command_ref=q.command_ref
JOIN linggan_comment_research_unit_target t ON t.request_ref=q.request_ref AND t.position=1
JOIN linggan_comment_research_unit u ON u.unit_ref=t.unit_ref
  AND u.domain_ref=q.domain_ref AND u.work_ref=q.work_ref
JOIN linggan_ai_batch_item item ON item.item_ref=u.item_ref AND item.batch_ref=q.batch_ref
JOIN linggan_ai_batch_item_control ctl ON ctl.item_ref=item.item_ref AND ctl.state='skipped'
  AND ctl.invocation_ref IS NULL AND ctl.attempt_count=0
JOIN linggan_model_invocation i ON i.invocation_ref=r.invocation_ref
WHERE q.observation_role='primary' AND q.method_version='comment-understanding.v1'
  AND r.failure_code IS NULL AND r.result->>'contract'='comment-study.semantic.v2'
  AND r.result->>'outcome' IN ('signals','no_signal')
  AND i.state='succeeded' AND i.dispatch_state='not_dispatched'
  AND i.task_key='legacy_unclassified' AND i.usage_state='not_dispatched'
  AND i.connection_version_ref IS NULL AND i.egress_event_ref IS NULL
  AND i.operation='analyze' AND i.model_ref IS NULL AND i.config_ref IS NULL
  AND i.task_config_ref IS NULL AND i.batch_ref IS NULL
  AND i.input_tokens IS NULL AND i.output_tokens IS NULL
  AND i.reserved_tokens=0 AND i.charged_tokens=0
  AND i.request_hash=q.input_hash
  AND i.result->>'origin'='codex_offline_research.v1'
  AND i.result->>'resultRef'=q.request_ref::text AND i.result->'callStarted'='false'::jsonb
  AND item.input_ref->>'kind'='codex_offline_result'
  AND item.input_ref->>'sourceResultRef'=q.request_ref::text
  AND cmd.payload->>'origin'='codex_offline_research.v1'
  AND cmd.receipt->>'batchRef'=q.batch_ref::text
  AND cmd.receipt->'usedProvider'='false'::jsonb
  AND NOT EXISTS (SELECT FROM linggan_comment_research_unit_dispatch d WHERE d.unit_ref=u.unit_ref)
  AND (
    (cmd.operation='codex_offline_comment_import'
     AND i.result->>'phase'='codex_offline_comment_import'
     AND b.item_count=1 AND b.inputs_sha256=q.input_hash
     AND cmd.payload->>'domainRef'=q.domain_ref::text
     AND cmd.payload->>'workRef'=q.work_ref::text
     AND cmd.payload->>'sourceRef'=q.source_ref::text
     AND cmd.receipt->>'resultRef'=q.request_ref::text)
    OR
    (cmd.operation='codex_offline_research_import'
     AND i.result->>'phase'='comment'
     AND length(b.inputs_sha256)=64 AND cmd.payload->>'payloadSha256'=b.inputs_sha256)
  )
