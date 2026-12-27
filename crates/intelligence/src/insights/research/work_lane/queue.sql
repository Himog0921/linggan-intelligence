SELECT s.need_ref
FROM insights_research_work_task_scope s
LEFT JOIN insights_research_work_task_check c USING(need_ref)
LEFT JOIN insights_research_dispatch_receipt r ON r.job_ref=c.job_ref
WHERE ($1::uuid IS NULL OR s.domain_ref=$1)
  AND ((c.state='waiting' AND c.job_ref IS NOT NULL)
       OR EXISTS (SELECT FROM insights_research_dispatch_active_scope a
           WHERE a.domain_ref=s.domain_ref AND a.work_ref=s.work_ref
             AND a.policy_revision=s.policy_revision AND a.lane='work_l2' AND a.method=$2))
  AND (c.change_ref IS DISTINCT FROM s.last_change
       OR (c.state='waiting' AND (c.next_check_at<=scope_001_now() OR r.job_ref IS NOT NULL)))
ORDER BY c.checked_at NULLS FIRST,s.need_ref
LIMIT 40
