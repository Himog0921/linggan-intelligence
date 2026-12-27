-- Run against the same local database before and after enabling ADHD reuse.
-- The active scope timestamp bounds the proof; before activation the delta
-- sections have no observation window. Capture authorization is separate.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;

SELECT scope_001_now() AS observed_at,
 (SELECT count(*) FROM linggan_model_invocation) AS invocation_ledger_count,
 (SELECT count(*) FROM linggan_ai_batch) AS ai_batch_count;

SELECT d.domain_ref,p.revision,p.purpose,p.read_enabled,p.dispatch_enabled,
       s.enabled,s.enabled_at,active.domain_ref IS NOT NULL AS active
FROM observation_domain d
LEFT JOIN LATERAL (
 SELECT revision,purpose,read_enabled,dispatch_enabled
 FROM insights_research_policy_revision p WHERE p.domain_ref=d.domain_ref
 ORDER BY p.revision DESC LIMIT 1
) p ON true
LEFT JOIN insights_research_enabled_scope s ON s.domain_ref=d.domain_ref
LEFT JOIN insights_research_active_scope active ON active.domain_ref=d.domain_ref
WHERE d.status='active' ORDER BY d.domain_ref;

SELECT scope_key,enabled
FROM linggan_ai_control
WHERE scope_key IN ('global','executor','task:content_understanding')
ORDER BY scope_key;

SELECT a.domain_ref,a.enabled,a.revision
FROM linggan_content_understanding_automation a
JOIN observation_domain d USING(domain_ref) WHERE d.status='active';

SELECT b.task_key,i.state,count(*) AS items
FROM linggan_ai_batch b JOIN linggan_ai_batch_item bi USING(batch_ref)
JOIN linggan_ai_research_item_outcome i USING(item_ref)
WHERE i.state IN ('pending','running') GROUP BY 1,2 ORDER BY 1,2;

SELECT status,blocked_reason,count(*) AS plans
FROM insights_comment_plan GROUP BY 1,2 ORDER BY 1,2;

SELECT g.domain_ref,g.only_content_ref,g.max_new_per_run,g.total_run_limit,g.daily_run_limit,a.expires_at
FROM collection_comment_active_grant g JOIN collection_acquisition_authorization a USING(authorization_ref)
ORDER BY g.domain_ref,g.only_content_ref;

-- Each row keeps the original event, decision and supplier traces together.
WITH first_changes AS MATERIALIZED (
 SELECT c.*
 FROM insights_research_change c JOIN insights_research_active_scope a USING(domain_ref)
 WHERE c.domain_ref='00000000-0000-4000-8000-000000000001'
   AND c.received_at>=a.enabled_at AND NOT starts_with(c.event_version,'d3-history.v1:')
 ORDER BY c.received_at,c.change_ref LIMIT 30
)
SELECT c.change_ref,c.source_kind,c.work_ref,c.profile_ref,c.state,c.reason,c.attempts,
       n.lane,n.question_key,n.state AS need_state,n.reason AS need_reason,
       b.disposition,b.supplier_request_ref,b.accepted_result_ref,v.revision_ref,v.invocation_ref
FROM first_changes c
LEFT JOIN insights_research_need n ON n.last_change=c.change_ref
LEFT JOIN insights_research_binding b USING(need_ref)
LEFT JOIN insights_research_provenance v ON v.binding_ref=b.binding_ref
ORDER BY c.received_at,c.change_ref,n.lane,n.question_key,b.binding_ref,v.revision_ref;

SELECT c.source_kind,c.state,c.reason,count(*) AS changes
FROM insights_research_change c JOIN insights_research_active_scope a USING(domain_ref)
WHERE c.domain_ref='00000000-0000-4000-8000-000000000001'
 AND c.received_at>=a.enabled_at
GROUP BY 1,2,3 ORDER BY 1,2,3;

-- Keep all origins visible. A decision to enable reuse never authorizes a new charge.
SELECT a.enabled_at,
 (SELECT count(*) FROM linggan_model_invocation i WHERE i.created_at>=a.enabled_at) AS new_invocations,
 (SELECT count(*) FROM linggan_model_invocation i
  WHERE i.dispatch_admitted_at>=a.enabled_at OR (i.created_at>=a.enabled_at AND i.dispatch_state='started')) AS new_dispatches,
 (SELECT count(*) FROM linggan_ai_batch b WHERE b.created_at>=a.enabled_at AND b.task_key='content_understanding') AS new_legacy_l1_batches,
 (SELECT count(*) FROM insights_comment_plan_attempt p WHERE p.started_at>=a.enabled_at AND NOT p.reused) AS new_comment_capture_attempts
FROM insights_research_active_scope a WHERE a.domain_ref='00000000-0000-4000-8000-000000000001';

SELECT a.enabled_at,i.task_key,i.dispatch_state,i.usage_state,count(*) AS invocations,
       count(*) FILTER (WHERE i.cost_pico_usd IS NULL) AS amount_unknown,
       sum(i.cost_pico_usd) AS known_cost_pico_usd
FROM insights_research_active_scope a JOIN linggan_model_invocation i ON i.created_at>=a.enabled_at
WHERE a.domain_ref='00000000-0000-4000-8000-000000000001'
GROUP BY 1,2,3,4 ORDER BY 2,3,4;

ROLLBACK;
