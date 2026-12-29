SELECT n.domain_ref,n.profile_ref,n.work_ref,n.target_key,n.context_basis,n.detail,n.last_change,
       u.unit_ref,u.origin,u.method,t.result,t.source_ref,t.binding_ref,t.result_ref,t.invocation_ref,
       discovery.unit_ref AS discovery_unit,discovery.origin AS discovery_origin,discovery.result AS discovery_result,
       (n.detail->>'source_ref')::uuid AS current_source_ref,
       c.body_text AS raw_text
FROM insights_research_need n
JOIN insights_research_active_scope s ON s.domain_ref=n.domain_ref AND s.policy_revision=n.policy_revision
JOIN insights_note_semantic_profile p ON p.profile_ref=n.profile_ref AND p.subject_ref=n.work_ref
 AND p.domain_ref=n.domain_ref AND p.source_kind='external_material' AND p.visible
JOIN insights_external_scope e ON e.domain_ref=n.domain_ref AND e.content_public_ref=n.work_ref AND e.role='primary'
JOIN insights_comment_b_unit_target t ON t.need_ref=n.need_ref AND t.state IN ('accepted','needs_context')
JOIN insights_comment_b_unit u USING(unit_ref)
JOIN linggan_material_comment c ON c.material_ref=t.source_ref AND c.content_public_ref=n.work_ref
 AND c.comment_external_id=n.target_key AND c.body_state='KNOWN' AND c.body_text IS NOT NULL
LEFT JOIN LATERAL (
 SELECT target.unit_ref,unit.origin,target.result
 FROM insights_comment_b_unit_target target JOIN insights_comment_b_unit unit USING(unit_ref)
 WHERE target.need_ref=n.need_ref AND target.state='accepted'
   AND ($5::uuid IS NULL OR unit.unit_ref=$5)
   AND unit.stage='discovery' AND unit.method=$2
   AND unit.state IN ('succeeded','partial') AND unit.domain_ref=n.domain_ref AND unit.work_ref=n.work_ref
   AND ((unit.origin='synthetic' AND target.source_ref=t.source_ref
        AND current_database() ~ '^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$')
     OR (unit.origin='production' AND (u.origin IN ('legacy','production') OR u.unit_ref=$4)
        AND insights_comment_b_same_source(target.source_ref,t.source_ref)
        AND EXISTS(SELECT FROM insights_research_dispatch_receipt receipt
                   JOIN insights_research_dispatch_job job USING(job_ref)
                   WHERE receipt.job_ref=unit.unit_ref AND receipt.state='returned'
                     AND job.lane='comment_discovery' AND job.method=unit.method
                     AND job.domain_ref=unit.domain_ref AND job.work_ref=unit.work_ref)))
 ORDER BY unit.created_at DESC,unit.unit_ref DESC LIMIT 1
) discovery ON true
WHERE n.need_ref=$1 AND n.lane='B' AND n.question_key='comment_understanding'
 AND n.state NOT IN ('blocked','superseded','cancelled')
 AND n.detail->>'work_author_known'='true' AND n.detail->>'cleaner_version'=$3
 AND s.purpose='operating'
 AND ($4::uuid IS NULL OR u.unit_ref=$4)
 AND (t.source_ref::text=n.detail->>'source_ref' OR ((u.origin IN ('legacy','production') OR u.unit_ref=$4)
      AND insights_comment_b_same_source(t.source_ref,(n.detail->>'source_ref')::uuid)))
 AND u.stage='comment' AND u.method='comment-understanding.v1'
 AND u.domain_ref=n.domain_ref AND u.work_ref=n.work_ref AND u.state IN ('succeeded','partial')
 AND ((
  u.origin='legacy' AND EXISTS(
   SELECT FROM insights_research_binding b JOIN linggan_comment_research_result r ON r.request_ref=t.result_ref
   JOIN linggan_model_invocation i ON i.invocation_ref=t.invocation_ref
   JOIN linggan_comment_research_unit_target old_target ON old_target.request_ref=r.request_ref
   LEFT JOIN linggan_comment_research_unit_dispatch d ON d.unit_ref=old_target.unit_ref
   WHERE t.binding_ref=b.binding_ref AND b.need_ref=n.need_ref AND b.accepted_result_ref=r.request_ref
     AND b.disposition='existing' AND b.method='comment-understanding.v1'
     AND r.invocation_ref=i.invocation_ref
     AND r.result->>'contract'='comment-study.semantic.v2'
     AND ((n.detail#>'{legacy,offline_provenance}' IS NULL AND d.invocation_ref=i.invocation_ref)
       OR EXISTS(SELECT FROM verified_offline_comment_receipt proof
         WHERE proof.request_ref=r.request_ref AND proof.invocation_ref=i.invocation_ref
           AND proof.domain_ref=n.domain_ref AND proof.work_ref=n.work_ref
           AND proof.item_ref=b.item_ref AND proof.batch_ref=b.batch_ref
           AND proof.command_ref=b.command_ref AND proof.input_fingerprint=b.input_fingerprint
           AND insights_comment_b_same_source(proof.source_ref,t.source_ref)
           AND proof.provenance=n.detail#>'{legacy,offline_provenance}'))
  )
 ) OR (
  u.origin='production' AND EXISTS(
   SELECT FROM insights_research_dispatch_receipt receipt
   WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned'
  )
 ) OR (
  u.origin='codex_session' AND t.binding_ref IS NULL AND t.result_ref IS NULL AND t.invocation_ref IS NULL
 ) OR (
  u.origin='synthetic' AND t.binding_ref IS NULL
  AND current_database() ~ '^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$'
 ))
ORDER BY (u.origin='legacy') DESC,u.created_at DESC,u.unit_ref DESC LIMIT 1
