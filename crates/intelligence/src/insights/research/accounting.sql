-- Original attempts, including failures and unadopted replies. A domain comes
-- from the supplying request. Never infer a budget domain from its consumers.
WITH attempts AS (
 SELECT i.invocation_ref,i.task_key,i.batch_ref,i.state,i.dispatch_state,i.budget_domain_ref,
        i.created_at,i.finished_at,i.task_config_ref,i.config_ref,i.failure_code,i.cost_pico_usd,
        i.round_no,u.usage_state,u.input_tokens,u.output_tokens,u.cached_input_tokens,
        u.cached_write_tokens,u.reasoning_tokens,u.charged_tokens,
        (late.invocation_ref IS NOT NULL) AS reconciled
 FROM linggan_model_invocation i JOIN linggan_ai_budget_usage u USING(invocation_ref)
 LEFT JOIN linggan_ai_late_usage_receipt late USING(invocation_ref)
 WHERE i.task_key IN ('content_understanding','content_understanding_deep','comment_understanding')
  AND i.created_at >= $1::timestamptz AND i.created_at < $2::timestamptz
), origins AS (
 SELECT r.domain_ref,r.work_ref,r.batch_ref,r.item_ref,r.request_ref AS producer,
        o.invocation_ref AS result_call, s.request_ref IS NOT NULL AS published,s.offline_recovery,'content_understanding' AS task_key
 FROM linggan_content_understanding_request r
 LEFT JOIN linggan_content_understanding_result o USING(request_ref)
 LEFT JOIN linggan_content_understanding_saved_core s USING(request_ref)
 UNION ALL
 SELECT d.domain_ref,r.work_ref,d.batch_ref,d.item_ref,d.request_ref,a.invocation_ref,
        a.analysis_ref IS NOT NULL,NULL::boolean,'content_understanding_deep'
 FROM linggan_content_understanding_deep_request d
 JOIN linggan_content_understanding_request r ON r.request_ref=d.core_ref
 LEFT JOIN linggan_content_understanding_deep a ON a.analysis_ref=d.request_ref
 UNION ALL
 SELECT c.domain_ref,c.work_ref,item.batch_ref,c.item_ref,c.unit_ref,d.invocation_ref,
        EXISTS(SELECT FROM linggan_comment_research_unit_target t JOIN linggan_comment_research_result z USING(request_ref)
          WHERE t.unit_ref=c.unit_ref AND z.invocation_ref=d.invocation_ref AND z.result IS NOT NULL),
        NULL::boolean,'comment_understanding'
 FROM linggan_comment_research_unit c JOIN linggan_ai_batch_item item USING(item_ref)
 JOIN linggan_comment_research_unit_dispatch d USING(unit_ref)
)
SELECT a.*,a.cost_pico_usd::text AS quote_pico_usd, a.created_at::text AS created_text, a.finished_at::text AS finished_text, o.producer,o.work_ref,o.domain_ref,o.item_ref,
       o.result_call=a.invocation_ref AND o.published AS published,o.offline_recovery,
       (SELECT count(DISTINCT p.revision_ref) FROM insights_research_provenance p
        JOIN insights_research_binding b USING(binding_ref)
        WHERE p.invocation_ref=a.invocation_ref AND b.item_ref=o.item_ref
         AND b.accepted_result_ref=p.result_ref AND o.result_call=a.invocation_ref) AS consuming_revisions
FROM attempts a
LEFT JOIN origins o ON o.batch_ref=a.batch_ref AND o.task_key=a.task_key
 AND (a.task_key<>'comment_understanding' OR o.result_call=a.invocation_ref)
WHERE ($3::uuid IS NULL OR o.domain_ref=$3)
ORDER BY a.created_at,a.invocation_ref
