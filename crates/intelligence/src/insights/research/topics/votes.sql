-- Evidence has already been rechecked for current source, scope and withdrawal.
-- IDs remain internal. They are only used to deduplicate explicit task support.
SELECT s.evidence_ref, c.comment_external_id AS stable_key,
       nullif(btrim(c.author_external_id),'') AS reader_id, s.raw_digest, c.body_text
FROM insights_research_source_version s
JOIN linggan_material_comment c ON c.material_ref=s.source_ref
WHERE s.evidence_ref=ANY($1) AND s.kind='comment'
  AND NOT EXISTS (
    SELECT FROM insights_research_need n
    JOIN insights_comment_b_unit_target t ON t.need_ref=n.need_ref
     AND insights_comment_b_same_source(t.source_ref,s.source_ref)
    JOIN insights_comment_b_unit u USING(unit_ref)
    WHERE n.domain_ref=s.source_domain_ref AND n.work_ref=s.content_public_ref
      AND n.target_key=s.stable_key AND n.lane='B'
      AND t.state='accepted' AND t.result->>'reasonCode'='promotion'
      AND u.stage='comment' AND u.method='comment-understanding.v1'
      AND u.state IN ('succeeded','partial')
      AND (t.binding_ref IS NOT NULL OR u.origin='codex_session' OR
          (u.origin='production' AND EXISTS(SELECT FROM insights_research_dispatch_receipt receipt
            WHERE receipt.job_ref=u.unit_ref AND receipt.state='returned')) OR
          (u.origin='synthetic' AND current_database() ~ '^linggan_intelligence_proof_[0-9]{14}_[0-9]+_[0-9a-f]{8}$'))
  )
