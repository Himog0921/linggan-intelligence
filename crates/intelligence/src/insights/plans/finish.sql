WITH demand AS (
 SELECT plan_ref,CASE
   WHEN $5 AND trigger_kind IN ('threshold_crossed','low_sample') THEN due_at
   WHEN $5 THEN greatest(due_at,scope_001_now()+interval '6 hours')
   WHEN $4::integer IS NOT NULL THEN scope_001_now()+make_interval(mins=>$4)
   WHEN $2 IN ('exhausted','satisfied') THEN greatest(scope_001_now()+interval '6 hours',
     CASE WHEN first_seen_at+interval '1 day'>scope_001_now() THEN first_seen_at+interval '1 day'
          WHEN first_seen_at+interval '3 days'>scope_001_now() THEN first_seen_at+interval '3 days'
          WHEN first_seen_at+interval '7 days'>scope_001_now() THEN first_seen_at+interval '7 days'
          ELSE scope_001_now()+interval '30 days' END)
   END AS due
 FROM insights_comment_plan WHERE plan_ref=$1
)
UPDATE insights_comment_plan p SET
 status=CASE WHEN $5 THEN 'scheduled' ELSE $2 END,
 -- Continuation in another authorized domain is still the same signal and
 -- must not reset an interrupted revisit to a full new budget.
 trigger_kind=CASE WHEN NOT $5 AND $2='blocked' AND trigger_kind='revisit'
                   THEN 'resume' ELSE trigger_kind END,
 blocked_reason=CASE WHEN NOT $5 AND $2 IN ('failed','partial','retry_wait','blocked') THEN $3 END,
 retry_count=CASE WHEN $5 THEN 0 WHEN $2='retry_wait' THEN retry_count+1
                  WHEN $2 IN ('satisfied','exhausted') THEN 0 ELSE retry_count END,
 target_new_count=CASE WHEN $5 OR $2 IN ('satisfied','exhausted','partial') THEN target_new_count ELSE $7 END,
 first_collected_count=$6,
 last_checked_at=CASE WHEN $6::bigint IS NOT NULL THEN scope_001_now() ELSE last_checked_at END,
 due_at=coalesce(d.due,p.due_at),next_attempt_at=d.due,updated_at=scope_001_now()
FROM demand d WHERE d.plan_ref=p.plan_ref
