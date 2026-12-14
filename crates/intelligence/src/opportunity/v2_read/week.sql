WITH selected AS (
    SELECT * FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1 AND week=$2::date
), additions AS (
    SELECT week, count(*)::int AS added,
           count(*) FILTER (WHERE matched_rule='manual_seed_extra')::int AS extra
    FROM linggan_opportunity_v2_decision
    WHERE domain_ref=$1 AND week BETWEEN $2::date - 21 AND $2::date
      AND result='picked' AND matched_rule IN ('manual_seed_current','manual_seed_extra')
    GROUP BY week
), last_four AS (
    SELECT ($2::date - (7*i))::date AS week
    FROM generate_series(3,0,-1) AS series(i)
), ready_signal AS (
    SELECT evidence #>> '{attempt,reason}' AS reason
    FROM linggan_automation_readiness_transition
    WHERE signal_key='opportunity_v2_weekly_selection' AND evidence->>'week'=$2
      AND to_state IN ('warn','alert')
    ORDER BY signal_revision DESC LIMIT 1
)
SELECT
    s.policy_version,s.quota,coalesce(a.extra,0) AS extra_seats,s.snapshot_ref,s.report,
    (to_jsonb(s.picked_at AT TIME ZONE 'UTC') #>> '{}') || 'Z' AS picked_at,
    (SELECT reason FROM ready_signal) AS reason,
    coalesce((SELECT projection_pending FROM linggan_opportunity_v2_snapshot_validation WHERE domain_ref=$1),false) AS projection_pending,
    coalesce((SELECT jsonb_agg(jsonb_build_object('week',to_char(week,'YYYY-MM-DD'),
                          'weekLabel','第 ' || extract(week FROM week)::int || ' 周') ORDER BY week DESC)
              FROM (SELECT DISTINCT week FROM (
                        SELECT week FROM linggan_opportunity_v2_selection_week WHERE domain_ref=$1
                        UNION SELECT week FROM linggan_opportunity_v2_decision WHERE domain_ref=$1
                   ) all_weeks ORDER BY week DESC LIMIT 26) recent),'[]'::jsonb) AS available_weeks,
    (SELECT jsonb_agg(jsonb_build_object('week',to_char(w.week,'YYYY-MM-DD'),
                  'weekLabel','第 ' || extract(week FROM w.week)::int || ' 周','picked',
                  CASE WHEN jsonb_typeof(receipt.report->'picked')='number'
                       THEN (receipt.report->>'picked')::int + coalesce(added.added,0) END,
                  'hit',NULL,'publishedMiss',NULL,'withdrawnUnpublished',NULL) ORDER BY w.week)
     FROM last_four w LEFT JOIN linggan_opportunity_v2_selection_week receipt
       ON receipt.domain_ref=$1 AND receipt.week=w.week
       LEFT JOIN additions added ON added.week=w.week) AS performance_weeks,
    to_char($2::date - 21,'YYYY-MM-DD') AS window_start,
    to_char($2::date + 6,'YYYY-MM-DD') AS window_end
FROM (SELECT 1) base LEFT JOIN selected s ON true
LEFT JOIN additions a ON a.week=s.week
