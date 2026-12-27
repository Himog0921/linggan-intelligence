SELECT u.unit_ref,u.domain_ref,u.stage
FROM insights_comment_b_unit u
JOIN insights_research_dispatch_job job ON job.job_ref=u.unit_ref
JOIN linggan_ai_batch_item_control control ON control.item_ref=job.item_ref
LEFT JOIN insights_research_dispatch_receipt receipt ON receipt.job_ref=job.job_ref
WHERE u.origin='production' AND u.state='running' AND ($1::uuid IS NULL OR u.domain_ref=$1)
 AND (receipt.job_ref IS NOT NULL OR control.failure_code='ai_dispatch_unknown' OR (control.invocation_ref IS NULL
      AND control.state IN ('failed','cancelled','skipped')))
ORDER BY u.created_at,u.unit_ref LIMIT 1 FOR UPDATE OF u SKIP LOCKED
