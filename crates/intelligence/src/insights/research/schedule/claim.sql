WITH due AS (
 SELECT c.change_ref FROM insights_research_change c
 WHERE c.state IN ('received','retry')
   AND (c.next_check_at IS NULL OR c.next_check_at<=scope_001_now())
   AND ($3::uuid[] IS NULL OR c.profile_ref=ANY($3))
   AND ($4::uuid[] IS NULL OR c.change_ref=ANY($4))
   AND ($4::uuid[] IS NOT NULL OR c.source_kind NOT IN ('history_work','history_comment','history_work_reuse'))
   AND ($1::uuid IS NULL OR c.domain_ref=$1)
   AND (EXISTS(SELECT FROM insights_research_active_scope active WHERE active.domain_ref=c.domain_ref)
        OR c.source_kind='policy')
 ORDER BY CASE WHEN c.source_kind IN ('policy','retirement','restriction','usage') THEN 0
               WHEN c.source_kind='request' THEN 1
               WHEN c.source_kind IN ('core','deep','comment_result') THEN 2 ELSE 3 END,
          array_position($2::uuid[],c.domain_ref) NULLS FIRST,c.received_at,c.change_ref
 FOR UPDATE SKIP LOCKED LIMIT 1
)
UPDATE insights_research_change c SET state='retry',attempts=attempts+1,
       next_check_at=scope_001_now()+interval '5 minutes'
FROM due WHERE c.change_ref=due.change_ref
RETURNING c.change_ref,c.domain_ref,c.work_ref,c.source_kind,c.target_key,c.event_version,c.attempts
