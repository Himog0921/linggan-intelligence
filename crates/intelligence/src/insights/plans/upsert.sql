INSERT INTO insights_comment_plan AS p
 (content_public_ref,domain_refs,before_evaluation_ref,observed_total,discovery_total,detail_total,
  sample_before,hook_before,independent_comments,trigger_kind,priority,target_new_count,signal_ref,
  observed_at,first_seen_at,status,due_at,next_attempt_at)
SELECT $1,$2,$3,$4,$5,$6,$7,$8,$9,CASE WHEN $14 AND $11<>0 THEN 'threshold_crossed' ELSE $10 END,$11,$12,gen_random_uuid(),
       (e.facts->>'latest_observed_at')::timestamptz,
       (SELECT min(first_seen_at) FROM insights_note_semantic_profile
        WHERE subject_ref=$1 AND source_kind='external_material' AND visible),
       'scheduled',initial_due,initial_due
FROM insights_semantic_evaluation e
CROSS JOIN LATERAL (SELECT CASE WHEN $10='inspection' THEN scope_001_now()+interval '30 days'
     WHEN $10='refresh' THEN greatest(scope_001_now(),
        (SELECT min(first_seen_at)+interval '1 day' FROM insights_note_semantic_profile
         WHERE subject_ref=$1 AND source_kind='external_material' AND visible))
     WHEN $14 OR $11=0 THEN scope_001_now()
     ELSE greatest(scope_001_now(),(SELECT last_checked_at+interval '6 hours'
              FROM insights_comment_plan WHERE content_public_ref=$1)) END AS initial_due) d
WHERE e.evaluation_ref=$3
ON CONFLICT (content_public_ref) DO UPDATE SET
 domain_refs=excluded.domain_refs,
 before_evaluation_ref=excluded.before_evaluation_ref,observed_total=excluded.observed_total,
 discovery_total=excluded.discovery_total,detail_total=excluded.detail_total,
 observed_at=excluded.observed_at,sample_before=excluded.sample_before,hook_before=excluded.hook_before,
 independent_comments=excluded.independent_comments,
 trigger_kind=CASE WHEN $13 THEN excluded.trigger_kind ELSE p.trigger_kind END,
 signal_ref=CASE WHEN $13 THEN excluded.signal_ref ELSE p.signal_ref END,
 priority=excluded.priority,
 target_new_count=CASE WHEN $13 THEN excluded.target_new_count ELSE p.target_new_count END,
 status=CASE WHEN $13 AND p.status NOT IN ('queued','running') THEN 'scheduled' ELSE p.status END,
 retry_count=CASE WHEN $13 THEN 0 ELSE p.retry_count END,
 due_at=CASE WHEN $13 THEN excluded.due_at ELSE p.due_at END,
 next_attempt_at=CASE WHEN $13 THEN excluded.due_at ELSE p.next_attempt_at END,
 blocked_reason=CASE WHEN $13 THEN NULL ELSE p.blocked_reason END,
 updated_at=scope_001_now()
