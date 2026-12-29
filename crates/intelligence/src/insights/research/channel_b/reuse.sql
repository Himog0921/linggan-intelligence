SELECT u.unit_ref,u.origin,u.input_fingerprint,t.source_ref,t.parent_source_ref,t.result->>'outcome' AS outcome
FROM insights_comment_b_unit_target t
JOIN insights_comment_b_unit u USING(unit_ref)
WHERE t.need_ref=$1 AND u.domain_ref=$2 AND u.work_ref=$3
  AND u.stage='comment' AND u.method=$4 AND u.state IN ('succeeded','partial')
  AND insights_comment_b_same_source(t.source_ref,$5)
  AND t.result->>'contract'=$6
  AND ((t.state='accepted' AND t.result->>'outcome' IN ('signals','no_signal'))
    OR (t.state='needs_context' AND t.result->>'outcome'='needs_context'))
  AND (
    (u.origin='codex_session' AND t.binding_ref IS NULL AND t.result_ref IS NULL AND t.invocation_ref IS NULL)
    OR (u.origin='production' AND EXISTS(
      SELECT FROM insights_research_dispatch_receipt r
      JOIN insights_research_dispatch_job j USING(job_ref)
      WHERE r.job_ref=u.unit_ref AND r.state='returned'
        AND j.lane='comment_unit' AND j.method=u.method
        AND j.domain_ref=u.domain_ref AND j.work_ref=u.work_ref
    ))
    OR (u.origin='legacy' AND EXISTS(
      SELECT FROM insights_research_binding b
      JOIN linggan_comment_research_result r ON r.request_ref=t.result_ref
      JOIN linggan_comment_research_unit_target previous ON previous.request_ref=r.request_ref
      LEFT JOIN linggan_comment_research_unit_dispatch d ON d.unit_ref=previous.unit_ref
      WHERE b.binding_ref=t.binding_ref AND b.need_ref=t.need_ref
        AND b.producer_kind='comment_understanding' AND b.disposition='existing'
        AND b.method=u.method AND b.input_fingerprint=u.input_fingerprint
        AND b.accepted_result_ref=r.request_ref AND r.result->>'contract'=$6
        AND r.request_ref::text=$7
        AND t.invocation_ref=r.invocation_ref
        AND (($9::jsonb IS NULL AND d.invocation_ref=r.invocation_ref)
          OR EXISTS(SELECT FROM verified_offline_comment_receipt proof
            WHERE proof.request_ref=r.request_ref AND proof.invocation_ref=r.invocation_ref
              AND proof.domain_ref=u.domain_ref AND proof.work_ref=u.work_ref
              AND proof.item_ref=b.item_ref AND proof.batch_ref=b.batch_ref
              AND proof.command_ref=b.command_ref AND proof.input_fingerprint=b.input_fingerprint
              AND insights_comment_b_same_source(proof.source_ref,t.source_ref)
              AND proof.provenance=$9::jsonb))
        AND r.invocation_ref::text=$8
    ))
  )
ORDER BY (u.origin='legacy') DESC,(u.origin='production') DESC,u.created_at DESC,u.unit_ref DESC
